// KopiaLens desktop app. Owns the tray and the server process; windows are views onto the local
// server, so closing them leaves the tray, the server and scheduled indexing running.
mod control;
mod instance;
mod server;
mod tray;
mod update;

use std::sync::atomic::{AtomicBool, Ordering};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tauri::webview::{DownloadEvent, NewWindowResponse};
use tauri::{AppHandle, Manager, RunEvent, Url, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt as _};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use server::{ApiError, Server};
use tray::Health;

pub struct Shell {
    pub server: Server,
    pub state: Mutex<Option<Value>>,
    pub health: Mutex<Health>,
    pub tray_click: Mutex<String>,
    pub menu_shown: Mutex<tray::MenuShown>,
    pub seen: Mutex<tray::Seen>,
    started: Instant,
    quitting: AtomicBool,
}

pub(crate) fn shell(app: &AppHandle) -> Arc<Shell> {
    app.state::<Arc<Shell>>().inner().clone()
}

// The user's last tray or window action, for the freeze watchdog's log line.
static LAST_ACTION: Mutex<String> = Mutex::new(String::new());
static RESTARTING: AtomicBool = AtomicBool::new(false);

/// One shell.log line per user action (a few a day): the trail before a freeze.
pub fn note_action(app: &AppHandle, what: &str) {
    *LAST_ACTION.lock().unwrap() = what.to_string();
    if let Some(sh) = app.try_state::<Arc<Shell>>() {
        sh.server.log(&format!("action: {what}"));
    }
}

/// Logs once when the window thread stops answering, and once when it answers again. Silent
/// otherwise. A long gap in this thread's own sleep means the PC was asleep, not a freeze.
fn spawn_watchdog(app: AppHandle) {
    const PING: Duration = Duration::from_secs(2);
    const AFTER: Duration = Duration::from_secs(10);
    let pong = Arc::new(Mutex::new(Instant::now()));
    thread::spawn(move || {
        let mut stuck_since: Option<Instant> = None;
        loop {
            let p = pong.clone();
            let _ = app.run_on_main_thread(move || *p.lock().unwrap() = Instant::now());
            let tick = Instant::now();
            thread::sleep(PING);
            if tick.elapsed() > PING + Duration::from_secs(5) {
                *pong.lock().unwrap() = Instant::now();
                stuck_since = None;
                continue;
            }
            let quiet = pong.lock().unwrap().elapsed();
            match stuck_since {
                None if quiet >= AFTER => {
                    stuck_since = Some(Instant::now() - quiet);
                    let last = LAST_ACTION.lock().unwrap().clone();
                    shell(&app).server.log(&format!(
                        "watchdog: window thread not responding for {}s (last action: {})",
                        quiet.as_secs(), if last.is_empty() { "none" } else { last.as_str() }));
                }
                Some(since) if quiet < PING * 2 => {
                    shell(&app).server.log(&format!(
                        "watchdog: window thread responding again after {}s", since.elapsed().as_secs()));
                    stuck_since = None;
                }
                _ => {}
            }
        }
    });
}

