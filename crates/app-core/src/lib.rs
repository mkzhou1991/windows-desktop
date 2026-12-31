//! Pure Rust core for `windows-desktop`.
//!
//! This crate must stay free of UI and Win32 dependencies so that it can be
//! unit-tested and benchmarked independently.

pub mod config;
pub mod error;
pub mod hash;
pub mod service;
pub mod task;
pub mod throttle;
