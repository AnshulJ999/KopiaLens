//! What the computer KopiaLens runs on can do for the person using it, and how it writes numbers and dates.

use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use kopialens_state::reach::is_here;
use kopialens_state::variable;
use serde_json::{Map, Value, json};

use crate::asked::Asked;
use crate::{Answer, App, Shared, sent};

pub fn in_container() -> bool {
    variable("KOPIALENS_IN_DOCKER").as_deref() == Some("1") || Path::new("/.dockerenv").exists()
}

/// Whether a folder is still there after an update. A container keeps only what lies on a volume.
pub fn is_data_kept(folder: &Path) -> bool {
    if !in_container() {
        return true;
    }
    let folder = folder.canonicalize().unwrap_or_else(|_| folder.to_owned());
    folder.ancestors().filter(|f| f.parent().is_some()).any(is_mounted)
}

/// Whether something else begins at this folder than what its parent lies on.
#[cfg(unix)]
fn is_mounted(folder: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let device = |f: &Path| std::fs::metadata(f).ok().map(|m| m.dev());
    device(folder).is_some_and(|own| folder.parent().and_then(device).is_some_and(|above| above != own))
}

#[cfg(not(unix))]
fn is_mounted(_: &Path) -> bool {
    false
}

fn system() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

fn has_screen() -> bool {
    !in_container() && (cfg!(windows) || cfg!(target_os = "macos") || variable("DISPLAY").is_some() || variable("WAYLAND_DISPLAY").is_some())
}

#[cfg(windows)]
fn own_formats() -> Map<String, Value> {
    let mut out = Map::new();
    let Ok(key) = windows_registry::CURRENT_USER.open(r"Control Panel\International") else { return out };
    let value = |name: &str| key.get_string(name).unwrap_or_default();
    let locale = value("LocaleName");
    out.insert("locale".into(), if locale.is_empty() { Value::Null } else { json!(locale) });
    let (time, date) = (value("sShortTime"), value("sShortDate"));
    if !time.is_empty() {
        out.insert("clock".into(), json!(if time.contains('H') { "24" } else { "12" }));
    }
    if let (Some(d), Some(m), Some(y)) = (date.find('d'), date.find('M'), date.find('y')) {
        out.insert(
            "date".into(),
            json!(if y < m {
                "iso"
            } else if d < m {
                "dmy"
            } else {
                "mdy"
            }),
        );
    }
    let number = match (value("sDecimal").as_str(), value("sThousand").as_str()) {
        (".", ",") if value("sGrouping").starts_with("3;2") => "en-IN",
        (".", ",") => "en-US",
        (",", ".") => "de-DE",
        // A space, or one of the two that don't break a line
        (",", " " | "\u{a0}" | "\u{202f}") => "fr-FR",
        _ => return out,
    };
    out.insert("number".into(), json!(number));
    out
}

#[cfg(not(windows))]
fn own_formats() -> Map<String, Value> {
    let mac = cfg!(target_os = "macos").then(|| Command::new("defaults").args(["read", "-g", "AppleLocale"]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()).flatten();
    let mac = mac.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).filter(|t| !t.is_empty());
    let named = mac.or_else(|| ["LC_ALL", "LC_TIME", "LANG"].into_iter().find_map(variable)).unwrap_or_default();
    let tag = named.split(['.', '@']).next().unwrap_or_default().replace('_', "-");
    let locale = if ["", "C", "POSIX"].contains(&tag.as_str()) { Value::Null } else { json!(tag) };
    [("locale".to_owned(), locale)].into_iter().collect()
}

/// This computer's own formats, with whether the asker sits at it: elsewhere, the browser's language decides.
pub fn formats(client: &str) -> Value {
    static OWN: OnceLock<Map<String, Value>> = OnceLock::new();
    let mut out = OWN.get_or_init(own_formats).clone();
    out.insert("local".into(), json!(is_here(client)));
    out.into()
}

fn program(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|folder| folder.join(name)).find(|file| file.is_file())
}

/// Whether kopia can show a snapshot as a folder here, and if not, what is missing.
fn mounting() -> (bool, &'static str) {
    if cfg!(windows) {
        return (true, "");
    }
    if variable("KOPIALENS_HA_MOUNTING").as_deref() == Some("off") {
        return (false, "Snapshot mounting is off. Turn it on in the add-on's Configuration tab.");
    }
    if cfg!(target_os = "macos") {
        return (true, "");
    }
    if !Path::new("/dev/fuse").exists() {
        let missing =
            if in_container() { "Mounting needs FUSE. Add the FUSE device to the container (see the Docker guide)." } else { "Mounting needs FUSE (install the fuse3 package)." };
        return (false, missing);
    }
    if program("fusermount3").or_else(|| program("fusermount")).is_none() {
        return (false, "Mounting needs fusermount3 (install the fuse3 package).");
    }
    (true, "")
}

/// The folder snapshots are shown under. Windows uses drive letters.
fn mount_folder(app: &App) -> Option<String> {
    if cfg!(windows) {
        return None;
    }
    let chosen = variable("KOPIALENS_MOUNT_DIR").or_else(|| Some(app.own.settings.text("mount_dir")).filter(|t| !t.is_empty()));
    Some(chosen.unwrap_or_else(|| app.own.data.join("mounts").display().to_string()))
}

/// Whether the data folder outlives this container.
fn keeps_data(app: &App) -> bool {
    if !in_container() {
        return true;
    }
    let mounted = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let points: Vec<&str> = mounted.lines().filter_map(|l| l.split(' ').nth(4)).collect();
    let data = app.own.data.canonicalize().unwrap_or_else(|_| app.own.data.clone());
    data.ancestors().filter(|a| *a != Path::new("/")).any(|a| points.iter().any(|p| Path::new(p) == a))
}

/// How a restart asked for in the app comes about, or nothing when somebody has to do it by hand.
pub fn restarts_through(app: &App) -> &'static str {
    if app.own.reach.has_shell() {
        "desktop"
    } else if !in_container() {
        ""
    } else if variable("KOPIALENS_HA_INGRESS").is_some() {
        "addon"
    } else {
        "container"
    }
}

pub async fn about(app: Shared, asked: Asked) -> Answer {
    let client = asked.caller().address;
    let has_picker = cfg!(windows) && has_screen();
    let (can_mount, missing) = mounting();
    sent(json!({
        "formats": formats(&client),
        "os": system(),
        "docker": in_container(),
        "can_open": has_screen(),
        "file_manager": if cfg!(windows) { "Explorer" } else if cfg!(target_os = "macos") { "Finder" } else { "file manager" },
        "folder_picker": if has_picker && app.own.settings.text("folder_picker") == "native" && is_here(&client) { "native" } else { "browser" },
        "native_picker_possible": has_picker,
        "mount": {"ok": can_mount, "reason": missing, "dir": mount_folder(&app), "host_dir": app.own.settings.text("mount_host_path")},
        "data_persistent": keeps_data(&app),
        "restart": restarts_through(&app),
    }))
}
