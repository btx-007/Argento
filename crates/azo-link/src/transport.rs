//! Raw JSON-lines transport over a localhost TCP socket.
//!
//! One request = one JSON object on one line; one reply = one JSON object on one line.
//! PhotoCraft limits requests to 1 MiB and replies to 8 MiB, so pixels always travel as files.

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

/// Largest request line PhotoCraft accepts.
pub const MAX_REQUEST_BYTES: usize = 1 << 20;

pub struct Transport {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
    next_id: u64,
}

impl Transport {
    /// Connects to `127.0.0.1:port`. `read_timeout` bounds each wait for a reply line.
    pub fn connect(port: u16, read_timeout: Duration) -> Result<Self> {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
            .with_context(|| format!("cannot connect to PhotoCraft on 127.0.0.1:{port}"))?;
        stream.set_read_timeout(Some(read_timeout))?;
        stream.set_nodelay(true)?;
        let writer = stream.try_clone()?;
        Ok(Self {
            reader: BufReader::new(stream),
            writer,
            next_id: 1,
        })
    }

    /// Sends one already-built JSON value as a line and returns the next reply line parsed as JSON.
    pub fn send_raw(&mut self, request: &Value) -> Result<Value> {
        let mut line = serde_json::to_string(request)?;
        if line.len() >= MAX_REQUEST_BYTES {
            bail!("request too large for PhotoCraft ({} bytes)", line.len());
        }
        line.push('\n');
        self.writer.write_all(line.as_bytes())?;
        self.writer.flush()?;
        self.read_reply()
    }

    /// Reads one reply line.
    pub fn read_reply(&mut self) -> Result<Value> {
        let mut buf = String::new();
        let n = self
            .reader
            .read_line(&mut buf)
            .context("no reply from PhotoCraft")?;
        if n == 0 {
            bail!("PhotoCraft closed the connection");
        }
        serde_json::from_str(buf.trim()).with_context(|| format!("bad reply line: {buf}"))
    }

    /// Sends `{"id", "method", "params"}` with a fresh id and returns the full reply object.
    pub fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id;
        self.next_id += 1;
        self.send_raw(&json!({ "id": id, "method": method, "params": params }))
    }
}
