//! Runtime composition for the CLI, plugin host, and future platform services.

pub mod authority;
mod cli;
pub mod control_net;
pub mod journal;
pub mod remote_artifacts;
pub mod remote_store;
pub mod sdk;
pub mod worker;
pub use cli::run;

use gts_broker::Broker;
use gts_host_protocol::{MAX_FRAME_BYTES, Request, decode_frame, encode_response};
use std::io::{BufRead, Write};
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
    #[error("plugin-host I/O: {0}")]
    Io(String),
    #[error("plugin-host protocol: {0}")]
    Protocol(String),
    #[error("plugin-host frame too large")]
    FrameTooLarge,
    #[error("plugin-host request: {0}")]
    Request(String),
    #[error("{0}")]
    App(#[from] gts_kernel::AppError),
}

impl RuntimeError {
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Io(_) => 3,
            Self::Protocol(_) | Self::FrameTooLarge | Self::Request(_) | Self::App(_) => 1,
        }
    }
}

pub struct Runtime {
    app: gts_kernel::App,
}

impl Runtime {
    pub fn open(root: impl Into<PathBuf>) -> Result<Self, RuntimeError> {
        Ok(Self {
            app: gts_kernel::App::open_with_durable_grants(root)?,
        })
    }

    pub fn app(&self) -> &gts_kernel::App {
        &self.app
    }

    pub fn into_app(self) -> gts_kernel::App {
        self.app
    }

    pub fn serve_plugin_host(
        self,
        mut reader: impl BufRead,
        mut writer: impl Write,
    ) -> Result<(), RuntimeError> {
        let mut broker = Broker::new(self.app);
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            let read = read_bounded_line(&mut reader, &mut bytes)
                .map_err(|error| RuntimeError::Io(error.to_string()))?;
            if read == 0 {
                break;
            }
            if bytes.len() > MAX_FRAME_BYTES {
                return Err(RuntimeError::FrameTooLarge);
            }
            let value =
                decode_frame(&bytes).map_err(|error| RuntimeError::Protocol(error.to_string()))?;
            let request: Request = serde_json::from_value(value)
                .map_err(|error| RuntimeError::Request(error.to_string()))?;
            let response = broker.handle(request);
            let frame = encode_response(&response)
                .map_err(|error| RuntimeError::Protocol(error.to_string()))?;
            writer
                .write_all(&frame)
                .map_err(|error| RuntimeError::Io(error.to_string()))?;
            writer
                .flush()
                .map_err(|error| RuntimeError::Io(error.to_string()))?;
        }
        writer
            .flush()
            .map_err(|error| RuntimeError::Io(error.to_string()))?;
        Ok(())
    }
}

fn read_bounded_line(reader: &mut impl BufRead, bytes: &mut Vec<u8>) -> std::io::Result<usize> {
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(bytes.len());
        }
        if let Some(newline) = available.iter().position(|byte| *byte == b'\n') {
            bytes.extend_from_slice(&available[..=newline]);
            reader.consume(newline + 1);
            return Ok(bytes.len());
        }
        let consumed = available.len();
        bytes.extend_from_slice(available);
        reader.consume(consumed);
        if bytes.len() > MAX_FRAME_BYTES {
            return Ok(bytes.len());
        }
    }
}
