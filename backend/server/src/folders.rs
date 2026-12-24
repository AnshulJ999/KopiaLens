//! The folders of this computer: picking one, and showing something in its file manager.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::http::StatusCode;
use kopialens_state::reach::is_here;
use serde_json::{Value, json};

use crate::asked::Asked;
use crate::help::apart;
use crate::refusal::Refusal;
use crate::{Answer, App, Shared, disk, host, run, sent};

const MOST: usize = 5000;
/// Somebody may leave the window of a folder open; it is closed after this long.
const PATIENCE: Duration = Duration::from_secs(300);

/// Shows a file or folder in the file manager. Nothing happens where the computer has no screen.
pub fn show(target: &str) -> bool {
    if !host::has_screen() {
        return false;
    }
    let is_folder = Path::new(target).is_dir();
    let (program, args): (&str, Vec<String>) = if cfg!(windows) {
        ("explorer", if is_folder { vec![target.into()] } else { vec!["/select,".into(), target.into()] })
    } else if cfg!(target_os = "macos") {
        ("open", if is_folder { vec![target.into()] } else { vec!["-R".into(), target.into()] })
    } else {
        let folder = if is_folder { target.to_owned() } else { Path::new(target).parent().map(|p| p.display().to_string()).unwrap_or_default() };
        ("xdg-open", vec![folder])
    };
    let started = run::command(program, &args).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    started.inspect_err(|e| tracing::debug!("{target} couldn't be shown: {e}")).is_ok()
}

fn roots(app: &App) -> Vec<Value> {
    let one = |path: &str| json!({"name": if cfg!(windows) { path.trim_end_matches('\\') } else { path }, "path": path});
    let mut paths: Vec<String> = if cfg!(windows) {
        sysinfo::Disks::new_with_refreshed_list().iter().map(|d| d.mount_point().display().to_string()).filter(|p| p.contains(':')).collect()
    } else {
        ["/".to_owned()].into_iter().chain(disk::drives(app).into_iter().map(|d| d.path).filter(|p| p != "/")).collect()
    };
    paths[usize::from(!cfg!(windows))..].sort_unstable();
    paths.dedup();
    paths.iter().map(|p| one(p)).collect()
}

/// The folders right inside another one. Hidden ones are left out as the file manager does.
fn inside(path: &str) -> std::io::Result<Value> {
    let full = std::path::absolute(path)?;
    if !full.is_dir() {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    let mut found: Vec<(String, PathBuf)> = vec![];
    for entry in std::fs::read_dir(&full)?.flatten() {
        let path = entry.path();
        if path.is_dir() && !is_hidden(&entry) {
            found.push((entry.file_name().to_string_lossy().into_owned(), path));
        }
    }
    found.sort_by_cached_key(|(name, _)| name.to_lowercase());
    let is_cut = found.len() > MOST;
    let shown = full.display().to_string();
    let parent = full.parent().map(|p| p.display().to_string()).filter(|p| *p != shown).unwrap_or_default();
    let folders: Vec<Value> = found.iter().take(MOST).map(|(name, path)| json!({"name": name, "path": path})).collect();
    Ok(json!({"path": shown, "parent": parent, "folders": folders, "truncated": is_cut}))
}

#[cfg(windows)]
fn is_hidden(entry: &std::fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
    entry.metadata().is_ok_and(|m| m.file_attributes() & HIDDEN_OR_SYSTEM != 0)
}

#[cfg(not(windows))]
fn is_hidden(_: &std::fs::DirEntry) -> bool {
    false
}

pub async fn list(app: Shared, asked: Asked) -> Answer {
    let path = asked.query().text_or("path", "");
    if path.is_empty() {
        return sent(json!({"path": "", "parent": "", "folders": apart(move || roots(&app)).await?, "truncated": false}));
    }
    sent(apart(move || inside(&path)).await?.map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Refusal::missing("That folder doesn't exist."),
        std::io::ErrorKind::PermissionDenied => Refusal::Said(StatusCode::FORBIDDEN, "KopiaLens isn't allowed to open that folder.".into()),
        _ => Refusal::failed(e.to_string()),
    })?)
}

/// Windows's own window for picking a folder.
fn picked(initial: &str) -> Option<String> {
    // A program in the background can't bring a window to the front, so the dialog gets an owner that stays on top
    const WINDOW: &str = "Add-Type -AssemblyName System.Windows.Forms, System.Drawing; \
        [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; [System.Windows.Forms.Application]::EnableVisualStyles(); \
        $o = New-Object System.Windows.Forms.Form; $o.TopMost = $true; $o.ShowInTaskbar = $false; \
        $o.Opacity = 0; $o.StartPosition = 'CenterScreen'; $o.Size = New-Object System.Drawing.Size(1, 1); $o.Show(); $o.Activate(); \
        $f = New-Object System.Windows.Forms.FolderBrowserDialog; $f.Description = 'Choose a folder for KopiaLens'; $f.ShowNewFolderButton = $true; \
        if ($env:KL_PICK_INITIAL) { $f.SelectedPath = $env:KL_PICK_INITIAL }; \
        if ($f.ShowDialog($o) -eq 'OK') { [Console]::Out.Write($f.SelectedPath) }; $o.Close()";
    let mut command = run::command("powershell", &["-NoProfile", "-STA", "-Command", WINDOW].map(str::to_owned));
    command.env("KL_PICK_INITIAL", if Path::new(initial).is_dir() { initial } else { "" });
    match run::finish(command, Some(PATIENCE)) {
        Ok(said) => Some(said.out.trim().to_owned()).filter(|p| !p.is_empty()),
        Err(e) => {
            tracing::warn!("the window for picking a folder didn't open: {e}");
            None
        }
    }
}

/// Opens that window on this computer. Only for a browser that runs on it: elsewhere nobody would see it.
pub async fn browse(app: Shared, asked: Asked) -> Answer {
    static IS_OPEN: AtomicBool = AtomicBool::new(false);
    let initial = asked.body()?.value["initial"].as_str().unwrap_or_default().to_owned();
    let may = cfg!(windows) && host::has_screen() && app.own.settings.text("folder_picker") == "native" && is_here(&asked.caller().address);
    let refuse = |text: &str| Err(Refusal::Said(StatusCode::CONFLICT, text.into()));
    if !may {
        return refuse("Browse… shows the folder list here. The Windows dialog opens only when it's chosen under Folder picker in Settings, and only for a browser on this PC.");
    }
    if IS_OPEN.swap(true, Ordering::AcqRel) {
        return refuse("A folder window is already open on this PC. Pick a folder there or close it.");
    }
    let path = apart(move || picked(&initial)).await;
    IS_OPEN.store(false, Ordering::Release);
    sent(json!({"path": path?}))
}

/// Shows what was restored.
pub async fn open(_: Shared, asked: Asked) -> Answer {
    let mut b = asked.body()?;
    let path = b.needed("path");
    b.checked()?;
    if path.is_empty() || !Path::new(&path).exists() {
        return Err(Refusal::missing("That path does not exist."));
    }
    let shown = path.clone();
    apart(move || show(&shown)).await?;
    sent(json!({"opening": path}))
}