fn encode(v: &str) -> String {
    v.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

fn same_origin(url: &Url, port: u16) -> bool {
    matches!(url.host_str(), Some("127.0.0.1") | Some("localhost")) && url.port() == Some(port)
}

fn open_external(url: &str) {
    let _ = tauri_plugin_opener::open_url(url, None::<&str>);
}

// The newest finished download, for the page's "Show in folder" button.
static LAST_DOWNLOAD: Mutex<Option<PathBuf>> = Mutex::new(None);

fn on_download(webview: tauri::Webview, event: DownloadEvent<'_>) -> bool {
    if let DownloadEvent::Finished { path, success, .. } = event {
        let name = path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let folder = path.as_ref().and_then(|p| p.parent()).and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        if success {
            *LAST_DOWNLOAD.lock().unwrap() = path.clone();
        }
        let detail = json!({ "ok": success, "name": name, "folder": folder.unwrap_or_else(|| "Downloads".into()) });
        let _ = webview.eval(format!(
            "window.dispatchEvent(new CustomEvent('kl-downloaded', {{ detail: {detail} }}))"));
    }
    true
}

/// Opens (or focuses) the main window, or one repository's own window.
pub fn open_window(app: &AppHandle, repo: Option<String>) {
    let sh = shell(app);
    let label = match &repo {
        Some(r) => format!("repo-{}", r.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect::<String>()),
        None => "main".to_string(),
    };
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let mut next = "/".to_string();
    let mut title = tray::product(app);
    if let Some(r) = &repo {
        next.push_str(&format!("?repo={}", encode(r)));
        let name = sh.state.lock().unwrap().as_ref()
            .and_then(|st| st.get("repos")?.as_array()?.iter()
                .find(|x| x.get("repo").and_then(Value::as_str) == Some(r.as_str()))?
                .get("name")?.as_str().map(str::to_string));
        title = format!("{title} - {}", name.unwrap_or_else(|| format!("Repo {r}")));
    }
    build_window(app, label, title, next);
}

/// Another window at the address one of them shows. Not on the thread that asks: Windows waits forever for a window that
/// is made while a page is being answered.
fn open_another(app: &AppHandle, from: &Url) {
    let rest: Vec<(String, String)> = from.query_pairs().into_owned().filter(|(k, _)| k != "new-window").collect();
    let mut at = from.clone();
    at.set_query(None);
    if !rest.is_empty() {
        at.query_pairs_mut().extend_pairs(rest);
    }
    let next = at.query().map_or_else(|| at.path().to_string(), |q| format!("{}?{q}", at.path()));
    let app = app.clone();
    thread::spawn(move || {
        let free = (2..=50).map(|n| format!("window-{n}")).find(|l| app.get_webview_window(l).is_none());
        if let Some(label) = free {
            build_window(&app, label, tray::product(&app), next);
        }
    });
}

/// Opens "Forgot password?" with a code that lets this window set a new one. The server gives it to this app only.
fn open_reset(app: &AppHandle, label: &str, page: &Url) {
    let (app, label, mut page) = (app.clone(), label.to_string(), page.clone());
    thread::spawn(move || {
        let said = shell(&app).server.post("/api/shell/reset-code", json!({})).ok();
        let code = said.as_ref().and_then(|v| v.get("code")?.as_str()).unwrap_or_default();
        // Also without one, so that the page opens and isn't asked for again
        page.query_pairs_mut().append_pair("code", code);
        if let Some(w) = app.get_webview_window(&label) {
            let _ = w.navigate(page);
        }
    });
}

fn build_window(app: &AppHandle, label: String, title: String, next: String) {
    let sh = shell(app);
    // A one-time code turns into the window cookie the "This window only" access mode asks for.
    let url = match sh.server.post("/api/shell/open-code", json!({})).ok()
        .and_then(|v| v.get("code").and_then(Value::as_str).map(str::to_string)) {
        Some(code) => format!("{}/shell/open?code={}&next={}", sh.server.url(), encode(&code), encode(&next)),
        None => format!("{}{next}", sh.server.url()),
    };
    let Ok(parsed) = Url::parse(&url) else { return };
    let port = sh.server.port();
    let (app2, label2) = (app.clone(), label.clone());
    let (app3, label3) = (app.clone(), label.clone());
    let mut builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(parsed));
    if let Some(p) = &sh.server.portable {
        // A portable copy keeps its sign-in cookies with its data, not in the user profile.
        builder = builder.data_directory(p.join("webview"));
    }
    let built = builder
        .title(title)
        .inner_size(1440.0, 900.0)
        .min_inner_size(820.0, 560.0)
        .prevent_overflow()
        .on_download(on_download)
        .on_navigation(move |u| {
            if same_origin(u, port) && u.query_pairs().any(|(k, _)| k == "kl-reveal-download") {
                if let Some(p) = LAST_DOWNLOAD.lock().unwrap().clone() {
                    let _ = tauri_plugin_opener::reveal_item_in_dir(p);
                }
                return false;
            }
            if same_origin(u, port) && u.path().ends_with("/login/recover") && !u.query_pairs().any(|(k, _)| k == "code") {
                open_reset(&app3, &label3, u);
                return false;
            }
            if same_origin(u, port) || u.scheme() == "about" {
                return true;
            }
            open_external(u.as_str());
            false
        })
        .on_new_window(move |u, _features| {
            // Same-origin popups are exports: load them in place, where they download. The Help
            // menu's "Open in browser" marks its link to leave the window instead.
            if same_origin(&u, port) && u.query_pairs().any(|(k, _)| k == "open-in-browser") {
                open_external(u.as_str());
            } else if same_origin(&u, port) && u.query_pairs().any(|(k, _)| k == "new-window") {
                open_another(&app2, &u);
            } else if same_origin(&u, port) {
                if let Some(w) = app2.get_webview_window(&label2) {
                    let _ = w.navigate(u);
                }
            } else {
                open_external(u.as_str());
            }
            NewWindowResponse::Deny
        })
        .build();
    match built {
        Ok(window) => keep_on_screen(&window),
        Err(e) => sh.server.log(&format!("could not open window {label}: {e}")),
    }
}

