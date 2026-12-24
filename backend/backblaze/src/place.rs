//! Where Backblaze keeps its data, which drives it covers, and which computer it belongs to. Whether that is a Windows
//! computer or a Mac follows from the data, never from the computer that reads it: the folder may be a shared one.

use std::fs;
use std::io::{BufRead, BufReader, ErrorKind};
use std::path::{Path, PathBuf};

use kopialens_index::text::lower;

use crate::read::{attribute, names_in, text, whole_attribute};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Open,
    /// It is there and may not be read.
    Blocked,
    Missing,
}

/// Backblaze's data folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place(pub PathBuf);

/// One drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    /// `C` on Windows, the name of its file list on a Mac.
    pub key: String,
    pub guid: String,
    /// `C:\`, `/`, or `/Volumes/Photos`.
    pub mount: String,
    /// What is shown: `C:` or the mount.
    pub label: String,
    pub list: PathBuf,
}

impl Volume {
    pub fn separator(&self) -> char {
        if self.mount.starts_with('/') { '/' } else { '\\' }
    }

    /// The mount with a separator at its end: every path on the drive begins with it.
    pub fn root(&self) -> String {
        let separator = self.separator();
        if self.mount.ends_with(separator) { self.mount.clone() } else { format!("{}{separator}", self.mount) }
    }
}

/// The drives, and whose they are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Volumes {
    pub is_mac: bool,
    pub all: Vec<Volume>,
}

impl Volumes {
    pub fn separator(&self) -> char {
        if self.is_mac { '/' } else { '\\' }
    }

    pub fn platform(&self) -> &'static str {
        if self.is_mac { "mac" } else { "windows" }
    }

    pub fn get(&self, key: &str) -> Option<&Volume> {
        self.all.iter().find(|v| v.key == key)
    }

    /// The drive a path is on: its letter, or the longest mount that holds it.
    pub fn key_for(&self, path: &str) -> String {
        if !self.is_mac {
            let mut letters = path.chars();
            return match (letters.next(), letters.next()) {
                (Some(letter), Some(':')) => letter.to_uppercase().collect(),
                _ => String::new(),
            };
        }
        let path = lower(path);
        let holds = |v: &&Volume| {
            let root = lower(&v.root());
            path.starts_with(&root) || path == root.trim_end_matches('/')
        };
        self.all.iter().filter(holds).max_by_key(|v| v.root().len()).map(|v| v.key.clone()).unwrap_or_default()
    }

    /// The folder this many levels below its drive that holds a path, or the path itself where it isn't that deep.
    pub fn folder_at(&self, path: &str, depth: usize) -> String {
        let separator = self.separator();
        let mounts = self.all.iter().filter(|v| self.is_mac && v.mount != "/").map(|v| v.mount.as_str());
        let mount = mounts.filter(|m| path.strip_prefix(*m).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))).max_by_key(|m| m.len());
        let parts = mount.map_or(1, |m| m.matches('/').count() + 1) + depth;
        path.match_indices(separator).nth(parts - 1).map_or_else(|| path.to_owned(), |(at, _)| path[..at].to_owned())
    }
}

/// Where Backblaze keeps its data on this computer. `None`: it doesn't run on such a system.
pub fn usual() -> Option<PathBuf> {
    if cfg!(windows) {
        let shared = std::env::var_os("ProgramData").map_or_else(|| PathBuf::from(r"C:\ProgramData"), PathBuf::from);
        return Some(shared.join("Backblaze").join("bzdata"));
    }
    cfg!(target_os = "macos").then(|| PathBuf::from("/Library/Backblaze.bzpkg/bzdata"))
}

pub const BLOCKED_ON_A_MAC: &str = "allow KopiaLens in System Settings › Privacy & Security › Full Disk Access";

