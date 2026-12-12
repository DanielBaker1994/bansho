//! Slot views (mirrors the per-view Swift files).

// Modules moved to `ks-core` are re-exported so `crate::<mod>::…` paths stay valid;
// not every re-export is used by every target.
#![allow(unused_imports)]

pub mod confluence;
pub mod confluence_view;
pub mod jira;
pub mod jira_config;
pub mod jira_view;
pub mod jira_search_bar;
pub mod pane_find;
pub mod setup;
pub use ks_core::views::switcher;
pub use ks_core::views::tools;
