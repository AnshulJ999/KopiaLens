//! Every file of a drive: read once, kept fresh, and compared with the indexes of backup repositories.

pub mod compare;
#[cfg(windows)]
pub mod everything;
#[cfg(windows)]
pub mod file_table;
pub mod groups;
pub mod hashes;
pub mod history;
pub mod job;
#[cfg(target_os = "linux")]
mod linux;
pub mod list;
#[cfg(target_os = "macos")]
pub mod mac;
pub mod read;
pub mod record;
pub mod sent;
pub mod store;
pub mod sums;
pub mod tree;
pub mod uploads;
pub mod volume;
pub mod walk;
#[cfg(windows)]
pub mod windows;
