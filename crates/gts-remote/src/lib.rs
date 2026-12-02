//! Optional remote authority, control-channel, and artifact adapters.
//!
//! The default `gts` binary depends on local runtime primitives only. These
//! adapters pull in PostgreSQL, TLS, and remote artifact backends.

pub mod control_net;
pub mod remote_artifacts;
pub mod remote_store;
