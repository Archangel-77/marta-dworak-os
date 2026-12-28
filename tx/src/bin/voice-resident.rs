//! Optional resident local voice service.
//! Keeps a configured engine adapter process warm and serves speak/transcribe
//! requests over a private Unix socket. The adapter speaks newline-delimited
//! JSON on stdin/stdout: {"op":"speak","text":...} / {"op":"transcribe","path":...}
//! -> {"ok":true,"result":"..."} (or {"ok":false,"error":"..."}).

use serde_json::{json, Value};
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct Backend {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Backend {
    fn spawn(cmd: &str) -> Result<Self, String> {
        let mut child = Command::new("/bin/sh")
            .arg("-c")
            .arg(cmd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("cannot start backend: {e}"))?;
        let stdin = child.stdin.take().ok_or("backend stdin unavailable")?;
        let stdout = BufReader::new(child.stdout.take().ok_or("backend stdout unavailable")?);
        Ok(Self {
            child,
            stdin,
            stdout,
        })
    }

    fn request(&mut self, req: &Value) -> Value {
        let mut line = match serde_json::to_string(req) {
            Ok(l) => l,
            Err(e) => return json!({"ok": false, "error": format!("encode: {e}")}),
        };
        line.push('\n');
        if let Err(e) = self
            .stdin
            .write_all(line.as_bytes())
            .and_then(|_| self.stdin.flush())
        {
            return json!({"ok": false, "error": format!("backend write: {e}")});
        }
        let mut resp = String::new();
        match self.stdout.read_line(&mut resp) {
            Ok(0) => json!({"ok": false, "error": "backend closed stdout"}),
            Ok(_) => serde_json::from_str(resp.trim()).unwrap_or_else(
                |e| json!({"ok": false, "error": format!("bad backend response: {e}")}),
            ),
            Err(e) => json!({"ok": false, "error": format!("backend read: {e}")}),
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn uid() -> String {
    Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "user".into())
}

fn socket_path() -> PathBuf {
    if let Ok(p) = env::var("MARTA_VOICE_SOCKET") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    if let Ok(d) = env::var("XDG_RUNTIME_DIR") {
        if !d.trim().is_empty() {
            return PathBuf::from(d).join("marta-voice.sock");
        }
    }
    PathBuf::from(format!("/tmp/marta-voice-{}.sock", uid()))
}

fn handle_client(mut stream: UnixStream, backend: &Arc<Mutex<Option<Backend>>>, cmd: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(300)));
    let reader_stream = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    let mut reader = BufReader::new(reader_stream);
    let mut line = String::new();
    let resp = match reader.read_line(&mut line) {
        Ok(0) | Err(_) => return,
        Ok(_) => match serde_json::from_str::<Value>(line.trim()) {
            Ok(mut req) => {
                let op = req
                    .get("op")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                req["op"] = Value::String(op.clone());
                let mut guard = match backend.lock() {
                    Ok(g) => g,
                    Err(_) => {
                        let _ =
                            stream.write_all(br#"{"ok":false,"error":"backend lock poisoned"}"#);
                        return;
                    }
                };
                if guard.is_none() {
                    match Backend::spawn(cmd) {
                        Ok(b) => *guard = Some(b),
                        Err(e) => {
                            let out = json!({"ok": false, "error": e});
                            let _ = writeln!(stream, "{}", out);
                            return;
                        }
                    }
                }
                match guard.as_mut() {
                    Some(b) => b.request(&req),
                    None => json!({"ok": false, "error": "backend unavailable"}),
                }
            }
            Err(e) => json!({"ok": false, "error": format!("bad request: {e}")}),
        },
    };
    let mut data = serde_json::to_string(&resp).unwrap_or_else(|_| "{}".into());
    data.push('\n');
    let _ = stream.write_all(data.as_bytes());
    let _ = stream.flush();
}

fn serve() -> Result<(), String> {
    let cmd = env::var("MARTA_VOICE_RESIDENT_CMD").unwrap_or_default();
    if cmd.trim().is_empty() {
        return Err("MARTA_VOICE_RESIDENT_CMD is not configured (see docs/voice.md)".into());
    }
    let sock = socket_path();
    if let Some(parent) = sock.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("socket dir: {e}"))?;
    }
    let _ = fs::remove_file(&sock);
    let listener =
        UnixListener::bind(&sock).map_err(|e| format!("bind {}: {e}", sock.display()))?;
    let _ = fs::set_permissions(&sock, fs::Permissions::from_mode(0o600));
    eprintln!("marta-voice-resident: listening on {}", sock.display());
    let backend: Arc<Mutex<Option<Backend>>> = Arc::new(Mutex::new(None));
    // Spawn eagerly so the engine/model is warm before the first request.
    match Backend::spawn(&cmd) {
        Ok(b) => *backend.lock().unwrap() = Some(b),
        Err(e) => eprintln!("marta-voice-resident: warning: {e}"),
    }
    for stream in listener.incoming() {
        match stream {
            Ok(s) => {
                let b = Arc::clone(&backend);
                let c = cmd.clone();
                std::thread::spawn(move || handle_client(s, &b, &c));
            }
            Err(e) => eprintln!("marta-voice-resident: accept: {e}"),
        }
    }
    Ok(())
}

fn client(args: &[String]) -> i32 {
    let op = args.first().map(|s| s.as_str()).unwrap_or("");
    let mut req = json!({"op": op});
    match op {
        "speak" | "say" => {
            req["text"] = Value::String(args[1..].join(" "));
        }
        "transcribe" => {
            let path = match args.get(1) {
                Some(p) => p,
                None => {
                    eprintln!("usage: marta-voice-resident client transcribe <wav>");
                    return 2;
                }
            };
            req["path"] = Value::String(path.clone());
        }
        "ping" => {}
        _ => {
            eprintln!("usage: marta-voice-resident client speak <text> | transcribe <wav> | ping");
            return 2;
        }
    }
    let sock = socket_path();
    let mut stream = match UnixStream::connect(&sock) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "marta-voice-resident: cannot connect {}: {e}",
                sock.display()
            );
            return 1;
        }
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(300)));
    let mut line = serde_json::to_string(&req).unwrap_or_else(|_| "{}".into());
    line.push('\n');
    if let Err(e) = stream.write_all(line.as_bytes()) {
        eprintln!("marta-voice-resident: write: {e}");
        return 1;
    }
    let mut reader = BufReader::new(stream);
    let mut resp = String::new();
    if reader.read_line(&mut resp).is_err() || resp.trim().is_empty() {
        eprintln!("marta-voice-resident: no response from service");
        return 1;
    }
    let val: Value = match serde_json::from_str(resp.trim()) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("marta-voice-resident: bad response: {e}");
            return 1;
        }
    };
    if val.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        let msg = val
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("backend failed");
        eprintln!("marta-voice-resident: {msg}");
        return 1;
    }
    if op == "transcribe" || op == "ping" {
        if let Some(result) = val.get("result").and_then(|v| v.as_str()) {
            println!("{result}");
        }
    }
    0
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let code = match args.first().map(|s| s.as_str()) {
        Some("--serve") | Some("serve") => match serve() {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("marta-voice-resident: {e}");
                1
            }
        },
        Some("client") => client(&args[1..]),
        Some("--help") | Some("-h") | Some("help") | None => {
            println!("usage: marta-voice-resident --serve | client speak <text> | client transcribe <wav> | client ping");
            0
        }
        Some("--socket-path") => {
            println!("{}", socket_path().display());
            0
        }
        Some(other) => {
            eprintln!("marta-voice-resident: unknown command '{other}'");
            2
        }
    };
    std::process::exit(code);
}
