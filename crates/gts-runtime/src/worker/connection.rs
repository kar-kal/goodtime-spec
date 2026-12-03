use super::*;

pub(crate) struct WorkerConnection {
    pub(crate) child: Arc<Mutex<Option<Child>>>,
    pub(crate) stdin: ChildStdin,
    pub(crate) responses: Receiver<Result<WorkerResponse, String>>,
    pub(crate) reader: Option<JoinHandle<()>>,
}

impl WorkerConnection {
    pub(crate) fn spawn(
        command: &[String],
        max_response_bytes: usize,
        auth_token: Option<&str>,
    ) -> Result<Self, EvidenceError> {
        let Some(program) = command.first() else {
            return Err(EvidenceError::Runner("empty worker command".into()));
        };
        let mut process = Command::new(program);
        process
            .args(&command[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            process.process_group(0);
        }
        if let Some(token) = auth_token {
            process.env("GTS_WORKER_TOKEN", token);
        }
        let mut child = spawn_worker(&mut process)
            .map_err(|error| EvidenceError::Runner(format!("worker spawn: {error}")))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| EvidenceError::Runner("worker stdin unavailable".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| EvidenceError::Runner("worker stdout unavailable".into()))?;
        let child = Arc::new(Mutex::new(Some(child)));
        let (sender, responses) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                match read_bounded_line(&mut reader, max_response_bytes) {
                    Ok(None) => break,
                    Ok(Some(line)) => {
                        let parsed = serde_json::from_str(&line)
                            .map_err(|error| format!("worker response: {error}"));
                        if sender.send(parsed).is_err() {
                            break;
                        }
                    }
                    Err(error) => {
                        let _ = sender.send(Err(format!("worker read: {error}")));
                        break;
                    }
                }
            }
        });
        Ok(Self {
            child,
            stdin,
            responses,
            reader: Some(reader),
        })
    }

    pub(crate) fn child_handle(&self) -> Arc<Mutex<Option<Child>>> {
        self.child.clone()
    }

    pub(crate) fn request(
        &mut self,
        request: &WorkerRequest,
        timeout: Duration,
    ) -> Result<WorkerResponse, EvidenceError> {
        let payload = serde_json::to_vec(request)
            .map_err(|error| EvidenceError::Runner(format!("worker request: {error}")))?;
        self.stdin
            .write_all(&payload)
            .and_then(|()| self.stdin.write_all(b"\n"))
            .and_then(|()| self.stdin.flush())
            .map_err(|error| EvidenceError::Runner(format!("worker request write: {error}")))?;
        match self.responses.recv_timeout(timeout) {
            Ok(Ok(response)) => Ok(response),
            Ok(Err(error)) => Err(EvidenceError::Runner(error)),
            Err(RecvTimeoutError::Timeout) => Err(EvidenceError::Runner(format!(
                "worker timed out after {timeout:?}"
            ))),
            Err(RecvTimeoutError::Disconnected) => {
                Err(EvidenceError::Runner("worker disconnected".into()))
            }
        }
    }
}

fn spawn_worker(process: &mut Command) -> io::Result<Child> {
    #[cfg(unix)]
    {
        let mut attempt = 0;
        loop {
            match process.spawn() {
                Ok(child) => return Ok(child),
                Err(error) if error.raw_os_error() == Some(libc::ETXTBSY) && attempt < 10 => {
                    attempt += 1;
                    std::thread::sleep(Duration::from_millis(20 * attempt));
                }
                Err(error) => return Err(error),
            }
        }
    }
    #[cfg(not(unix))]
    {
        process.spawn()
    }
}

pub(crate) fn terminate_worker(child: &mut Child) {
    #[cfg(unix)]
    {
        let pid = child.id() as i32;
        // The worker is its own process-group leader; take descendants with it.
        if unsafe { libc::kill(-pid, libc::SIGKILL) } != 0 {
            let _ = child.kill();
        }
    }
    #[cfg(not(unix))]
    {
        let _ = child.kill();
    }
    let _ = child.wait();
}

impl Drop for WorkerConnection {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                terminate_worker(&mut child);
            }
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

pub(crate) fn read_bounded_line(
    reader: &mut impl BufRead,
    max: usize,
) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if bytes.is_empty() {
                return Ok(None);
            }
            return String::from_utf8(bytes)
                .map(Some)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error));
        }
        if let Some(newline) = available.iter().position(|byte| *byte == b'\n') {
            bytes.extend_from_slice(&available[..=newline]);
            reader.consume(newline + 1);
            if bytes.len() > max {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("worker response exceeds {max} bytes"),
                ));
            }
            return String::from_utf8(bytes)
                .map(Some)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error));
        }
        let consumed = available.len();
        bytes.extend_from_slice(available);
        reader.consume(consumed);
        if bytes.len() > max {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("worker response exceeds {max} bytes"),
            ));
        }
    }
}
