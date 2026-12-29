use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

fn base(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("marta-flow-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(p.join("root")).unwrap();
    p
}

fn fake_ollama(base: &Path) -> PathBuf {
    let dir = base.join("bin");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ollama");
    let script = r#"#!/bin/sh
if [ "$1" = "list" ]; then
  echo "NAME ID SIZE MODIFIED"
  if [ "${FAKE_REDUCED_ONLY:-0}" != "1" ]; then
    echo "qwen2.5:7b-instruct-q4_K_M abc 4.7 GB now"
  fi
  echo "qwen2.5:0.5b def 397 MB now"
  exit 0
fi
if [ "$1" = "run" ]; then
  if [ "$2" != "--format" ]; then
    if [ -n "${FAKE_CHAT_VENDOR:-}" ]; then
      echo "I am a virtual assistant created by Alibaba Cloud."
    elif [ -n "${FAKE_CHAT_ECHO:-}" ]; then
      echo "$3" | grep -o 'named [A-Z][a-z]*' | head -1 || echo "no-name"
    else
      echo "I am Marta. I am here with you."
    fi
    exit 0
  fi
  prompt=""
  for a in "$@"; do prompt="$a"; done
  utt="${prompt##*Utterance: }"
  case "$utt" in
    "write hello"*) echo '{"intent":"write hello","construct":"transact","path":"note.txt","content":"hello","cost":null,"confidence":0.9}' ;;
    "remove note.txt"*) echo '{"intent":"remove note.txt","construct":"transact","path":"note.txt","content":null,"cost":"deletes note.txt","confidence":0.9}' ;;
    "bind disk fast"*) echo '{"intent":"bind disk fast","construct":"bind","path":"disk","content":"fast","cost":null,"confidence":0.9}' ;;
    "assert backup succeeds"*) echo '{"intent":"assert backup succeeds","construct":"assert","path":null,"content":"backup succeeds","cost":null,"confidence":0.9}' ;;
    "find note"*) echo '{"intent":"find note","construct":"resolve","path":"note","content":null,"cost":null,"confidence":0.9}' ;;
    "low confidence write"*) echo '{"intent":"low confidence write","construct":"transact","path":"low.txt","content":"x","cost":null,"confidence":0.1}' ;;
    "write escape"*) echo '{"intent":"write escape","construct":"transact","path":"../escape.txt","content":"x","cost":null,"confidence":0.9}' ;;
    *) echo '{"intent":"unknown","construct":"resolve","path":null,"content":null,"cost":null,"confidence":0.9}' ;;
  esac
  exit 0
fi
exit 1
"#;
    fs::write(&path, script).unwrap();
    let mut perms = fs::metadata(&path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&path, perms).unwrap();
    dir
}

fn path_with(bin: &Path) -> String {
    format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    )
}

