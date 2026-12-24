//! Which kopia is used, and where it was found. Only looks at files; asking kopia for its version is a matter of
//! its own.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};

use kopialens_state::settings::Settings;
use kopialens_state::variable;
use serde_json::{Value, json};

/// The version this release was tested with, and the oldest that knows every command it uses. Neither is a limit.
const TESTED: &str = "0.23.1";
const OLDEST: &str = "0.18.0";
const NAME: &str = if cfg!(windows) { "kopia.exe" } else { "kopia" };

/// Finds kopia once, and again when the setting changes.
#[derive(Default)]
pub struct Finder {
    found: Mutex<Option<(String, Option<Found>)>>,
    /// What the kopia that was asked last said of itself.
    version: Mutex<Option<(PathBuf, String)>>,
}

#[derive(Clone)]
pub struct Found {
    pub path: PathBuf,
    /// Where it was found, in the words of the settings screen.
    source: &'static str,
}

/// Every place kopia could be, in the order they are tried. The copy that came with KopiaLens goes before the
/// computer's own, so that what was tested is what runs.
fn places(chosen: &str) -> Vec<(PathBuf, &'static str)> {
    let folder = |name: &str| variable(name).map(PathBuf::from);
    let home = || folder(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
    let mut out: Vec<(PathBuf, &'static str)> = vec![];
    out.extend(variable("KOPIALENS_KOPIA").map(|p| (p.into(), "environment")));
    out.extend((!chosen.is_empty()).then(|| (chosen.into(), "setting")));
    if let Some(own) = std::env::current_exe().ok().as_deref().and_then(Path::parent) {
        out.extend([own.join(NAME), own.join("kopia").join(NAME), own.join("resources").join("kopia").join(NAME)].map(|p| (p, "bundled")));
    }
    let on_path = std::env::var_os("PATH").and_then(|all| std::env::split_paths(&all).map(|f| f.join(NAME)).find(|f| f.is_file()));
    out.extend(on_path.map(|p| (p, "PATH")));
    let usual: Vec<PathBuf> = if cfg!(windows) {
        let (programs, local) = (folder("ProgramFiles").unwrap_or_default(), folder("LOCALAPPDATA").unwrap_or_default());
        vec![
            programs.join("kopia").join(NAME),
            local.join("Microsoft").join("WinGet").join("Links").join(NAME),
            home().join("scoop").join("shims").join(NAME),
            folder("ProgramData").unwrap_or_default().join("chocolatey").join("bin").join(NAME),
            home().join("go").join("bin").join(NAME),
        ]
    } else if cfg!(target_os = "macos") {
        vec!["/opt/homebrew/bin/kopia".into(), "/usr/local/bin/kopia".into(), home().join(".local/bin/kopia")]
    } else {
        ["/usr/bin/kopia", "/usr/local/bin/kopia", "/snap/bin/kopia"].map(PathBuf::from).into_iter().chain([home().join(".local/bin/kopia"), "/opt/kopia/kopia".into()]).collect()
    };
    out.extend(usual.into_iter().map(|p| (p, "install location")));
    out.extend(in_kopiaui().into_iter().map(|p| (p, "KopiaUI")));
    let key = |p: &Path| if cfg!(windows) { p.to_string_lossy().to_lowercase() } else { p.to_string_lossy().into_owned() };
    let mut seen = std::collections::HashSet::new();
    out.retain(|(p, _)| seen.insert(key(p)));
    out
}

/// The kopia inside each KopiaUI that could be installed.
fn in_kopiaui() -> Vec<PathBuf> {
    let folder = |name: &str| variable(name).map(PathBuf::from);
    if cfg!(windows) {
        let local = folder("LOCALAPPDATA");
        let all = [folder("ProgramFiles"), folder("ProgramFiles(x86)"), local.clone(), local.map(|l| l.join("Programs"))];
        all.into_iter().flatten().map(|f| f.join("KopiaUI").join("resources").join("server").join(NAME)).collect()
    } else if cfg!(target_os = "macos") {
        let app = "Applications/KopiaUI.app/Contents/Resources/server/kopia";
        vec![Path::new("/").join(app), folder("HOME").unwrap_or_default().join(app)]
    } else {
        vec!["/opt/KopiaUI/resources/server/kopia".into()]
    }
}

/// Whether KopiaUI is installed and keeps its connections in kopia's own folder. One with a folder `repositories`
/// beside it is used from there, and reads that folder instead.
pub fn has_kopiaui() -> bool {
    in_kopiaui().iter().filter(|p| p.is_file()).any(|kopia| {
        // <KopiaUI>/resources/server/kopia
        let Some(app) = kopia.ancestors().nth(3) else { return false };
        let beside: Vec<PathBuf> = if cfg!(target_os = "macos") {
            app.ancestors().nth(2).map(|p| p.join("repositories")).into_iter().collect()
        } else {
            [Some(app), app.parent()].into_iter().flatten().map(|p| p.join("repositories")).collect()
        };
        !beside.iter().any(|p| p.is_dir())
    })
}

/// kopia's own words, or plainer ones where they wouldn't help.
pub fn explained(said: &str) -> String {
    let low = said.to_lowercase();
    let is_newer = ["can't handle repositories created using version", "unsupported format version", "index version"].iter().any(|w| low.contains(w)) && low.contains("supported");
    if low.contains("repository is not connected") {
        "KopiaLens can't find this repository's connection file, so it can't open it. Connect it again in Settings > Repositories.".into()
    } else if is_newer {
        "This repository uses a newer format than this kopia can read. Point KopiaLens at a newer kopia in Settings > Repositories.".into()
    } else if low.contains("http response to https client") {
        format!("{said} The server uses plain HTTP: tick Use plain HTTP under Advanced options.")
    } else {
        said.to_owned()
    }
}

/// The first three numbers of a version.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.trim_start_matches('v').split(|c: char| !c.is_ascii_digit());
    let mut next = || parts.next().and_then(|p| p.parse().ok());
    Some([next()?, next()?, next().unwrap_or(0)])
}

/// How a kopia compares with the ones this release knows.
fn compared(version: &str) -> &'static str {
    match numbers(version) {
        None => "unknown",
        have if have < numbers(OLDEST) => "older",
        have if have < numbers(TESTED) => "behind",
        have if have > numbers(TESTED) => "newer",
        _ => "ok",
    }
}

