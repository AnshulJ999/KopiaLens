//! Backblaze Personal Backup, read from the files it keeps on a computer: what it backs up, what its rules leave out,
//! and how its uploads go. Nothing in Backblaze's folder is ever written.

pub mod build;
pub mod files;
pub mod history;
pub mod place;
pub mod questions;
pub mod read;
pub mod reports;
pub mod rules;
pub mod takeover;
