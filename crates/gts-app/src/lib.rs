//! Runtime-facing application facade over the authority kernel.
//!
//! All workflow, evidence, delivery, and execution policy lives in `gts-kernel`.
//! This crate is the composition point used by the CLI, broker, and platform
//! adapters; it deliberately contains no policy of its own.

pub use gts_kernel::*;
