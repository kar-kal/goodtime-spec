//! Framed TCP control channel with HMAC authentication and grant versions.

use crate::worker::{ControlUpdate, RemoteTestRunner, hex_encode};
use gts_identity::WorkerGrant;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const PROTOCOL: &str = "goodtime-spec.control/v1";
const MAX_FRAME_BYTES: usize = 1024 * 1024;
const ACK_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Frame {
    Hello {
        protocol: String,
        runner_id: String,
        applied_version: u64,
        nonce: String,
    },
    Challenge {
        nonce: String,
    },
    Authenticate {
        mac: String,
    },
    Snapshot {
        version: u64,
        grants: Vec<WorkerGrant>,
    },
    Update {
        version: u64,
        grants: Vec<WorkerGrant>,
    },
    Ack {
        version: u64,
        ok: bool,
        error: Option<String>,
    },
    Error {
        message: String,
    },
}

#[derive(Debug)]
struct Ack {
    runner_id: String,
    version: u64,
    ok: bool,
}

struct SessionEntry {
    id: u64,
    tx: mpsc::Sender<Frame>,
}

struct ServerInner {
    version: u64,
    grants: Vec<WorkerGrant>,
    sessions: BTreeMap<String, SessionEntry>,
}

struct ServerState {
    secret: String,
    inner: Mutex<ServerInner>,
    ack_tx: mpsc::Sender<Ack>,
    ack_rx: Mutex<mpsc::Receiver<Ack>>,
    stop: AtomicBool,
}

pub struct ControlServer {
    addr: SocketAddr,
    state: Arc<ServerState>,
    handle: Option<JoinHandle<()>>,
}

