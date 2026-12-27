//! Every file of a drive: read once, kept fresh, and compared with the indexes of backup repositories.

pub mod compare;
#[cfg(windows)]
pub mod file_table;
pub mod groups;
pub mod history;
pub mod list;
pub mod read;
pub mod record;
pub mod store;
pub mod tree;
pub mod walk;
#[cfg(windows)]
pub mod windows;