/// What a program says to `--version`, in its first word.
fn version_of(file: &Path) -> Result<(bool, String), String> {
    let said =
        crate::run::finish(crate::run::command(&file.display().to_string(), &["--version".to_owned()]), Some(std::time::Duration::from_secs(20))).map_err(|e| e.to_string())?;
    let text = if said.out.trim().is_empty() { said.err } else { said.out };
    Ok((said.code == Some(0), text.trim().to_owned()))
}

/// Whether a file is kopia: it has to run and to tell a version.
pub fn check(file: &Path) -> Result<(), String> {
    if !file.is_file() {
        return Err("That file does not exist.".into());
    }
    let (is_ok, text) = version_of(file).map_err(|e| format!("That file could not be run: {e}"))?;
    if !is_ok || text.is_empty() {
        return Err(if text.is_empty() { "That file ended with an error.".into() } else { text.chars().take(200).collect() });
    }
    let word = text.split_whitespace().next().unwrap_or_default();
    let is_version = word.split_once('.').is_some_and(|(a, b)| !a.is_empty() && a.bytes().all(|c| c.is_ascii_digit()) && b.starts_with(|c: char| c.is_ascii_digit()));
    if is_version { Ok(()) } else { Err("That file did not report a kopia version - is it the kopia program?".into()) }
}

fn can_run(file: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    file.is_file()
}

