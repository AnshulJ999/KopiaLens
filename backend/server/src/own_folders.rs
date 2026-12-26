//! Where this computer's user keeps their own files: Documents, Pictures, and the like, which can have been moved to
//! another drive or into a cloud folder.

use std::path::{Path, PathBuf};

use kopialens_state::variable;
use serde_json::{Value, json};

use crate::host;

#[cfg(windows)]
fn places(_home: &Path) -> Vec<(&'static str, String)> {
    use known_folders::{KnownFolder, get_known_folder_path};
    [
        ("documents", KnownFolder::Documents),
        ("pictures", KnownFolder::Pictures),
        ("desktop", KnownFolder::Desktop),
        ("music", KnownFolder::Music),
        ("videos", KnownFolder::Videos),
        ("saves", KnownFolder::SavedGames),
        ("downloads", KnownFolder::Downloads),
        ("apps", KnownFolder::RoamingAppData),
    ]
    .into_iter()
    .filter_map(|(id, folder)| Some((id, get_known_folder_path(folder)?.display().to_string())))
    .collect()
}

#[cfg(not(windows))]
fn places(home: &Path) -> Vec<(&'static str, String)> {
    let is_mac = cfg!(target_os = "macos");
    let usual = [
        ("documents", "Documents"),
        ("pictures", "Pictures"),
        ("desktop", "Desktop"),
        ("music", "Music"),
        ("videos", if is_mac { "Movies" } else { "Videos" }),
        ("downloads", "Downloads"),
        ("apps", if is_mac { "Library/Application Support" } else { ".config" }),
    ];
    let mut out: Vec<(&'static str, String)> = usual.into_iter().map(|(id, below)| (id, home.join(below).display().to_string())).collect();
    if !is_mac {
        for (id, path) in named_by_the_desktop(home) {
            if let Some(place) = out.iter_mut().find(|(known, _)| *known == id) {
                place.1 = path;
            }
        }
    }
    out
}

/// What the desktop calls the folders on Linux, in the user's language.
#[cfg(not(windows))]
fn named_by_the_desktop(home: &Path) -> Vec<(String, String)> {
    let base = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map_or_else(|| home.join(".config"), Into::into);
    let text = std::fs::read_to_string(base.join("user-dirs.dirs")).unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let (name, rest) = line.strip_prefix("XDG_")?.split_once("_DIR=\"")?;
            let path = rest.split_once('"').map(|(path, _)| path).filter(|p| !p.is_empty())?;
            let name = name.to_lowercase();
            Some((if name == "download" { "downloads".into() } else { name }, path.replace("$HOME", &home.display().to_string())))
        })
        .collect()
}

/// The usual folders of a user whose home was named, who isn't the one that runs this server.
fn places_of(home: &Path) -> Vec<(&'static str, String)> {
    let apps = if cfg!(windows) { r"AppData\Roaming" } else { ".config" };
    [
        ("documents", "Documents"),
        ("pictures", "Pictures"),
        ("desktop", "Desktop"),
        ("music", "Music"),
        ("videos", "Videos"),
        ("saves", "Saved Games"),
        ("downloads", "Downloads"),
        ("apps", apps),
    ]
    .map(|(id, below)| (id, home.join(below).display().to_string()))
    .into()
}

/// The user's own folders that exist: those of who runs this server, or, for a service, of the home folder in
/// `KOPIALENS_USER_FOLDER`. In a container there are none, since its home isn't anyone's.
pub fn found() -> Value {
    let named = variable("KOPIALENS_USER_FOLDER").map(PathBuf::from);
    let is_named = named.is_some();
    let Some(home) = named.or_else(std::env::home_dir).filter(|h| !host::in_container() && h.is_dir()) else { return json!({"home": "", "folders": []}) };
    let shown = home.display().to_string();
    let folders: Vec<Value> = if is_named { places_of(&home) } else { places(&home) }
        .into_iter()
        .map(|(id, path)| (id, path.trim_end_matches(['\\', '/']).to_owned()))
        .filter(|(_, path)| *path != shown && Path::new(path).is_dir())
        .map(|(id, path)| json!({"id": id, "path": path}))
        .collect();
    json!({"home": shown, "folders": folders})
}
