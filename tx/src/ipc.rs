//! Local Unix-socket protocol between `marta` and `marta-daemon`.

use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Request {
    Utterance {
        utterance: String,
        #[serde(default)]
        person: Option<String>,
    },
    Cancel {
        #[serde(default)]
        person: Option<String>,
    },
    Ping,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Response {
    pub ok: bool,
    pub queued: bool,
    pub message: String,
}

pub fn socket_path(root: &Path) -> PathBuf {
    if let Ok(s) = std::env::var("MARTA_SOCKET") {
        if !s.trim().is_empty() {
            return PathBuf::from(s);
        }
    }
    if root == Path::new("/var/lib/marta") {
        PathBuf::from("/run/marta.sock")
    } else {
        root.join("marta.sock")
    }
}

pub fn send(root: &Path, req: &Request) -> Option<Response> {
    let mut stream = UnixStream::connect(socket_path(root)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(300)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut line = serde_json::to_string(req).ok()?;
    line.push('\n');
    stream.write_all(line.as_bytes()).ok()?;
    let mut reader = BufReader::new(stream);
    let mut resp = String::new();
    reader.read_line(&mut resp).ok()?;
    serde_json::from_str(resp.trim()).ok()
}

/// Connect-only liveness probe so `marta status` never waits for a model turn.
pub fn daemon_online(root: &Path) -> bool {
    UnixStream::connect(socket_path(root)).is_ok()
}
