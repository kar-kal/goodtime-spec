use super::*;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolHealth {
    pub active: usize,
    pub idle: usize,
    pub queued: usize,
    pub max: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunnerHealth {
    pub pool: PoolHealth,
    pub active_requests: usize,
    pub queued_requests: usize,
    pub control_required: bool,
    pub control_connected: bool,
    pub control_version: u64,
}

pub(crate) struct PoolState {
    pub(crate) idle: Vec<WorkerConnection>,
    pub(crate) active: usize,
    pub(crate) queued: usize,
    pub(crate) max: usize,
}

pub(crate) struct StateSignal {
    generation: Mutex<u64>,
    changed: Condvar,
}

impl StateSignal {
    pub(crate) fn new() -> Self {
        Self {
            generation: Mutex::new(0),
            changed: Condvar::new(),
        }
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
            .lock()
            .map(|generation| *generation)
            .unwrap_or(0)
    }

    pub(crate) fn notify(&self) {
        if let Ok(mut generation) = self.generation.lock() {
            *generation = generation.wrapping_add(1);
            self.changed.notify_all();
        }
    }

    pub(crate) fn wait_after(&self, generation: u64, timeout: Duration) -> bool {
        let Ok(mut current) = self.generation.lock() else {
            return false;
        };
        let deadline = Instant::now() + timeout;
        while *current == generation {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return false;
            }
            let Ok((next, wait)) = self.changed.wait_timeout(current, remaining) else {
                return false;
            };
            current = next;
            if wait.timed_out() && *current == generation {
                return false;
            }
        }
        true
    }
}

pub(crate) struct WorkerPool {
    pub(crate) state: Mutex<PoolState>,
    pub(crate) ready: Condvar,
    pub(crate) signal: Arc<StateSignal>,
}

impl WorkerPool {
    pub(crate) fn new(max: usize, signal: Arc<StateSignal>) -> Self {
        Self {
            state: Mutex::new(PoolState {
                idle: Vec::new(),
                active: 0,
                queued: 0,
                max: max.max(1),
            }),
            ready: Condvar::new(),
            signal,
        }
    }

    pub(crate) fn acquire<'a>(
        &'a self,
        command: &[String],
        max_response_bytes: usize,
        auth_token: Option<&str>,
    ) -> Result<WorkerLease<'a>, EvidenceError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| EvidenceError::Runner("worker pool is poisoned".into()))?;
        loop {
            if let Some(connection) = state.idle.pop() {
                state.active += 1;
                self.signal.notify();
                return Ok(WorkerLease {
                    pool: self,
                    connection: Some(connection),
                });
            }
            if state.active < state.max {
                state.active += 1;
                self.signal.notify();
                drop(state);
                return match WorkerConnection::spawn(command, max_response_bytes, auth_token) {
                    Ok(connection) => Ok(WorkerLease {
                        pool: self,
                        connection: Some(connection),
                    }),
                    Err(error) => {
                        if let Ok(mut state) = self.state.lock() {
                            state.active -= 1;
                        }
                        self.ready.notify_one();
                        self.signal.notify();
                        Err(error)
                    }
                };
            }
            state.queued += 1;
            self.signal.notify();
            state = self
                .ready
                .wait(state)
                .map_err(|_| EvidenceError::Runner("worker pool is poisoned".into()))?;
            state.queued = state.queued.saturating_sub(1);
            self.signal.notify();
        }
    }

    pub(crate) fn health(&self) -> PoolHealth {
        self.state
            .lock()
            .map(|state| PoolHealth {
                active: state.active,
                idle: state.idle.len(),
                queued: state.queued,
                max: state.max,
            })
            .unwrap_or(PoolHealth {
                active: 0,
                idle: 0,
                queued: 0,
                max: 0,
            })
    }

    pub(crate) fn release(&self, connection: Option<WorkerConnection>) {
        if let Ok(mut state) = self.state.lock() {
            state.active = state.active.saturating_sub(1);
            if let Some(connection) = connection {
                state.idle.push(connection);
            }
        }
        self.ready.notify_one();
        self.signal.notify();
    }
}

pub(crate) struct WorkerLease<'a> {
    pub(crate) pool: &'a WorkerPool,
    pub(crate) connection: Option<WorkerConnection>,
}

impl WorkerLease<'_> {
    pub(crate) fn connection(&mut self) -> &mut WorkerConnection {
        self.connection
            .as_mut()
            .expect("worker lease has a connection")
    }

    pub(crate) fn discard(&mut self) {
        self.connection = None;
    }
}

impl Drop for WorkerLease<'_> {
    fn drop(&mut self) {
        self.pool.release(self.connection.take());
    }
}

pub(crate) struct ActiveRequest {
    pub(crate) child: Arc<Mutex<Option<Child>>>,
    pub(crate) action: String,
    pub(crate) run_id: Option<String>,
    pub(crate) node: Option<String>,
}

pub(crate) struct RequestRegistration<'a> {
    pub(crate) runner: &'a RemoteTestRunner,
    pub(crate) id: u64,
}

impl Drop for RequestRegistration<'_> {
    fn drop(&mut self) {
        let mut changed = false;
        if let Ok(mut queued) = self.runner.queued.lock() {
            changed |= queued.remove(&self.id);
        }
        if let Ok(mut cancelled) = self.runner.cancelled.lock() {
            changed |= cancelled.remove(&self.id);
        }
        if changed {
            self.runner.signal.notify();
        }
    }
}