fn from_hex(hex: &str) -> Option<String> {
    let digit = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let bytes: Option<Vec<u8>> = hex.as_bytes().as_chunks::<2>().0.iter().map(|[a, b]| Some(digit(*a)? << 4 | digit(*b)?)).collect();
    bytes.filter(|_| hex.len().is_multiple_of(2)).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// `v0005_c____filelist.dat` -> its drive's number and what stands for the drive.
fn parts_of_name(name: &str) -> Option<(&str, &str)> {
    const END: &str = "filelist.dat";
    let at = name.len().checked_sub(END.len()).filter(|at| name.is_char_boundary(*at) && name[*at..].eq_ignore_ascii_case(END))?;
    let (guid, token) = name[..at].strip_suffix('_')?.split_once('_')?;
    let token = token.trim_end_matches('_');
    let is_guid = guid.len() > 1 && guid.starts_with(['v', 'V']) && guid[1..].bytes().all(|b| b.is_ascii_hexdigit());
    (is_guid && !token.is_empty()).then_some((guid, token))
}

impl Place {
    pub fn at(&self, parts: &[&str]) -> PathBuf {
        parts.iter().fold(self.0.clone(), |path, part| path.join(part))
    }

    pub fn report(&self, name: &str) -> PathBuf {
        self.at(&["bzreports", name])
    }

    pub fn exists(&self) -> bool {
        self.0.is_dir()
    }

    pub fn access(&self) -> Access {
        for folder in [self.0.clone(), self.at(&["bzfilelists"])] {
            match fs::read_dir(folder) {
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::PermissionDenied => return Access::Blocked,
                Err(_) => return Access::Missing,
            }
        }
        Access::Open
    }

    /// The finished file list of each drive. Lists of a scan that is still going on have other names.
    fn lists(&self) -> Vec<(PathBuf, String, String)> {
        let folder = self.at(&["bzfilelists"]);
        let names = names_in(&folder);
        names.iter().filter_map(|n| parts_of_name(n).map(|(guid, token)| (folder.join(n), guid.to_owned(), token.to_owned()))).collect()
    }

    pub fn volumes(&self) -> Volumes {
        let about = text(&self.at(&["bzvolumes.xml"]));
        let mounts: Vec<(&str, String)> = about
            .match_indices("bzVolumeGuid=\"")
            .filter_map(|(at, _)| {
                let element = about[at..].split('>').next()?;
                Some((attribute(element, "bzVolumeGuid")?, from_hex(attribute(element, "mountPointPathHex")?)?))
            })
            .collect();
        let lists = self.lists();
        let is_mac = lists.iter().any(|(_, _, token)| token.chars().count() != 1) || mounts.iter().any(|(_, m)| m.starts_with('/'));
        let mut all: Vec<Volume> = vec![];
        for (list, guid, token) in lists {
            let known = mounts.iter().find(|(g, _)| *g == guid).map(|(_, m)| m.clone()).filter(|m| !m.is_empty());
            let (key, mount, label) = if is_mac {
                let safe: String = token.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
                let safe = safe.split('_').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("_");
                let base = if safe.is_empty() { "volume".to_owned() } else { safe };
                let key = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base}-{n}"))).find(|k| all.iter().all(|v| v.key != *k)).unwrap_or(base);
                let mount = known.unwrap_or_else(|| if token.eq_ignore_ascii_case("root") { "/".into() } else { format!("/Volumes/{token}") });
                let mount = Some(mount.trim_end_matches('/')).filter(|m| !m.is_empty()).unwrap_or("/").to_owned();
                (key, mount.clone(), mount)
            } else {
                let key = token.to_uppercase();
                let by_letter = || mounts.iter().rev().find(|(_, m)| m.chars().next().is_some_and(|c| c.to_uppercase().to_string() == key)).map(|(_, m)| m.clone());
                (key.clone(), known.or_else(by_letter).unwrap_or_else(|| format!("{key}:\\")), format!("{key}:"))
            };
            // Two lists of one drive: the later one counts
            all.retain(|v| v.key != key);
            all.push(Volume { key, guid, mount, label, list });
        }
        if is_mac {
            all.sort_by_key(|v| v.mount.to_lowercase())
        } else {
            all.sort_by(|a, b| a.key.cmp(&b.key))
        }
        Volumes { is_mac, all }
    }

    /// The name Backblaze shows for the computer, as `my-pc_2026_08_19` when it was set up again.
    fn full_name(&self) -> String {
        whole_attribute(&text(&self.at(&["bzinfo.xml"])), "online_hostname").unwrap_or_default().trim().to_owned()
    }

    /// The computer's name without the day Backblaze adds.
    pub fn computer(&self) -> String {
        let name = self.full_name();
        let shape: String = name.chars().rev().take(11).map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
        if shape == "00_00_0000_" { name[..name.len() - 11].to_owned() } else { name }
    }

    /// Whether this is the computer's own Backblaze. `setting`: "this", "other", or "auto", where the usual folder is and
    /// a shared one goes by the name.
    pub fn is_of_this_computer(&self, setting: &str, here: &str) -> bool {
        match setting {
            "this" => return true,
            "other" => return false,
            _ => {}
        }
        if usual().is_some_and(|u| is_same_folder(&u, &self.0)) {
            return true;
        }
        let name = self.full_name().to_lowercase();
        let short = |n: &str| n.split('.').next().unwrap_or_default().trim().to_lowercase();
        let names = [short(here), short(&std::env::var("COMPUTERNAME").unwrap_or_default())];
        name.is_empty() || names.iter().filter(|h| !h.is_empty()).any(|h| name == *h || name.starts_with(&format!("{h}_")))
    }

    /// When Backblaze began its newest finished scan, in seconds since 1970.
    pub fn newest_scan(&self) -> Option<f64> {
        let first_line = |(path, _, _): (PathBuf, _, _)| {
            let mut line = vec![];
            BufReader::new(fs::File::open(path).ok()?).read_until(b'\n', &mut line).ok()?;
            scan_start(&String::from_utf8_lossy(&line))
        };
        self.lists().into_iter().filter_map(first_line).max_by(f64::total_cmp)
    }
}

/// Backblaze writes `# GmtMillisThisListWasStarted: 000001a1bf34e5bc, ...`; without the colon the number isn't in hex.
fn scan_start(line: &str) -> Option<f64> {
    let rest = line.strip_prefix('#')?.trim_start().strip_prefix("GmtMillisThisListWasStarted")?;
    let (rest, radix) = rest.strip_prefix(':').map_or((rest, 10), |r| (r, 16));
    let number: String = rest.trim_start().chars().take_while(char::is_ascii_hexdigit).collect();
    Some(i64::from_str_radix(&number, radix).ok()? as f64 / 1000.0).filter(|t| *t > 0.0)
}

pub fn is_same_folder(a: &Path, b: &Path) -> bool {
    let plain = |p: &Path| {
        let text = p.components().collect::<PathBuf>().display().to_string();
        if cfg!(windows) { text.to_lowercase() } else { text }
    };
    plain(a) == plain(b)
}
