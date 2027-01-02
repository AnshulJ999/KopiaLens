//! What the computer KopiaLens runs on can do for the person using it, and how it writes numbers and dates.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::process::{Command, Stdio};
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};

use kopialens_state::reach::is_here;
use kopialens_state::variable;
use serde_json::{Map, Value, json};

use crate::asked::Asked;
use crate::{Answer, App, Shared, sent};

/// Whether these folders are there. Windows can take more than a minute to say so about a computer that is off, and a disk
/// that sleeps has to wake up first, so each drive and each share is asked on its own. What hasn't answered after a few
/// seconds is left out.
pub fn folders_there(all: impl IntoIterator<Item = String>) -> BTreeMap<String, bool> {
    const PATIENCE: Duration = Duration::from_secs(5);
    let mut places: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for path in all {
        let place = match path.strip_prefix(r"\\") {
            Some(share) => share.split('\\').take(2).collect::<Vec<_>>().join("\\"),
            None => path.chars().take(2).collect(),
        };
        places.entry(place.to_lowercase()).or_default().push(path);
    }
    let (tell, heard) = mpsc::channel();
    for paths in places.into_values() {
        let tell = tell.clone();
        std::thread::spawn(move || {
            for path in paths {
                let is_there = Path::new(&path).is_dir();
                let _ = tell.send((path, is_there));
            }
        });
    }
    drop(tell);
    let until = Instant::now() + PATIENCE;
    let mut out = BTreeMap::new();
    while let Ok((path, is_there)) = heard.recv_timeout(until.saturating_duration_since(Instant::now())) {
        out.insert(path, is_there);
    }
    out
}

pub fn in_container() -> bool {
    variable("KOPIALENS_IN_DOCKER").as_deref() == Some("1") || Path::new("/.dockerenv").exists()
}

/// Whether a folder outlives this container.
pub fn is_data_kept(folder: &Path) -> bool {
    if !in_container() {
        return true;
    }
    let mounted = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let points: Vec<&str> = mounted.lines().filter_map(|l| l.split(' ').nth(4)).collect();
    let folder = folder.canonicalize().unwrap_or_else(|_| folder.to_owned());
    folder.ancestors().filter(|a| *a != Path::new("/")).any(|a| points.iter().any(|p| Path::new(p) == a))
}

/// The folders attached to this container, without the system's and KopiaLens's own.
pub fn attached_folders(app: &App) -> Vec<String> {
    const SYSTEM: [&str; 11] = ["/proc", "/sys", "/dev", "/etc", "/run", "/tmp", "/var/run", "/usr", "/lib", "/opt", "/boot"];
    let is_below = |path: &str, root: &str| path == root || path.strip_prefix(root.trim_end_matches('/')).is_some_and(|rest| rest.starts_with('/'));
    let own: Vec<String> = [Some(app.own.data.display().to_string()), mount_folder(app)].into_iter().flatten().collect();
    let mut out: Vec<String> = vec![];
    for line in std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default().lines() {
        let Some(point) = line.split(' ').nth(4).map(unescaped).filter(|p| p != "/" && !p.is_empty()) else { continue };
        let is_ours = SYSTEM.iter().copied().chain(own.iter().map(String::as_str)).any(|r| is_below(&point, r));
        if !is_ours && !out.contains(&point) && Path::new(&point).is_dir() {
            out.push(point);
        }
    }
    out.sort_unstable();
    out
}

/// The kernel writes spaces and the like as `\\040`.
fn unescaped(text: &str) -> String {
    let mut out: Vec<u8> = vec![];
    let mut rest = text.as_bytes();
    while let Some((first, after)) = rest.split_first() {
        let code = after.get(..3).filter(|c| *first == b'\\' && c.iter().all(|d| (b'0'..=b'7').contains(d)));
        match code.and_then(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 8).ok()) {
            Some(byte) => {
                out.push(byte);
                rest = &after[3..];
            }
            None => {
                out.push(*first);
                rest = after;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The computer's memory, and what the container may take of it.
fn memories() -> (u64, Option<u64>) {
    let Ok(mut system) = sysinfo::System::new() else { return (0, None) };
    system.refresh_memory();
    (system.total_memory(), system.cgroup_limits().map(|c| c.total_memory).filter(|c| *c < system.total_memory()))
}

/// Bytes of memory KopiaLens may use at most. 0: not known.
pub fn memory() -> u64 {
    let (all, allowed) = memories();
    allowed.unwrap_or(all)
}

pub fn is_memory_limited() -> bool {
    memories().1.is_some()
}

/// The disks and mounted folders of this computer.
pub fn disks() -> Vec<sysinfo::Disk> {
    sysinfo::Disks::new_with_refreshed_list().map(Into::into).unwrap_or_default()
}

/// Bytes that are free on the disk a folder lies on.
pub fn free_space(folder: &Path) -> Option<u64> {
    space(folder).map(|(_, free)| free)
}

/// How large that disk is, and what is free there.
pub fn space(folder: &Path) -> Option<(u64, u64)> {
    kopialens_disk::volume::space_of(&folder.canonicalize().ok()?)
}

/// The same for a folder that may lie on a share that is off. `None` also if it takes too long.
pub fn space_soon(folder: &Path) -> Option<(u64, u64)> {
    let (tell, heard) = mpsc::channel();
    let folder = folder.to_owned();
    std::thread::spawn(move || {
        let _ = tell.send(space(&folder));
    });
    heard.recv_timeout(Duration::from_millis(500)).ok()?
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

pub fn has_screen() -> bool {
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

/// The program that takes a mounted folder away on Linux.
pub fn unmounter() -> Option<PathBuf> {
    program("fusermount3").or_else(|| program("fusermount"))
}

/// A mount as the person finds it: outside of a container its folder has another name.
pub fn shown_mount(app: &App, path: &str) -> String {
    let outside = app.own.settings.text("mount_host_path");
    let below = mount_folder(app).and_then(|root| path.strip_prefix(root.trim_end_matches('/')).map(str::to_owned));
    match below.filter(|b| !outside.trim().is_empty() && (b.is_empty() || b.starts_with('/'))) {
        Some(below) => format!("{}{below}", outside.trim().trim_end_matches(['/', '\\'])),
        None => path.to_owned(),
    }
}

/// Whether kopia can show a snapshot as a folder here, and if not, what is missing.
pub fn mounting() -> (bool, &'static str) {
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
    if unmounter().is_none() {
        return (false, "Mounting needs fusermount3 (install the fuse3 package).");
    }
    (true, "")
}

/// The folder snapshots are shown under. Windows uses drive letters.
pub fn mount_folder(app: &App) -> Option<String> {
    if cfg!(windows) {
        return None;
    }
    let chosen = variable("KOPIALENS_MOUNT_DIR").or_else(|| Some(app.own.settings.text("mount_dir")).filter(|t| !t.is_empty()));
    Some(chosen.unwrap_or_else(|| app.own.data.join("mounts").display().to_string()))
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
        "data_persistent": app.is_demo || is_data_kept(&app.own.data),
        "restart": restarts_through(&app),
    }))
}