/// Moves a window that reaches past the free part of its screen (without the taskbar) up or left, as far as it goes.
fn keep_on_screen(window: &tauri::WebviewWindow) {
    if window.is_maximized().unwrap_or(false) {
        return;
    }
    let (Ok(Some(monitor)), Ok(at), Ok(size)) = (window.current_monitor(), window.outer_position(), window.outer_size()) else { return };
    let area = monitor.work_area();
    let inside = |from: i32, length: u32, start: i32, room: u32| from.min(start + room as i32 - length as i32).max(start.min(from));
    let x = inside(at.x, size.width, area.position.x, area.size.width);
    let y = inside(at.y, size.height, area.position.y, area.size.height);
    if (x, y) != (at.x, at.y) {
        let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
    }
}

fn quit_stops_indexing(sh: &Shell) -> bool {
    let state = sh.state.lock().unwrap().clone();
    match state.as_ref().and_then(|s| s.get("prefs")?.get("quit_indexing")?.as_str().map(str::to_string)) {
        Some(v) => v == "stop",
        None => sh.server.setting("quit_indexing").and_then(|v| v.as_str().map(|s| s == "stop")).unwrap_or(false),
    }
}

/// Stops the server (and, per Settings, running index workers) and exits. With `confirm`, asks
/// first when an index is running; `stop_all` always ends the workers (installer upgrades).
pub fn quit(app: &AppHandle, confirm: bool, stop_all: bool) {
    let app = app.clone();
    thread::spawn(move || {
        let sh = shell(&app);
        let stop = stop_all || quit_stops_indexing(&sh);
        if confirm {
            let running: Vec<String> = sh.state.lock().unwrap().as_ref()
                .and_then(|st| st.get("repos")?.as_array().cloned()).unwrap_or_default().iter()
                .filter(|r| r.get("running").and_then(Value::as_bool).unwrap_or(false))
                .filter_map(|r| r.get("name").and_then(Value::as_str).map(str::to_string))
                .collect();
            if !running.is_empty() {
                let who = running.join(", ");
                let msg = if stop {
                    format!("{who} is still indexing. Quitting stops it, and it runs again later.")
                } else {
                    format!("{who} is still indexing. It keeps going in the background and finishes on its own.")
                };
                let ok = app.dialog().message(msg).title("Quit KopiaLens?")
                    .kind(MessageDialogKind::Warning)
                    .buttons(MessageDialogButtons::OkCancelCustom("Quit".into(), "Cancel".into()))
                    .blocking_show();
                if !ok {
                    return;
                }
            }
        }
        if sh.quitting.swap(true, Ordering::SeqCst) {
            return;
        }
        instance::exiting();
        sh.server.log("quit");
        if stop {
            sh.server.stop_workers();
        }
        sh.server.stop();
        app.exit(0);
    });
}

/// Runs a server action off the UI thread, toasts a failure, then refreshes the tray.
fn act(app: &AppHandle, fail_title: &'static str, path: String, body: Value) {
    let app = app.clone();
    thread::spawn(move || {
        let sh = shell(&app);
        if let Err(e) = sh.server.post(&path, body) {
            let detail = match e {
                ApiError::Down => "KopiaLens isn't running.".to_string(),
                ApiError::Unauthorized => "Restart KopiaLens from the tray, then try again.".to_string(),
                ApiError::Failed(d) => d,
            };
            tray::toast(&app, fail_title, &detail);
        }
        poll_once(&app);
    });
}