impl ControlServer {
    pub fn bind(addr: impl ToSocketAddrs, secret: impl Into<String>) -> Result<Self, String> {
        let secret = secret.into();
        if secret.is_empty() {
            return Err("control secret must not be empty".into());
        }
        let listener = TcpListener::bind(addr).map_err(|error| format!("control bind: {error}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|error| format!("control nonblocking: {error}"))?;
        let addr = listener
            .local_addr()
            .map_err(|error| format!("control addr: {error}"))?;
        let (ack_tx, ack_rx) = mpsc::channel();
        let state = Arc::new(ServerState {
            secret,
            inner: Mutex::new(ServerInner {
                version: 0,
                grants: Vec::new(),
                sessions: BTreeMap::new(),
            }),
            ack_tx,
            ack_rx: Mutex::new(ack_rx),
            stop: AtomicBool::new(false),
        });
        let accept_state = state.clone();
        let handle = thread::spawn(move || {
            while !accept_state.stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let session_state = accept_state.clone();
                        thread::spawn(move || serve_session(stream, session_state));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(20));
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(Self {
            addr,
            state,
            handle: Some(handle),
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn version(&self) -> Result<u64, String> {
        self.state
            .inner
            .lock()
            .map(|inner| inner.version)
            .map_err(|_| "control state is poisoned".into())
    }

    pub fn push(&self, grants: Vec<WorkerGrant>) -> Result<u64, String> {
        let (version, sessions) = {
            let mut inner = self
                .state
                .inner
                .lock()
                .map_err(|_| "control state is poisoned".to_string())?;
            inner.version += 1;
            inner.grants = grants.clone();
            let sessions = inner
                .sessions
                .iter()
                .map(|(runner, entry)| (runner.clone(), entry.tx.clone()))
                .collect::<Vec<_>>();
            (inner.version, sessions)
        };
        if sessions.is_empty() {
            return Ok(version);
        }
        for (_, sender) in &sessions {
            sender
                .send(Frame::Update {
                    version,
                    grants: grants.clone(),
                })
                .map_err(|_| "control session disconnected".to_string())?;
        }
        let deadline = Instant::now() + ACK_TIMEOUT;
        let acks = self
            .state
            .ack_rx
            .lock()
            .map_err(|_| "control ack state is poisoned".to_string())?;
        let mut pending: std::collections::BTreeSet<String> =
            sessions.into_iter().map(|(runner, _)| runner).collect();
        while !pending.is_empty() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match acks.recv_timeout(remaining) {
                Ok(ack) if ack.version == version && ack.ok => {
                    pending.remove(&ack.runner_id);
                }
                Ok(ack) if ack.version == version => {
                    return Err(format!(
                        "control update {version} was rejected by {}",
                        ack.runner_id
                    ));
                }
                Ok(_) => {}
                Err(error) => return Err(format!("control update {version} ack: {error}")),
            }
        }
        Ok(version)
    }

    pub fn disconnect_sessions(&self) -> usize {
        self.state
            .inner
            .lock()
            .map(|mut inner| {
                let count = inner.sessions.len();
                inner.sessions.clear();
                count
            })
            .unwrap_or(0)
    }

    pub fn stop(&self) {
        self.state.stop.store(true, Ordering::Relaxed);
        self.disconnect_sessions();
    }
}

impl Drop for ControlServer {
    fn drop(&mut self) {
        self.stop();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

pub struct NetworkControlClient {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl NetworkControlClient {
    pub fn attach(
        runner: RemoteTestRunner,
        addr: SocketAddr,
        runner_id: impl Into<String>,
        secret: impl Into<String>,
    ) -> Result<(Arc<RemoteTestRunner>, Self), String> {
        let runner_id = runner_id.into();
        let secret = secret.into();
        if runner_id.is_empty() || secret.is_empty() {
            return Err("control runner id and secret must not be empty".into());
        }
        let (updates, receiver) = mpsc::channel();
        let runner = runner.with_control_channel(receiver);
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let handle = thread::spawn(move || {
            let mut applied = 0_u64;
            while !thread_stop.load(Ordering::Relaxed) {
                let result = client_session(
                    addr,
                    &runner_id,
                    &secret,
                    &updates,
                    &mut applied,
                    &thread_stop,
                );
                send_disconnect(&updates, applied);
                if result.is_ok() {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
        });
        Ok((
            runner,
            Self {
                stop,
                handle: Some(handle),
            },
        ))
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for NetworkControlClient {
    fn drop(&mut self) {
        self.stop();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn client_session(
    addr: SocketAddr,
    runner_id: &str,
    secret: &str,
    updates: &mpsc::Sender<ControlUpdate>,
    applied: &mut u64,
    stop: &AtomicBool,
) -> Result<(), String> {
    let mut stream =
        TcpStream::connect(addr).map_err(|error| format!("control connect: {error}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(1)))
        .map_err(|error| error.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|error| error.to_string())?;
    let hello_nonce = nonce();
    write_frame(
        &mut stream,
        &Frame::Hello {
            protocol: PROTOCOL.into(),
            runner_id: runner_id.into(),
            applied_version: *applied,
            nonce: hello_nonce.clone(),
        },
    )?;
    let mut reader = BufReader::new(stream.try_clone().map_err(|error| error.to_string())?);
    let challenge = read_frame(&mut reader)?;
    let Frame::Challenge {
        nonce: challenge_nonce,
    } = challenge
    else {
        return Err("control expected challenge".into());
    };
    let mac = hmac_sha256(
        secret,
        &format!("{runner_id}\n{hello_nonce}\n{challenge_nonce}\n{applied}"),
    );
    write_frame(&mut stream, &Frame::Authenticate { mac })?;
    let snapshot = read_frame(&mut reader)?;
    let (version, grants) = match snapshot {
        Frame::Snapshot { version, grants } => (version, grants),
        Frame::Error { message } => return Err(message),
        _ => return Err("control expected snapshot".into()),
    };
    if version < *applied {
        return Err("control server version regressed".into());
    }
    let reconnect = version == *applied;
    apply_update(updates, applied, version, grants, reconnect)?;
    write_frame(
        &mut stream,
        &Frame::Ack {
            version,
            ok: true,
            error: None,
        },
    )?;
    while !stop.load(Ordering::Relaxed) {
        let frame = match read_frame(&mut reader) {
            Ok(frame) => frame,
            Err(error)
                if error.contains("timed out")
                    || error.contains("temporarily unavailable")
                    || error.contains("Would block") =>
            {
                continue;
            }
            Err(error) => return Err(error),
        };
        match frame {
            Frame::Update { version, grants } => {
                if version <= *applied {
                    write_frame(
                        &mut stream,
                        &Frame::Ack {
                            version,
                            ok: true,
                            error: None,
                        },
                    )?;
                    continue;
                }
                match apply_update(updates, applied, version, grants, false) {
                    Ok(()) => write_frame(
                        &mut stream,
                        &Frame::Ack {
                            version,
                            ok: true,
                            error: None,
                        },
                    )?,
                    Err(error) => {
                        write_frame(
                            &mut stream,
                            &Frame::Ack {
                                version,
                                ok: false,
                                error: Some(error.clone()),
                            },
                        )?;
                        return Err(error);
                    }
                }
            }
            Frame::Error { message } => return Err(message),
            _ => return Err("control expected update".into()),
        }
    }
    Ok(())
}

fn apply_update(
    updates: &mpsc::Sender<ControlUpdate>,
    applied: &mut u64,
    version: u64,
    grants: Vec<WorkerGrant>,
    reconnect: bool,
) -> Result<(), String> {
    let (ack_tx, ack_rx) = mpsc::channel();
    updates
        .send(ControlUpdate {
            version,
            grants,
            ack: ack_tx,
            disconnect: false,
            reconnect,
        })
        .map_err(|_| "control runner is gone".to_string())?;
    let ack = ack_rx
        .recv_timeout(ACK_TIMEOUT)
        .map_err(|error| format!("control runner ack: {error}"))?;
    if !ack.ok {
        return Err(ack
            .error
            .unwrap_or_else(|| "control update rejected".into()));
    }
    *applied = version;
    Ok(())
}

fn send_disconnect(updates: &mpsc::Sender<ControlUpdate>, applied: u64) {
    let (ack_tx, ack_rx) = mpsc::channel();
    if updates
        .send(ControlUpdate {
            version: applied,
            grants: Vec::new(),
            ack: ack_tx,
            disconnect: true,
            reconnect: false,
        })
        .is_ok()
    {
        let _ = ack_rx.recv_timeout(Duration::from_secs(1));
    }
}

fn serve_session(stream: TcpStream, state: Arc<ServerState>) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut writer = match stream.try_clone() {
        Ok(writer) => writer,
        Err(_) => return,
    };
    let mut reader = BufReader::new(stream);
    let hello = match read_frame(&mut reader) {
        Ok(Frame::Hello {
            protocol,
            runner_id,
            applied_version,
            nonce,
        }) if protocol == PROTOCOL && !runner_id.is_empty() => (runner_id, applied_version, nonce),
        Ok(_) => return,
        Err(_) => return,
    };
    let (runner_id, _applied_version, hello_nonce) = hello;
    let challenge_nonce = nonce();
    if write_frame(
        &mut writer,
        &Frame::Challenge {
            nonce: challenge_nonce.clone(),
        },
    )
    .is_err()
    {
        return;
    }
    let mac = match read_frame(&mut reader) {
        Ok(Frame::Authenticate { mac }) => mac,
        _ => return,
    };
    let expected = hmac_sha256(
        &state.secret,
        &format!("{runner_id}\n{hello_nonce}\n{challenge_nonce}\n{_applied_version}"),
    );
    if !constant_time_eq(&mac, &expected) {
        let _ = write_frame(
            &mut writer,
            &Frame::Error {
                message: "control authentication failed".into(),
            },
        );
        return;
    }
    let session_id = next_session_id();
    let (tx, rx) = mpsc::channel();
    let (version, grants) = match state.inner.lock() {
        Ok(mut inner) => {
            inner
                .sessions
                .insert(runner_id.clone(), SessionEntry { id: session_id, tx });
            (inner.version, inner.grants.clone())
        }
        Err(_) => return,
    };
    if write_frame(&mut writer, &Frame::Snapshot { version, grants }).is_err() {
        remove_session(&state, &runner_id, session_id);
        return;
    }
    match read_frame(&mut reader) {
        Ok(Frame::Ack {
            version: ack_version,
            ok: true,
            ..
        }) if ack_version == version => {}
        _ => {
            remove_session(&state, &runner_id, session_id);
            return;
        }
    }
    while !state.stop.load(Ordering::Relaxed) {
        let frame = match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(frame) => frame,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let Frame::Update { version, .. } = &frame else {
            break;
        };
        if write_frame(&mut writer, &frame).is_err() {
            break;
        }
        let ack = match read_frame(&mut reader) {
            Ok(Frame::Ack {
                version: ack_version,
                ok,
                error,
            }) if ack_version == *version => (ok, error),
            _ => break,
        };
        let _ = state.ack_tx.send(Ack {
            runner_id: runner_id.clone(),
            version: *version,
            ok: ack.0,
        });
        if !ack.0 {
            break;
        }
    }
    remove_session(&state, &runner_id, session_id);
}

fn remove_session(state: &ServerState, runner_id: &str, session_id: u64) {
    if let Ok(mut inner) = state.inner.lock() {
        if inner.sessions.get(runner_id).map(|entry| entry.id) == Some(session_id) {
            inner.sessions.remove(runner_id);
        }
    }
}

fn next_session_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn nonce() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::getrandom(&mut bytes);
    hex_encode(&bytes)
}

fn hmac_sha256(secret: &str, message: &str) -> String {
    let mut key = [0u8; 64];
    if secret.len() > 64 {
        key[..32].copy_from_slice(&Sha256::digest(secret.as_bytes()));
    } else {
        key[..secret.len()].copy_from_slice(secret.as_bytes());
    }
    let mut inner = [0x36u8; 64];
    let mut outer = [0x5cu8; 64];
    for index in 0..64 {
        inner[index] ^= key[index];
        outer[index] ^= key[index];
    }
    let mut inner_hash = Sha256::new();
    inner_hash.update(inner);
    inner_hash.update(message.as_bytes());
    let inner_hash = inner_hash.finalize();
    let mut outer_hash = Sha256::new();
    outer_hash.update(outer);
    outer_hash.update(inner_hash);
    hex_encode(&outer_hash.finalize())
}

fn constant_time_eq(left: &str, right: &str) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.bytes().zip(right.bytes()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn write_frame(stream: &mut TcpStream, frame: &Frame) -> Result<(), String> {
    let mut bytes = serde_json::to_vec(frame).map_err(|error| error.to_string())?;
    bytes.push(b'\n');
    stream
        .write_all(&bytes)
        .map_err(|error| format!("control write: {error}"))
}

fn read_frame(reader: &mut BufReader<TcpStream>) -> Result<Frame, String> {
    let mut text = String::new();
    let read = reader
        .read_line(&mut text)
        .map_err(|error| format!("control read: {error}"))?;
    if read == 0 {
        return Err("control connection closed".into());
    }
    if text.len() > MAX_FRAME_BYTES {
        return Err("control frame too large".into());
    }
    serde_json::from_str(text.trim_end_matches('\n'))
        .map_err(|error| format!("control frame: {error}"))
}