impl Finder {
    pub fn find(&self, settings: &Settings) -> Option<Found> {
        let chosen = settings.text("kopia_path");
        let mut found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((for_setting, one)) = found.as_ref().filter(|f| f.0 == chosen && f.1.is_some()) {
            debug_assert_eq!(for_setting, &chosen);
            return one.clone();
        }
        let one = places(&chosen).into_iter().find(|(p, _)| can_run(p)).map(|(path, source)| Found { path, source });
        match &one {
            Some(one) => tracing::info!("kopia: {} (from {})", one.path.display(), one.source),
            None => tracing::warn!("kopia wasn't found"),
        }
        *found = Some((chosen, one.clone()));
        one
    }

    /// Asks kopia for its version, which starts it. Done once in the background, never for a page.
    pub fn ask_version(&self, settings: &Settings) {
        let Some(found) = self.find(settings) else { return };
        let mut command = Command::new(&found.path);
        command.arg("--version").stdin(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(NO_WINDOW);
        }
        match command.output() {
            Ok(said) => {
                let text = [said.stdout, said.stderr].concat();
                let version = String::from_utf8_lossy(&text).split_whitespace().next().unwrap_or_default().chars().take(40).collect();
                *self.version.lock().unwrap_or_else(PoisonError::into_inner) = Some((found.path, version));
            }
            Err(e) => tracing::warn!("kopia couldn't be asked for its version: {e}"),
        }
    }

    /// The next question looks for it anew.
    pub fn forget(&self) {
        *self.found.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// Every place that is looked at.
    pub fn searched(&self, settings: &Settings) -> Value {
        places(&settings.text("kopia_path")).iter().map(|(p, s)| json!({"path": p, "source": s})).collect()
    }

    /// Every kopia there is, with its version. Starts each of them.
    pub fn inventory(&self, settings: &Settings) -> Vec<Value> {
        let used = self.find(settings).map(|f| f.path);
        let all: Vec<_> = places(&settings.text("kopia_path")).into_iter().filter(|(p, _)| p.is_file()).collect();
        let versions: Vec<String> =
            all.iter().map(|(p, _)| version_of(p).map_or(String::new(), |(_, t)| t.split_whitespace().next().unwrap_or_default().chars().take(40).collect())).collect();
        let newest = versions.iter().filter_map(|v| numbers(v)).max();
        let first = versions.iter().position(|v| newest.is_some() && numbers(v) == newest);
        let one = |(i, (path, source)): (usize, &(PathBuf, &'static str))| json!({"path": path, "source": source, "version": versions[i], "in_use": used.as_ref() == Some(path), "newest": first == Some(i)});
        all.iter().enumerate().map(one).collect()
    }

    /// What the screens show. Sample data has no kopia behind it and says nothing about this computer's.
    pub fn shown(&self, settings: &Settings, is_sample: bool) -> Value {
        if is_sample {
            return json!({"available": true, "path": "kopia", "source": "demo", "version": "", "tested": TESTED, "bundled": false, "searched": [], "detail": ""});
        }
        let found = self.find(settings);
        let version = self.version.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let version = version.filter(|(of, _)| found.as_ref().is_some_and(|f| f.path == *of)).map(|(_, v)| v).unwrap_or_default();
        let searched: Vec<Value> = if found.is_some() { vec![] } else { places(&settings.text("kopia_path")).iter().map(|(p, s)| json!({"path": p, "source": s})).collect() };
        json!({
            "available": found.is_some(), "path": found.as_ref().map(|f| f.path.display().to_string()).unwrap_or_default(), "source": found.as_ref().map_or("", |f| f.source),
            "version": version, "tested": TESTED, "minimum": OLDEST, "compat": compared(&version), "bundled": found.as_ref().is_some_and(|f| f.source == "bundled"), "searched": searched,
            "detail": if found.is_some() { "" } else { "Kopia was not found. Install Kopia or KopiaUI, or set the path to the kopia program in Settings." },
        })
    }
}
