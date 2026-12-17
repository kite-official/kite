//! Core services shared by the Kite launcher and its tooling.
//!
//! This crate has no UI dependencies: indexing, pinyin matching, ranking,
//! usage statistics, arithmetic evaluation and process launching live here.

pub mod calc;
pub mod home;
pub mod indexer;
pub mod launch;
pub mod pinyin;
pub mod search;
pub mod settings_data;
pub mod usage;
pub mod uwp;

pub use search::{rank, Action, Category, SearchItem};
pub use usage::UsageStore;
