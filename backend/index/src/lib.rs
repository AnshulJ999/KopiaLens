//! The index of a backup repository: every folder, file, and version its snapshots hold, and what each
//! piece of stored data is used by. It is kept as tables on disk ([`store`]), held in memory in a form
//! made for the questions KopiaLens asks, and knows nothing about web requests.

pub mod browse;
pub mod churn;
pub mod column;
mod duckdb;
pub mod error;
pub mod gather;
pub mod groups;
pub mod grow;
pub mod history;
pub mod holding;
pub mod ignore;
pub mod index;
pub mod matching;
pub mod merged;
pub mod model;
pub mod outliers;
pub mod panel;
pub mod price;
pub mod prune;
pub mod reach;
pub mod scope;
pub mod search;
pub mod source;
pub mod store;
pub mod table;
pub mod text;
pub mod typed;
pub mod v1;
pub mod versions;
pub mod writing;

pub use error::{Error, Result};
