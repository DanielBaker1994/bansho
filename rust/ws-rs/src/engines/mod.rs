//! Foundation-only engines + Python-facing facades (mirrors the leaf Swift
//! files). Most delegate to `pylib/` through the helper.

// Modules moved to `ks-core` are re-exported so `crate::<mod>::…` paths stay valid;
// not every re-export is used by every target.
#![allow(unused_imports)]

pub use ks_core::engines::config_text;
pub use ks_core::engines::list_filter;
pub use ks_core::engines::text_edit_keys;
