//! What a policy can hold, as the editor shows it.

use serde::Serialize;

#[derive(Serialize, Clone, Copy)]
#[serde(untagged)]
pub enum Plain {
    Yes(bool),
    Number(i64),
}

/// One field. `kind` says how it goes with the policies above: `optional` can be set or left to them, `plain`
/// counts as unset when it is zero or empty, a `list` replaces theirs, `concat` adds to theirs unless `flag` is
/// set, and `local` holds only for the folder itself.
#[derive(Serialize, Clone, Copy)]
pub struct Field {
    pub path: &'static str,
    pub section: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<&'static str>,
    pub label: &'static str,
    pub help: &'static str,
    #[serde(rename = "type")]
    pub value: &'static str,
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flag: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<Plain>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub global_only: Option<bool>,
}

const NONE: Field = Field { path: "", section: "", group: None, label: "", help: "", value: "", kind: "", options: None, flag: None, default: None, global_only: None };

#[rustfmt::skip]
pub const FIELDS: [Field; 45] = [
    Field { path: "retention.keepLatest", section: "retention", label: "Keep latest", help: "The newest snapshots, whatever their age", value: "int", kind: "optional", ..NONE },
    Field { path: "retention.keepHourly", section: "retention", label: "Keep hourly", help: "One per hour, for this many hours", value: "int", kind: "optional", ..NONE },
    Field { path: "retention.keepDaily", section: "retention", label: "Keep daily", help: "One per day, for this many days", value: "int", kind: "optional", ..NONE },
    Field { path: "retention.keepWeekly", section: "retention", label: "Keep weekly", help: "One per week, for this many weeks", value: "int", kind: "optional", ..NONE },
    Field { path: "retention.keepMonthly", section: "retention", label: "Keep monthly", help: "One per month, for this many months", value: "int", kind: "optional", ..NONE },
    Field { path: "retention.keepAnnual", section: "retention", label: "Keep annual", help: "One per year, for this many years", value: "int", kind: "optional", ..NONE },
    Field { path: "retention.ignoreIdenticalSnapshots", section: "retention", label: "Skip identical snapshots", help: "Don't keep a new snapshot when nothing changed", value: "bool", kind: "optional", default: Some(Plain::Yes(false)), ..NONE },
    Field { path: "scheduling.intervalSeconds", section: "schedule", label: "Snapshot every", help: "A fixed interval", value: "interval", kind: "plain", ..NONE },
    Field { path: "scheduling.timeOfDay", section: "schedule", label: "Times of day", help: "Added to the times set above this policy", value: "tod", kind: "concat", flag: Some("scheduling.noParentTimeOfDay"), ..NONE },
    Field { path: "scheduling.noParentTimeOfDay", section: "schedule", label: "Ignore times set above", help: "Use only this policy's times of day", value: "flag", kind: "plain", ..NONE },
    Field { path: "scheduling.cron", section: "schedule", label: "Cron", help: "One line per schedule. Replaces the lines set above.", value: "cron", kind: "list", ..NONE },
    Field { path: "scheduling.runMissed", section: "schedule", label: "Run missed snapshots", help: "Run once after the computer was off at a scheduled time", value: "bool", kind: "optional", default: Some(Plain::Yes(false)), ..NONE },
    Field { path: "scheduling.manual", section: "schedule", label: "Manual only", help: "Never runs on a schedule. Can't be combined with other schedule settings.", value: "flag", kind: "plain", ..NONE },
    Field { path: "files.ignoreDotFiles", section: "files", label: "Rule files", help: "File names that hold extra exclusion rules, like .kopiaignore", value: "strlist", kind: "list", ..NONE },
    Field { path: "files.noParentDotFiles", section: "files", label: "Ignore rule files set above", help: "Use only this policy's rule files", value: "flag", kind: "plain", ..NONE },
    Field { path: "files.ignoreCacheDirs", section: "files", label: "Skip cache folders", help: "Folders marked with a CACHEDIR.TAG file", value: "bool", kind: "optional", default: Some(Plain::Yes(true)), ..NONE },
    Field { path: "files.maxFileSize", section: "files", label: "Skip files larger than", help: "Bigger files are left out", value: "bytes", kind: "plain", ..NONE },
    Field { path: "files.oneFileSystem", section: "files", label: "Stay on one drive", help: "Don't follow into other mounted drives", value: "bool", kind: "optional", default: Some(Plain::Yes(false)), ..NONE },
    Field { path: "compression.compressorName", section: "compression", label: "Compression", help: "How file data is compressed", value: "select", kind: "plain", options: Some("compressors"), ..NONE },
    Field { path: "metadataCompression.compressorName", section: "compression", label: "Metadata compression", help: "Folder listings and other metadata", value: "select", kind: "plain", options: Some("compressors"), ..NONE },
    Field { path: "compression.onlyCompress", section: "compression", label: "Only compress", help: "File extensions to compress. Added to the list set above.", value: "strlist", kind: "concat", flag: Some("compression.noParentOnlyCompress"), ..NONE },
    Field { path: "compression.noParentOnlyCompress", section: "compression", label: "Ignore the Only compress list set above", help: "Use only this policy's list", value: "flag", kind: "plain", ..NONE },
    Field { path: "compression.neverCompress", section: "compression", label: "Never compress", help: "File extensions to store as they are. Added to the list set above.", value: "strlist", kind: "concat", flag: Some("compression.noParentNeverCompress"), ..NONE },
    Field { path: "compression.noParentNeverCompress", section: "compression", label: "Ignore the Never compress list set above", help: "Use only this policy's list", value: "flag", kind: "plain", ..NONE },
    Field { path: "compression.minSize", section: "compression", label: "Smallest file to compress", help: "Smaller files are stored as they are", value: "bytes", kind: "plain", ..NONE },
    Field { path: "compression.maxSize", section: "compression", label: "Largest file to compress", help: "Bigger files are stored as they are", value: "bytes", kind: "plain", ..NONE },
    Field { path: "errorHandling.ignoreFileErrors", section: "advanced", group: Some("Error handling"), label: "Ignore file read errors", help: "A file that can't be read doesn't fail the snapshot", value: "bool", kind: "optional", default: Some(Plain::Yes(false)), ..NONE },
    Field { path: "errorHandling.ignoreDirectoryErrors", section: "advanced", group: Some("Error handling"), label: "Ignore folder read errors", help: "A folder that can't be read doesn't fail the snapshot", value: "bool", kind: "optional", default: Some(Plain::Yes(false)), ..NONE },
    Field { path: "errorHandling.ignoreUnknownTypes", section: "advanced", group: Some("Error handling"), label: "Ignore unknown file types", help: "Sockets, devices and similar", value: "bool", kind: "optional", default: Some(Plain::Yes(true)), ..NONE },
    Field { path: "upload.maxParallelSnapshots", section: "advanced", group: Some("Upload"), label: "Snapshots at the same time", help: "Global, user and computer policies only", value: "int", kind: "optional", global_only: Some(true), ..NONE },
    Field { path: "upload.maxParallelFileReads", section: "advanced", group: Some("Upload"), label: "Files read at the same time", help: "Blank means automatic", value: "int", kind: "optional", ..NONE },
    Field { path: "upload.parallelUploadAboveSize", section: "advanced", group: Some("Upload"), label: "Upload in parts above", help: "Bigger files upload in parallel parts", value: "bytes", kind: "optional", ..NONE },
    Field { path: "actions.beforeSnapshotRoot", section: "advanced", group: Some("Snapshot scripts"), label: "Before snapshot", help: "Runs before the whole snapshot starts", value: "action", kind: "optional", ..NONE },
    Field { path: "actions.afterSnapshotRoot", section: "advanced", group: Some("Snapshot scripts"), label: "After snapshot", help: "Runs after it finishes", value: "action", kind: "optional", ..NONE },
    Field { path: "actions.beforeFolder", section: "advanced", group: Some("Snapshot scripts"), label: "Before this folder", help: "Only on this policy, never inherited", value: "action", kind: "local", ..NONE },
    Field { path: "actions.afterFolder", section: "advanced", group: Some("Snapshot scripts"), label: "After this folder", help: "Only on this policy, never inherited", value: "action", kind: "local", ..NONE },
    Field { path: "osSnapshots.volumeShadowCopy.enable", section: "advanced", group: Some("Windows shadow copy"), label: "Use shadow copy", help: "Backs up open or locked files from a frozen copy of the drive. Needs admin rights.", value: "vss", kind: "optional", default: Some(Plain::Number(0)), ..NONE },
    Field { path: "splitter.algorithm", section: "advanced", group: Some("Splitter"), label: "Splitter override", help: "How files are cut into chunks", value: "select", kind: "plain", options: Some("splitters"), ..NONE },
    Field { path: "logging.directories.snapshotted", section: "advanced", group: Some("Logging"), label: "Folders backed up", help: "", value: "loglevel", kind: "optional", ..NONE },
    Field { path: "logging.directories.ignored", section: "advanced", group: Some("Logging"), label: "Folders skipped", help: "", value: "loglevel", kind: "optional", ..NONE },
    Field { path: "logging.entries.snapshotted", section: "advanced", group: Some("Logging"), label: "Files backed up", help: "", value: "loglevel", kind: "optional", ..NONE },
    Field { path: "logging.entries.ignored", section: "advanced", group: Some("Logging"), label: "Files skipped", help: "", value: "loglevel", kind: "optional", ..NONE },
    Field { path: "logging.entries.cacheHit", section: "advanced", group: Some("Logging"), label: "Files unchanged", help: "", value: "loglevel", kind: "optional", ..NONE },
    Field { path: "logging.entries.cacheMiss", section: "advanced", group: Some("Logging"), label: "Files read again", help: "", value: "loglevel", kind: "optional", ..NONE },
    Field { path: "noParent", section: "advanced", group: Some("Inheritance"), label: "Stop applying parent policies", help: "Nothing above this policy applies here, kopia's own defaults included", value: "flag", kind: "plain", ..NONE },
];
