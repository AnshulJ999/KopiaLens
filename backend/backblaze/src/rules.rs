//! What Backblaze leaves out. A file in one of its lists is backed up only if none of four kinds of rules removes it:
//! Backblaze's own patterns, those of an editable file, file types, and folders the user chose.

use kopialens_index::text::lower;
use sha2::{Digest, Sha256};

use crate::place::Place;
use crate::read::{attribute, attributes, text};

/// Every part that is given has to fit. An empty one says nothing.
struct Pattern {
    /// What follows the first character of the path.
    begins: String,
    holds: [String; 2],
    lacks: Vec<String>,
    ends: String,
    extension: String,
}

/// The rules in the order they are tried. A rule's number is its place in `names`, counted from 1.
pub struct Rules {
    separator: char,
    extensions: Vec<String>,
    folders: Vec<String>,
    patterns: Vec<(Pattern, u32)>,
    /// `globalext:tmp`, `folder:\windows\`, `mandatory:pagefile.sys`.
    pub names: Vec<String>,
    first_folder: usize,
    /// How many patterns are Backblaze's own.
    pub mandatory: usize,
}

/// The extension Backblaze means: behind the last dot, unless the name begins with it.
pub fn extension(folded_name: &str) -> &str {
    folded_name.rfind('.').filter(|at| *at > 0).map_or("", |at| &folded_name[at + 1..])
}

fn given(value: Option<&String>) -> String {
    value.filter(|v| *v != "*").map(|v| v.to_lowercase()).unwrap_or_default()
}

fn patterns(xml: &str, source: &str, is_mac: bool) -> Vec<(Pattern, String)> {
    let mut out = vec![];
    for (at, start) in xml.match_indices("<excludefname_rule") {
        let element = &xml[at + start.len()..];
        if element.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let Some(element) = element.split_once('>').map(|(e, _)| e) else { break };
        let all = attributes(element);
        let get = |name: &str| all.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v);
        let system = get("osvers").map_or("*".into(), |v| v.to_lowercase());
        let is_for_this = get("plat").is_some_and(|p| p.to_lowercase() == if is_mac { "mac" } else { "win" });
        let is_current = system == "*" || !is_mac && (system == "ten" || system.contains("eleven"));
        if !is_for_this || !is_current {
            continue;
        }
        let pattern = Pattern {
            begins: given(get("skipfirstcharthenstartswith")),
            holds: [given(get("contains_1")), given(get("contains_2"))],
            lacks: given(get("doesnotcontain")).split('|').filter(|p| !p.is_empty()).map(str::to_owned).collect(),
            ends: given(get("endswith")),
            extension: given(get("hasfileextension")),
        };
        let written = |name: &str| get(name).filter(|v| !v.is_empty() && *v != "*").cloned();
        let label = written("endswith")
            .or_else(|| written("contains_1"))
            .or_else(|| written("skipfirstcharthenstartswith"))
            .unwrap_or_else(|| format!("ext:{}", get("hasfileextension").map_or("*", String::as_str)));
        // One without any part would leave out everything
        let says_nothing = [&pattern.begins, &pattern.holds[0], &pattern.holds[1], &pattern.ends, &pattern.extension].iter().all(|p| p.is_empty()) && pattern.lacks.is_empty();
        if !says_nothing {
            out.push((pattern, format!("{source}:{label}")));
        }
    }
    out
}

impl Rules {
    pub fn read(place: &Place, is_mac: bool) -> Rules {
        let about = text(&place.at(&["bzinfo.xml"]));
        let mut folders: Vec<String> = vec![];
        for (at, _) in about.match_indices("<bzdirfilter") {
            let element = about[at..].split('>').next().unwrap_or_default();
            let Some(folder) = attribute(element, "dir").filter(|d| !d.is_empty() && attribute(element, "whichfiles") == Some("none")) else { continue };
            let folder = folder.to_lowercase();
            folders.push(match (is_mac, folder.get(1..2)) {
                (true, _) if folder.ends_with('/') => folder,
                (true, _) => folder + "/",
                // It counts on every drive, so the letter goes
                (false, Some(":")) if folder.len() > 2 => folder[2..].to_owned(),
                (false, _) => folder,
            });
        }
        folders.sort_unstable();
        folders.dedup();
        let mut extensions: Vec<String> = attribute(&about, "excludefiletypes").unwrap_or_default().split(',').map(|e| e.trim().to_lowercase()).filter(|e| !e.is_empty()).collect();
        extensions.sort_unstable();
        extensions.dedup();
        let mut all = patterns(&text(&place.at(&["bzexcluderules_mandatory.xml"])), "mandatory", is_mac);
        let mandatory = all.len();
        all.extend(patterns(&text(&place.at(&["bzexcluderules_editable.xml"])), "editable", is_mac));

        let mut names: Vec<String> = extensions.iter().map(|e| format!("globalext:{e}")).collect();
        let first_folder = names.len();
        names.extend(folders.iter().map(|f| format!("folder:{f}")));
        let mut numbered = vec![];
        for (pattern, name) in all {
            let at = names.iter().position(|n| *n == name).unwrap_or_else(|| {
                names.push(name);
                names.len() - 1
            });
            numbered.push((pattern, at as u32 + 1));
        }
        Rules { separator: if is_mac { '/' } else { '\\' }, extensions, folders, patterns: numbered, names, first_folder, mandatory }
    }