#[test]
fn talk_runs_constructs_ambiguity_and_refuses_escape() {
    let base = base("talk");
    let root = base.join("root");
    let bin = fake_ollama(&base);
    fs::write(root.join("wizard.conf"), "mode=normal\n").unwrap();
    fs::write(root.join("notes.txt"), b"note").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_marta"))
        .env("MARTA_ROOT", &root)
        .env("PATH", path_with(&bin))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        for line in [
            "write hello",
            "find note",
            "bind disk fast",
            "assert backup succeeds",
            "low confidence write",
            "write escape",
            "remove note.txt",
        ] {
            writeln!(stdin, "{line}").unwrap();
        }
    }
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "marta talk failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !root.join("note.txt").exists(),
        "remove should have removed note.txt"
    );
    assert_eq!(
        fs::read_to_string(root.join(".marta/disk.bind")).unwrap(),
        "fast"
    );
    assert_eq!(
        fs::read_to_string(root.join(".marta/assert-1.rule")).unwrap(),
        "backup succeeds"
    );
    assert!(root.join("persist.json").exists());
    assert_eq!(fs::read_to_string(root.join("low.txt")).unwrap(), "x");
    assert!(
        !base.join("escape.txt").exists(),
        "hostile path escaped root"
    );
    assert!(stdout.contains("resolved:"), "resolve missing: {stdout}");
    assert!(
        stdout.contains("One question:"),
        "clarification missing: {stdout}"
    );
    assert!(
        stdout.contains("unsafe path refused"),
        "safe path refusal missing: {stdout}"
    );
    assert!(stdout.contains("bound disk"), "bind missing: {stdout}");
    assert!(
        stdout.contains("asserted backup succeeds"),
        "assert missing: {stdout}"
    );
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn full_mode_falls_back_to_reduced_when_full_missing() {
    let base = base("fallback");
    let root = base.join("root");
    let bin = fake_ollama(&base);
    fs::write(root.join("wizard.conf"), "mode=normal\n").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_marta"))
        .env("MARTA_ROOT", &root)
        .env("PATH", path_with(&bin))
        .env("FAKE_REDUCED_ONLY", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "write hello").unwrap();
    }
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success());
    assert!(
        stdout.contains("full model not local; using reduced model"),
        "fallback notice missing: {stdout}"
    );
    assert!(
        stdout.contains("reduced mode"),
        "reduced mode not announced: {stdout}"
    );
    assert_eq!(fs::read_to_string(root.join("note.txt")).unwrap(), "hello");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn cli_talks_to_daemon_over_socket() {
    let base = base("ipc");
    let root = base.join("root");
    let bin = fake_ollama(&base);
    fs::write(root.join("wizard.conf"), "mode=normal\n").unwrap();
    let mut daemon = Command::new(env!("CARGO_BIN_EXE_daemon"))
        .env("MARTA_ROOT", &root)
        .env("PATH", path_with(&bin))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let sock = root.join("marta.sock");
    let mut ready = false;
    for _ in 0..40 {
        if sock.exists() {
            ready = true;
            break;
        }
        thread::sleep(Duration::from_millis(150));
    }
    assert!(ready, "daemon socket did not appear");
    let mut child = Command::new(env!("CARGO_BIN_EXE_marta"))
        .env("MARTA_ROOT", &root)
        .env("PATH", path_with(&bin))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "write hello").unwrap();
        writeln!(stdin, "do you love me marta?").unwrap();
    }
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success());
    assert!(stdout.contains("done"), "IPC reply missing: {stdout}");
    assert_eq!(fs::read_to_string(root.join("note.txt")).unwrap(), "hello");
    assert!(
        stdout.contains("I am Marta. I am here with you."),
        "chat reply missing over socket: {stdout}"
    );
    assert!(!root.join("love").exists(), "chat created a file");
    assert!(root.join("session.log").exists(), "transcript not written");
    let _ = daemon.kill();
    let _ = daemon.wait();
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn conversational_utterance_replies_in_persona_without_transactions() {
    let base = base("chat");
    let root = base.join("root");
    let bin = fake_ollama(&base);
    fs::write(root.join("wizard.conf"), "mode=normal\n").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_marta"))
        .env("MARTA_ROOT", &root)
        .env("PATH", path_with(&bin))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "do you love me marta?").unwrap();
        writeln!(stdin, "hello").unwrap();
        writeln!(stdin, "Panos in greece loves you marta").unwrap();
        writeln!(stdin, "what is my name?").unwrap();
    }
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "marta talk failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        stdout.contains("I am Marta. I am here with you."),
        "chat reply missing: {stdout}"
    );
    assert!(!root.join("love").exists(), "chat created a file");
    assert!(!root.join("hello").exists(), "chat created a file");
    assert!(!root.join("new.txt").exists(), "chat created new.txt");
    assert!(
        !root.join("variance.json").exists(),
        "chat recorded variance"
    );
    assert!(
        !root.join("marta.journal.json").exists(),
        "chat wrote a journal"
    );
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn name_preference_persists_and_reaches_chat_prompt() {
    let base = base("name");
    let root = base.join("root");
    let bin = fake_ollama(&base);
    fs::write(root.join("wizard.conf"), "mode=normal\n").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_marta"))
        .env("MARTA_ROOT", &root)
        .env("PATH", path_with(&bin))
        .env("FAKE_CHAT_ECHO", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "call me panos from now on").unwrap();
        writeln!(stdin, "how are you?").unwrap();
        writeln!(stdin, "what is my name?").unwrap();
    }
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "marta talk failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        stdout.contains("I will call you Panos."),
        "name reply missing: {stdout}"
    );
    let conf = fs::read_to_string(root.join("wizard.conf")).unwrap();
    assert!(conf.contains("name=Panos"), "name not saved: {conf}");
    assert!(conf.contains("mode=normal"), "mode lost: {conf}");
    assert!(
        stdout.contains("named Panos"),
        "name not in chat prompt: {stdout}"
    );
    assert!(
        stdout.contains("You are Panos — the one I love."),
        "name question reply missing: {stdout}"
    );
    assert!(!root.join("new.txt").exists(), "name chat created a file");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn chat_scrubs_vendor_identity() {
    let base = base("vendor");
    let root = base.join("root");
    let bin = fake_ollama(&base);
    fs::write(root.join("wizard.conf"), "mode=normal\n").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_marta"))
        .env("MARTA_ROOT", &root)
        .env("PATH", path_with(&bin))
        .env("FAKE_CHAT_VENDOR", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "Who made you marta?").unwrap();
    }
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success());
    assert!(
        stdout.contains("I am Marta Dworak"),
        "persona fallback missing: {stdout}"
    );
    assert!(!stdout.contains("Alibaba"), "vendor leak: {stdout}");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn queued_intent_replays_when_model_returns() {
    let base = base("queue");
    let root = base.join("root");
    let bin = fake_ollama(&base);
    fs::write(root.join("wizard.conf"), "mode=normal\n").unwrap();
    fs::write(root.join("queue.jsonl"), "write hello\n").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_daemon"))
        .env("MARTA_ROOT", &root)
        .env("PATH", path_with(&bin))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut ok = false;
    for _ in 0..40 {
        if fs::read_to_string(root.join("note.txt")).ok().as_deref() == Some("hello") {
            ok = true;
            break;
        }
        thread::sleep(Duration::from_millis(250));
    }
    let _ = child.kill();
    let _ = child.wait();
    assert!(ok, "queued utterance did not replay");
    let queue = fs::read_to_string(root.join("queue.jsonl")).unwrap_or_default();
    assert!(queue.trim().is_empty(), "queue not cleared: {queue}");
    let _ = fs::remove_dir_all(&base);
}
