//! Remote test-runner protocol and pooled persistent workers.

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use gts_evidence::{CommandOutput, EvidenceError};
use gts_identity::{
    IdentityError, WorkerGrant, WorkerReceipt, public_key_pem, verify_worker_grant,
    verify_worker_receipt, verifying_key_from_pem,
};
use gts_kernel::TestRunner;
use gts_model::{ObservationData, RunGraph};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

mod codec;
mod connection;
mod pool;
mod protocol;
mod runner;

pub(crate) use codec::verify_worker_response;
pub use codec::{hex_decode, hex_encode};
pub(crate) use connection::{WorkerConnection, terminate_worker};
pub(crate) use pool::{ActiveRequest, RequestRegistration, StateSignal, WorkerPool};
pub use pool::{PoolHealth, RunnerHealth};
pub(crate) use protocol::WorkspaceMode;
pub use protocol::*;
pub use runner::RemoteTestRunner;

pub const WORKER_PROTOCOL: &str = "goodtime-spec.worker/v1";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(600);
const DEFAULT_POOL_SIZE: usize = 4;
const DEFAULT_MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