    pub fn folders(&self) -> &[String] {
        &self.folders
    }

    pub fn extensions(&self) -> &[String] {
        &self.extensions
    }

    pub fn editable(&self) -> usize {
        self.patterns.len() - self.mandatory
    }

    /// The number of the rule that leaves a file out, or 0. The path is in lower case; `mount` is the drive's, where
    /// that isn't a letter.
    pub fn of(&self, path: &str, name: &str, mount: &str) -> u32 {
        let extension = extension(name);
        if !extension.is_empty()
            && let Ok(at) = self.extensions.binary_search_by(|e| e.as_str().cmp(extension))
        {
            return at as u32 + 1;
        }
        let is_mac = self.separator == '/';
        let on_drive = if is_mac {
            path.strip_prefix(mount.trim_end_matches('/')).filter(|rest| rest.starts_with('/')).unwrap_or(path)
        } else if path.len() > 2 && path.as_bytes()[1] == b':' {
            &path[2..]
        } else {
            path
        };
        if let Some(at) = self.folders.iter().position(|f| on_drive.starts_with(f.as_str()) || is_mac && path.starts_with(f.as_str())) {
            return (self.first_folder + at) as u32 + 1;
        }
        let path = if is_mac { on_drive } else { path };
        let behind_first = path.chars().next().map_or("", |c| &path[c.len_utf8()..]);
        // Those that ask for a beginning come after those that don't
        let fits = |p: &Pattern| {
            p.holds.iter().all(|h| h.is_empty() || path.contains(h.as_str()))
                && !p.lacks.iter().any(|l| path.contains(l.as_str()))
                && path.ends_with(p.ends.as_str())
                && (p.extension.is_empty() || p.extension == extension)
        };
        let anywhere = self.patterns.iter().filter(|(p, _)| p.begins.is_empty()).find(|(p, _)| fits(p));
        let found = anywhere.or_else(|| self.patterns.iter().filter(|(p, _)| !p.begins.is_empty() && behind_first.starts_with(p.begins.as_str())).find(|(p, _)| fits(p)));
        found.map_or(0, |(_, number)| *number)
    }

    /// Tells one set of rules from another.
    pub fn mark(&self) -> String {
        let mut hash = Sha256::new();
        for name in &self.names {
            hash.update(name.as_bytes());
            hash.update([0]);
        }
        for (p, _) in &self.patterns {
            for part in [&p.begins, &p.holds[0], &p.holds[1], &p.lacks.join("|"), &p.ends, &p.extension] {
                hash.update(part.as_bytes());
                hash.update([0]);
            }
        }
        hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// A rule to paste into Backblaze, made from a file or folder. Nothing is written.
pub fn made(kind: &str, value: &str, is_mac: bool) -> serde_json::Value {
    let value = value.trim();
    let (part, text) = match kind {
        "folder" if is_mac => return serde_json::json!({"how": "Backblaze -> Settings -> Exclusions -> add this folder", "snippet": value}),
        "folder" => return serde_json::json!({"how": "Backblaze app -> Settings -> Exclusions -> add this folder (relative, applies to all drives)", "snippet": value}),
        "editable_endswith" => ("endsWith", lower(value)),
        "editable_contains" => ("contains_1", lower(value)),
        _ => return serde_json::json!({"error": format!("unknown kind '{kind}'")}),
    };
    let parts = ["skipFirstCharThenStartsWith", "contains_1", "contains_2", "doesNotContain", "endsWith", "hasFileExtension"];
    let rest: Vec<String> = parts.iter().map(|p| format!("{p}=\"{}\"", if *p == part { text.as_str() } else { "*" })).collect();
    let snippet = format!("<excludefname_rule plat=\"{}\" osVers=\"*\" ruleIsOptional=\"t\" {} />", if is_mac { "mac" } else { "win" }, rest.join(" "));
    serde_json::json!({
        "how": "Paste into bzexcluderules_editable.xml (advanced; the file is designed to be edited). Then restart Backblaze. KopiaLens does NOT write this for you (read-only).",
        "snippet": snippet,
    })
}