pub fn on_menu(app: &AppHandle, id: &str) {
    let sh = shell(app);
    note_action(app, &format!("menu {id}"));
    let parts: Vec<&str> = id.splitn(4, ':').collect();
    match parts.as_slice() {
        ["open"] => open_window(app, None),
        ["browser"] => open_external(&format!("{}/", sh.server.url())),
        ["update"] => {
            let app = app.clone();
            thread::spawn(move || {
                let st = shell(&app).server.get("/api/shell/state").ok();
                let upd = st.as_ref().and_then(|v| v.get("update")).cloned().unwrap_or(Value::Null);
                if upd.get("can_install").and_then(Value::as_bool).unwrap_or(false) {
                    update::install(&app);
                } else if let Some(url) = upd.get("url").and_then(Value::as_str) {
                    open_external(url);
                }
            });
        }
        ["repo", "open", key] => open_window(app, Some(key.to_string())),
        ["repo", "index", key] => act(app, "Couldn't start indexing", format!("/api/index/build?repo={}", encode(key)), json!({})),
        ["repo", "stop", key] => act(app, "Couldn't stop indexing", format!("/api/index/stop?repo={}", encode(key)), json!({})),
        ["pause", hours] => act(app, "Couldn't pause indexing", "/api/index/pause".into(), json!({"hours": hours.parse::<u32>().unwrap_or(0)})),
        ["resume"] => act(app, "Couldn't resume indexing", "/api/index/resume".into(), json!({})),
        ["bpause", hours] => act(app, "Couldn't pause backups", "/api/engine/pause".into(), json!({"hours": hours.parse::<f64>().unwrap_or(0.0)})),
        ["bresume"] => act(app, "Couldn't resume backups", "/api/engine/resume".into(), json!({})),
        ["repo", "bpause", key, hours] => act(app, "Couldn't pause backups", "/api/engine/pause".into(), json!({"repo": key, "hours": hours.parse::<f64>().unwrap_or(0.0)})),
        ["repo", "bresume", key] => act(app, "Couldn't resume backups", "/api/engine/resume".into(), json!({"repo": key})),
        ["notify", level] => act(app, "Couldn't change notifications", "/api/shell/prefs".into(), json!({"notifications": level})),
        ["autostart"] => {
            let auto = app.autolaunch();
            let res = if tray::autostart_on(app) { auto.disable() } else { auto.enable() };
            if let Err(e) = res {
                sh.server.log(&format!("start at logon change failed: {e}"));
                tray::toast(app, "Couldn't change Start at logon", &e.to_string());
            }
            // Off the window thread: a tray refresh waits on it while rebuilding the menu.
            let app = app.clone();
            thread::spawn(move || poll_once(&app));
        }
        ["data"] => { let _ = tauri_plugin_opener::open_path(&sh.server.data_dir, None::<&str>); }
        ["logs"] => { let _ = tauri_plugin_opener::open_path(sh.server.data_dir.join("logs"), None::<&str>); }
        ["restart"] => {
            let app = app.clone();
            thread::spawn(move || {
                let sh = shell(&app);
                sh.server.log("tray: restart");
                if !sh.server.restart() {
                    tray::toast(&app, "Restart failed", "KopiaLens didn't start again. Check the logs folder.");
                }
                poll_once(&app);
            });
        }
        ["quit"] => quit(app, true, false),
        _ => {}
    }
}

pub fn poll_once(app: &AppHandle) {
    let sh = shell(app);
    let result = if server::port_open(sh.server.port()) { sh.server.get("/api/shell/state") } else { Err(ApiError::Down) };
    let mut h = tray::status_from(&result);
    match &result {
        Ok(v) => {
            *sh.state.lock().unwrap() = Some(v.clone());
            tray::notify_changes(app, &sh, v);
            // "Install" in the app's update notice: the server holds the request until this takes it up.
            if v.get("update").and_then(|u| u.get("install_requested")).and_then(Value::as_bool) == Some(true) {
                update::install(app);
            }
            // "Restart" in the app (after restoring settings): held by the server until this sees it.
            if v.get("restart_requested").and_then(Value::as_bool) == Some(true)
                && !RESTARTING.swap(true, Ordering::SeqCst)
            {
                let app = app.clone();
                thread::spawn(move || {
                    let sh = shell(&app);
                    sh.server.log("app: restart");
                    if !sh.server.restart() {
                        tray::toast(&app, "Restart failed", "KopiaLens didn't start again. Check the logs folder.");
                    }
                    RESTARTING.store(false, Ordering::SeqCst);
                    poll_once(&app);
                });
            }
            sync_autostart(app, &sh, v);
        }
        Err(_) => *sh.state.lock().unwrap() = None,
    }
    if h == Health::Down && sh.server.child_pid().is_some() && sh.started.elapsed() < Duration::from_secs(90) {
        h = Health::Starting;
    }
    tray::refresh(app, &sh, h);
}

