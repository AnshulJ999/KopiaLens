//! Where KopiaLens keeps its data, and on which port it listens. Settled before anything of it is read.

use std::fs;
use std::path::{Path, PathBuf};

use kopialens_state::document::read_json;
use kopialens_state::files::save;
use kopialens_state::schedule::number;
use kopialens_state::settings::truth;
use kopialens_state::{now, variable};
use serde_json::{Value, json};

use crate::own::Own;

/// The layout of the data folder. Every KopiaLens since 1.0 writes this one.
pub const LAYOUT: i64 = 5;
const PORT: u16 = 7123;
const STAMP: &str = "data_version.json";
/// Lies beside the app in a portable copy, and may name its data folder.
const PORTABLE: &str = "KopiaLens-portable.txt";
/// Names it too, and isn't part of the download, so a new version put over the copy keeps it.
const PORTABLE_DATA: &str = "KopiaLens-data.txt";

/// The folder a line `data=<path>` names.
fn data_line(file: &Path) -> Option<String> {
    let text = String::from_utf8_lossy(&fs::read(file).ok()?).into_owned();
    text.trim_start_matches('\u{feff}').lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        let value = value.trim().trim_matches('"');
        (key.trim().eq_ignore_ascii_case("data") && !value.is_empty()).then(|| value.to_owned())
    })
}

fn portable() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    // Beside the desktop app, which has the server beside it or in a folder of its own
    let place = program.ancestors().skip(1).take(2).find(|d| d.join(PORTABLE).is_file())?;
    let named = data_line(&place.join(PORTABLE_DATA)).or_else(|| data_line(&place.join(PORTABLE)));
    Some(place.join(named.unwrap_or_else(|| "data".into())))
}

fn usual() -> Option<PathBuf> {
    let home = std::env::home_dir();
    if cfg!(windows) {
        variable("LOCALAPPDATA").map(PathBuf::from).or_else(|| home.map(|h| h.join("AppData").join("Local"))).map(|d| d.join("KopiaLens"))
    } else if cfg!(target_os = "macos") {
        home.map(|h| h.join("Library").join("Application Support").join("KopiaLens"))
    } else {
        variable("XDG_DATA_HOME").map(PathBuf::from).or_else(|| home.map(|h| h.join(".local").join("share"))).map(|d| d.join("kopialens"))
    }
}

/// The data folder: a portable copy's own, the one the environment names, or this account's usual one.
pub fn data() -> Result<PathBuf, String> {
    if let Some(chosen) = portable().or_else(|| variable("KOPIALENS_DATA_DIR").map(PathBuf::from)) {
        return Ok(chosen);
    }
    // A build without a version is somebody's test, and must not open the installed copy's data by itself
    if env!("CARGO_PKG_VERSION") == "0.0.0" {
        return Err("KOPIALENS_DATA_DIR isn't set".into());
    }
    usual().ok_or_else(|| "this account has no home folder, so KOPIALENS_DATA_DIR has to name the data folder".into())
}

/// The port: from the environment, the settings, or the usual one.
pub fn port(own: &Own) -> u16 {
    let is_port = |p: &f64| p.fract() == 0.0 && (1.0..=65535.0).contains(p);
    let saved = number(&own.settings.get("port")).filter(is_port).map_or(PORT, |p| p as u16);
    let Some(wished) = variable("KOPIALENS_PORT") else { return saved };
    wished.parse().ok().filter(|p| *p > 0).unwrap_or_else(|| {
        tracing::warn!("KOPIALENS_PORT is {wished:?}, which isn't a port number: using {saved}");
        saved
    })
}

fn has_old_index(data: &Path) -> bool {
    let folders = fs::read_dir(data).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("repo"));
    folders.map(|e| e.path().join("manifest.json")).any(|m| m.is_file())
}

/// The version a data folder is stamped with.
pub fn stamp(data: &Path) -> Option<i64> {
    fs::read(data.join(STAMP)).ok().and_then(|t| read_json(&t)).and_then(|v| v["version"].as_i64())
}

/// Refuses a data folder from before 1.0. Its password and its encryption stand in places nothing reads any more, so
/// opening it would leave it without either.
pub fn check(data: &Path, config: &Path) -> Result<(), String> {
    let is_old = match stamp(data) {
        Some(version) => version < LAYOUT,
        None => {
            let settings: Value = fs::read(config.join("settings.json")).ok().and_then(|t| read_json(&t)).unwrap_or_default();
            truth(&settings["kopialens"]["auth_password_hash"]) || has_old_index(data)
        }
    };
    if is_old {
        return Err(format!(
            "The data folder {} is from a KopiaLens before 1.0. Open it once with KopiaLens 1.1, which brings it up to date, and then with this version.",
            data.display()
        ));
    }
    Ok(())
}

/// Stamps a new data folder.
pub fn mark(data: &Path) {
    if data.join(STAMP).exists() {
        return;
    }
    let text = json!({"version": LAYOUT, "app": LAYOUT, "at": now()}).to_string();
    if let Err(e) = save(&data.join(STAMP), text.as_bytes()) {
        tracing::warn!("{STAMP} couldn't be written: {e}");
    }
}
