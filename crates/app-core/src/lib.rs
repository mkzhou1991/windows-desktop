//! Pure Rust core for `windows-desktop`.
//!
//! This crate stays free of UI and Win32 dependencies so that shell state,
//! configuration and launcher logic can be unit-tested independently.

pub mod catalog;
pub mod config;
pub mod error;
pub mod launchpad;