/// Start at logon in Settings: apply a change the server holds, and report the real setting
/// whenever the server's copy differs (it forgets it on every restart).
fn sync_autostart(app: &AppHandle, sh: &Shell, v: &Value) {
    let request = v.get("autostart_request").and_then(Value::as_bool);
    if let Some(want) = request {
        if want != tray::autostart_on(app) {
            let auto = app.autolaunch();
            let res = if want { auto.enable() } else { auto.disable() };
            if let Err(e) = res {
                sh.server.log(&format!("start at logon change failed: {e}"));
                tray::toast(app, "Couldn't change Start at logon", &e.to_string());
            }
        }
    }
    let on = tray::autostart_on(app);
    if request.is_some() || v.get("autostart").and_then(Value::as_bool) != Some(on) {
        let _ = sh.server.post("/api/shell/autostart", json!({ "on": on }));
    }
}

/// The first time the last window closes, say that KopiaLens keeps running in the tray.
fn tray_note_once(app: &AppHandle) {
    let Ok(dir) = app.path().app_config_dir() else { return };
    let flag = dir.join("tray-note-shown");
    if flag.exists() {
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(&flag, b"1");
    tray::toast(app, "KopiaLens is still running", "Open it again from the tray icon. Scheduled indexing keeps running.");
}

/// Starts the server, tray, control port, watchdog and status polling, then opens the window.
fn launch(handle: &AppHandle, sh: &Arc<Shell>, hidden: bool) -> tauri::Result<()> {
    let control = control::bind(handle, sh);
    sh.server.start();
    tray::create(handle, sh)?;
    control::spawn(handle.clone(), sh.clone(), control);
    spawn_watchdog(handle.clone());
    let poll_app = handle.clone();
    thread::spawn(move || loop {
        poll_once(&poll_app);
        thread::sleep(Duration::from_secs(3));
    });
    if !hidden {
        let open_app = handle.clone();
        let sh2 = sh.clone();
        thread::spawn(move || {
            if sh2.server.wait_up(Duration::from_secs(90)) {
                open_window(&open_app, None);
            }
        });
    }
    Ok(())
}

fn env_flag_off(name: &str) -> bool {
    std::env::var(name).map(|v| v.trim() == "0").unwrap_or(false)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let hidden = std::env::args().any(|a| a == "--hidden");
    // `--quit` closes a running KopiaLens (the installer uses it before replacing files).
    let quit_only = std::env::args().any(|a| a == "--quit");
    let context = tauri::generate_context!();
    let resource_dir = tauri::utils::platform::resource_dir(context.package_info(), &tauri::utils::Env::default()).ok();
    let located = Server::locate(resource_dir);
    if std::env::args().any(|a| a == "--reset-password") {
        // The server's program asks for it, and a running KopiaLens notices the new one by itself.
        let done = located.is_some_and(|s| s.reset_password());
        std::process::exit(if done { 0 } else { 1 });
    }
    // One copy per data folder: a second launch opens the running copy's window (or quits it).
    // KOPIALENS_SINGLE_INSTANCE=0 lets an isolated test copy run beside the real one.
    let mut first: Option<instance::Instance> = None;
    if let Some(server) = located.as_ref().filter(|_| !env_flag_off("KOPIALENS_SINGLE_INSTANCE")) {
        match instance::claim(&server.data_dir, server::new_token(), quit_only) {
            instance::Claim::First(inst) => first = Some(inst),
            instance::Claim::Handed => return,
            instance::Claim::Unreachable => {
                server.log("another KopiaLens holds this data folder but did not answer - not starting a second one");
                return;
            }
        }
    }
    if quit_only {
        // Nothing was running on this data folder, so there is nothing to close.
        return;
    }
    let mut located = located;
    let app = tauri::Builder::default()
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::SIZE
                        | tauri_plugin_window_state::StateFlags::POSITION
                        | tauri_plugin_window_state::StateFlags::MAXIMIZED,
                )
                .build(),
        )
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--hidden"])))
        .on_window_event(|window, event| {
            if let WindowEvent::Destroyed = event {
                let app = window.app_handle();
                note_action(app, &format!("window closed {}", window.label()));
                let others = app.webview_windows().keys().filter(|l| *l != window.label()).count();
                if others == 0 {
                    tray_note_once(app);
                }
            }
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            let Some(server) = located.take() else {
                app.dialog()
                    .message("Couldn't find the KopiaLens server next to this app. Reinstall KopiaLens, or set KOPIALENS_HOME to its folder.")
                    .title("KopiaLens can't start")
                    .kind(MessageDialogKind::Error)
                    .show(move |_| handle.exit(1));
                return Ok(());
            };
            let sh = Arc::new(Shell {
                server,
                state: Mutex::new(None),
                health: Mutex::new(Health::Starting),
                tray_click: Mutex::new(String::new()),
                menu_shown: Mutex::new(tray::MenuShown::default()),
                seen: Mutex::new(tray::Seen::default()),
                started: Instant::now(),
                quitting: AtomicBool::new(false),
            });
            app.manage(sh.clone());
            if let Some(inst) = first.take() {
                let h = handle.clone();
                inst.serve(move |cmd| {
                    // Off the listener thread: building a webview there can stall other launches.
                    let (app, quit_now) = (h.clone(), cmd == "quit");
                    thread::spawn(move || {
                        note_action(&app, if quit_now { "second launch --quit" } else { "second launch" });
                        if quit_now {
                            quit(&app, false, true);
                        } else {
                            open_window(&app, None);
                        }
                    });
                });
            }
            if update::available(&handle, &sh) {
                // Inherited by the server: its update notice offers Install instead of a download link.
                std::env::set_var("KOPIALENS_IN_APP_UPDATES", "1");
            }
            sh.server.log(&format!("--- desktop app started (data {}) ---", sh.server.data_dir.display()));
            if let server::PortOwner::Other = sh.server.port_owner() {
                // Another program (or another KopiaLens) holds the port: never show its pages as ours.
                let port = sh.server.port();
                sh.server.log(&format!("port {port} is used by another program"));
                let (app2, sh2) = (handle.clone(), sh.clone());
                match sh.server.next_free_port() {
                    Some(next) => {
                        app.dialog()
                            .message(format!("Another program is using port {port}, so KopiaLens can't start there. \
                                              Use port {next} instead? KopiaLens remembers it; you can change it in Settings > Advanced."))
                            .title("Port in use")
                            .kind(MessageDialogKind::Warning)
                            .buttons(MessageDialogButtons::OkCancelCustom(format!("Use port {next}"), "Quit".into()))
                            .show(move |ok| {
                                if !ok {
                                    app2.exit(1);
                                    return;
                                }
                                if let Err(e) = sh2.server.save_port(next) {
                                    sh2.server.log(&format!("could not save port {next}: {e}"));
                                }
                                sh2.server.set_port(next);
                                if let Err(e) = launch(&app2, &sh2, hidden) {
                                    sh2.server.log(&format!("start failed: {e}"));
                                }
                            });
                    }
                    None => {
                        app.dialog()
                            .message(format!("Another program is using port {port}, and no nearby port is free. Close that program, or set KOPIALENS_PORT, and open KopiaLens again."))
                            .title("Port in use")
                            .kind(MessageDialogKind::Error)
                            .show(move |_| app2.exit(1));
                    }
                }
                return Ok(());
            }
            launch(&handle, &sh, hidden)?;
            Ok(())
        })
        .build(context)
        .expect("error while building the KopiaLens desktop app");
    app.run(|_app, event| match event {
        // Closing the last window keeps the app in the tray; only an explicit quit exits.
        RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
        // macOS: clicking the Dock icon (or opening the app again) with no window open.
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { has_visible_windows: false, .. } => open_window(_app, None),
        _ => {}
    });
}
