//! Adapters for trusted legacy libraries. Called only in the worker process.
#![cfg(windows)]

pub mod archive;
pub mod common;
pub mod content;
pub mod filesystem;
