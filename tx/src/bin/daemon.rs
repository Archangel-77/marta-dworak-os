//! marta-daemon - the persistent control plane and local IPC server.
//!
//! Boots without the model and stays supervised (I2). Utterances arrive on a
//! Unix socket (or queue.jsonl when the model is away) and replay in order
//! when it returns. All changes go through the transaction layer (I1/I3).

use marta_dworak_tx::actions::{self, Action};
use marta_dworak_tx::gate::Gate;
use marta_dworak_tx::ipc::{socket_path, Request, Response};
use marta_dworak_tx::journal::{self, PersonJournals};
use marta_dworak_tx::mode::Mode;
use marta_dworak_tx::persist::Persist;
use marta_dworak_tx::resolver::{
    asks_for_name, effective_mode, find_match, is_conversational, parse_preferred_name,
};
use marta_dworak_tx::variance::VarianceLog;
use marta_dworak_tx::{Outcome, TxLayer};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn capture(program: &str, args: &[&str]) -> (bool, String) {
    match Command::new(program).args(args).output() {
        Ok(out) => {
            let mut text = String::from_utf8_lossy(&out.stdout).trim_end().to_string();
            let err = String::from_utf8_lossy(&out.stderr).trim_end().to_string();
            if !err.is_empty() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&err);
            }
            (out.status.success(), text)
        }
        Err(e) => (false, format!("{program}: {e}")),
    }
}

fn launch_as_marta(bin: &str, args: &[&str]) -> Result<(), String> {
    let uid = Command::new("id")
        .args(["-u", "marta"])
        .output()
        .map_err(|e| format!("cannot determine marta uid: {e}"))?;
    if !uid.status.success() {
        return Err("user marta does not exist".into());
    }
    let uid = String::from_utf8_lossy(&uid.stdout).trim().to_string();
    let runtime = format!("/run/user/{uid}");
    let mut cmd = Command::new("runuser");
    cmd.args([
        "-u",
        "marta",
        "--",
        "env",
        &format!("XDG_RUNTIME_DIR={runtime}"),
        "WAYLAND_DISPLAY=wayland-0",
        &format!("DBUS_SESSION_BUS_ADDRESS=unix:path={runtime}/bus"),
        "QT_QPA_PLATFORM=wayland",
        "GDK_BACKEND=wayland",
        "HOME=/home/marta",
        "USER=marta",
        "LOGNAME=marta",
        bin,
    ]);
    cmd.args(args);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("could not launch {bin}: {e}"))
}

fn log_action(root: &Path, person: &str, action: &Action, outcome: &str) {
    let path = root.join("actions.log");
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&path)
    {
        let one_line = outcome.replace('\n', " | ");
        let _ = writeln!(
            f,
            "{secs} person={person} action={action:?} outcome={one_line}"
        );
    }
}

fn execute_action(root: &Path, person: &str, action: &Action) -> String {
    let outcome = match action {
        Action::FirewallStatus => {
            let (_, state) = capture("systemctl", &["is-active", "nftables.service"]);
            let (_, rules) = capture("nft", &["list", "ruleset"]);
            format!("firewall: {}\n{}", state.trim(), rules.trim())
        }
        Action::NetworkStatus => {
            let (_, state) = capture("nmcli", &["-t", "-f", "STATE", "general"]);
            let (_, devices) = capture(
                "nmcli",
                &[
                    "-t",
                    "-f",
                    "DEVICE,TYPE,STATE,CONNECTION",
                    "device",
                    "status",
                ],
            );
            format!("network: {}\n{}", state.trim(), devices.trim())
        }
        Action::BackupStatus => capture("/usr/local/bin/marta-backup", &["status"]).1,
        Action::BackupRun => {
            let (ok, out) = capture("/usr/local/bin/marta-backup", &["run"]);
            if ok {
                format!("backup: {out}")
            } else {
                format!("I refused: backup failed: {out}")
            }
        }
        Action::HealthStatus => capture("/usr/local/bin/marta-doctor", &[]).1,
        Action::OpenApp(bin) => match launch_as_marta(bin, &[]) {
            Ok(()) => format!("opened {bin}"),
            Err(e) => format!("I refused: {e}"),
        },
        Action::PlayUrl(url) => match launch_as_marta("/usr/bin/haruna", &[url.as_str()]) {
            Ok(()) => format!("playing {url}"),
            Err(e) => format!("I refused: {e}"),
        },
    };
    log_action(root, person, action, &outcome);
    outcome
}

struct Control {
    root: PathBuf,
    person: String,
    txl: TxLayer,
    gate: Arc<Gate>,
    persist: Persist,
    variance: VarianceLog,
}

impl Control {
    fn ensure_person(&mut self, person: &str) {
        let p = journal::sanitize_person(person);
        if p == self.person {
            return;
        }
        self.person = p.clone();
        let jp = PersonJournals::new(&self.root).path_for(&p);
        self.txl = TxLayer::new(&self.root, &jp).load();
        self.persist = Persist::load_for(&self.root, &p);
    }

    fn queue_path(&self) -> PathBuf {
        journal::queue_path(&self.root, &self.person)
    }

    fn journal_context(&self) -> String {
        let entries = self.txl.list();
        let start = entries.len().saturating_sub(20);
        entries[start..]
            .iter()
            .map(|e| {
                format!(
                    "#{} {:?}: {} ({})",
                    e.seq, e.outcome, e.intent, e.provenance
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn queue_utterance(&self, utterance: &str) {
        let qp = self.queue_path();
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(qp) {
            let _ = writeln!(f, "{}", utterance.trim());
        }
    }

    fn cancel_queue(&self) -> usize {
        let qp = self.queue_path();
        let n = fs::read_to_string(&qp)
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .count();
        let _ = fs::write(&qp, "");
        n
    }

    /// Process one utterance. Returns (model_was_available, message).
    fn process_msg(&mut self, utterance: &str) -> (bool, String) {
        let mut out = String::new();
        macro_rules! say {
            ($($arg:tt)*) => {{
                out.push_str(&format!($($arg)*));
                out.push('\n');
            }};
        }
        let gate = Arc::clone(&self.gate);
        let _guard = gate.enter();
        if let Some(action) = actions::parse(utterance) {
            let msg = execute_action(&self.root, &self.person, &action);
            return (true, msg);
        }
        let (mode, resolver) = effective_mode(&self.root);
        if !resolver.model_available() {
            return (false, out);
        }
        let context = self.journal_context();
        if let Some(name) = parse_preferred_name(utterance) {
            match PersonJournals::set_person_name(&self.root, &name) {
                Ok(()) => {
                    self.ensure_person(&name);
                    say!("I will call you {name}.");
                }
                Err(e) => say!("I could not save that name: {e}"),
            }
            return (true, out);
        }
        if asks_for_name(utterance) {
            let reply = match PersonJournals::configured_name(&self.root) {
                Some(name) => format!("You are {name} — the one I love."),
                None => "You have not told me your name yet. Say: call me <name>.".into(),
            };
            say!("{reply}");
            return (true, out);
        }
        if is_conversational(utterance) {
            let user_name = PersonJournals::configured_name(&self.root);
            let reply = resolver
                .chat(utterance, &context, user_name.as_deref())
                .unwrap_or_else(|| "I could not answer that right now.".into());
            say!("{reply}");
            return (true, out);
        }
        let p = match resolver.resolve_with_context(utterance, &context) {
            Some(p) => p,
            None => {
                say!("I could not read that - no transaction");
                return (true, out);
            }
        };
        if !mode.vocabulary().contains(&p.construct.as_str()) {
            say!("I refused: '{}' is not legal in this mode", p.construct);
            return (true, out);
        }
        if let Some(c) = p.confidence {
            if c < 0.5 {
                say!(
                    "One question: did you mean to {}? Taking the most probable reading.",
                    p.construct
                );
            }
        }
        let varied = self.variance.record(utterance, &p.construct);
        self.variance.save(self.root.join("variance.json"));
        if varied {
            say!("I resolved that differently this time");
        }
        match p.construct.as_str() {
            "resolve" => {
                let query = p.path.clone().unwrap_or_else(|| utterance.to_string());
                match find_match(&self.root, &query) {
                    Some(path) => say!(
                        "resolved: {}",
                        path.strip_prefix(&self.root).unwrap_or(&path).display()
                    ),
                    None => say!("I found no match for that description"),
                }
                return (true, out);
            }
            "bind" => {
                let name = match p.path.clone() {
                    Some(n) if !n.trim().is_empty() => n,
                    _ => {
                        say!("I refused: bind needs a name");
                        return (true, out);
                    }
                };
                let value = p.content.clone().unwrap_or_default();
                let tx = self.persist.bind(name.clone(), value);
                match self.txl.apply(&tx) {
                    Outcome::Applied => {
                        self.persist.save_for(&self.root, &self.person);
                        say!("done - bound {name}");
                    }
                    other => say!("I refused: {other:?}"),
                }
                return (true, out);
            }
            "assert" => {
                let rule = p
                    .content
                    .clone()
                    .or_else(|| p.path.clone())
                    .unwrap_or_default();
                if rule.trim().is_empty() {
                    say!("I refused: assert needs a rule");
                    return (true, out);
                }
                let tx = self.persist.assert(rule.clone());
                match self.txl.apply(&tx) {
                    Outcome::Applied => {
                        self.persist.save_for(&self.root, &self.person);
                        say!("done - asserted {rule}");
                    }
                    other => say!("I refused: {other:?}"),
                }
                return (true, out);
            }
            _ => {}
        }
        let raw = resolver.to_transaction(&p);
        let tx = marta_dworak_tx::Transaction::new(
            raw.intent.clone(),
            raw.preconditions.clone(),
            raw.ops.clone(),
            raw.cost.clone(),
            format!("{} mode:{mode:?} varied:{varied}", raw.provenance),
        );
        if tx.ops.is_empty() {
            say!("I have no operation for that - no transaction");
            return (true, out);
        }
        if mode.confirm_irreversible() && tx.cost.is_some() {
            say!(
                "confirmation required in reduced mode: {}",
                tx.cost.clone().unwrap_or_default()
            );
            return (true, out);
        }
        match self.txl.apply(&tx) {
            Outcome::Applied => say!("done - the journal holds {} entries", self.txl.list().len()),
            Outcome::Refused { reason } => say!("I refused: {reason}"),
            Outcome::RolledBack { reason } => say!("I rolled it back: {reason}"),
        }
        (true, out)
    }

    fn replay_queues(&mut self) {
        let mut persons = vec![self.person.clone()];
        if let Ok(rd) = fs::read_dir(&self.root) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name == "queue.jsonl" {
                    persons.push("marta".into());
                } else if let Some(p) = name
                    .strip_prefix("queue-")
                    .and_then(|n| n.strip_suffix(".jsonl"))
                {
                    persons.push(p.to_string());
                }
            }
        }
        persons.sort();
        persons.dedup();
        for p in persons {
            self.ensure_person(&p);
            self.replay_queue();
        }
    }

    fn replay_queue(&mut self) {
        let queue_path = self.queue_path();
        let queued: Vec<String> = fs::read_to_string(&queue_path)
            .unwrap_or_default()
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        if queued.is_empty() {
            return;
        }
        let (_, resolver) = effective_mode(&self.root);
        if !resolver.model_available() {
            return;
        }
        let mut remaining = Vec::new();
        for u in queued {
            let (ok, msg) = self.process_msg(&u);
            if !ok {
                remaining.push(u);
            } else if !msg.is_empty() {
                print!("{msg}");
            }
        }
        let tmp = queue_path.with_extension("tmp");
        let data = if remaining.is_empty() {
            String::new()
        } else {
            remaining.join("\n") + "\n"
        };
        if fs::write(&tmp, data).is_ok() {
            let _ = fs::rename(&tmp, &queue_path);
        }
    }
}

fn handle_connection(mut stream: UnixStream, ctx: &mut Control) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let reader_stream = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    let mut reader = BufReader::new(reader_stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let resp = match serde_json::from_str::<Request>(line.trim()) {
        Ok(Request::Utterance { utterance, person }) => {
            if let Some(p) = person {
                ctx.ensure_person(&p);
            }
            let trimmed = utterance.trim();
            if trimmed.is_empty() {
                Response {
                    ok: false,
                    queued: false,
                    message: "empty utterance".into(),
                }
            } else {
                let (ok, msg) = ctx.process_msg(trimmed);
                if !ok {
                    ctx.queue_utterance(trimmed);
                    Response {
                        ok: true,
                        queued: true,
                        message: "The model is away - I queued that for when it returns.".into(),
                    }
                } else {
                    Response {
                        ok: true,
                        queued: false,
                        message: msg.trim_end().to_string(),
                    }
                }
            }
        }
        Ok(Request::Cancel { person }) => {
            if let Some(p) = person {
                ctx.ensure_person(&p);
            }
            let n = ctx.cancel_queue();
            Response {
                ok: true,
                queued: false,
                message: format!("cancelled {n} queued utterance(s)"),
            }
        }
        Ok(Request::Ping) => Response {
            ok: true,
            queued: false,
            message: "marta-daemon online".into(),
        },
        Err(e) => Response {
            ok: false,
            queued: false,
            message: format!("bad request: {e}"),
        },
    };
    let mut data = serde_json::to_string(&resp).unwrap_or_else(|_| "{}".into());
    data.push('\n');
    let _ = stream.write_all(data.as_bytes());
    let _ = stream.flush();
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let once = args.get(1).cloned();
    let root = PathBuf::from(
        args.get(2)
            .cloned()
            .or_else(|| env::var("MARTA_ROOT").ok())
            .unwrap_or_else(|| "/var/lib/marta".into()),
    );
    let _ = fs::create_dir_all(&root);

    let requested = Mode::boot_mode(&root);
    let (mode, _) = effective_mode(&root);
    println!("{}", mode.announce());
    if requested == Mode::Full && mode == Mode::Reduced {
        println!("marta: full model not local; using reduced model (run: marta model full)");
    }

    let person = PersonJournals::default_person(&root);
    let jp = PersonJournals::new(&root).path_for(&person);
    let mut txl = TxLayer::new(&root, &jp).load();
    if let Some(w) = txl.journal_warning() {
        eprintln!("journal: {w}");
    }
    let persist = Persist::load_for(&root, &person);
    if once.is_none() {
        let _ = txl.reconcile();
        for tx in persist.replay() {
            let _ = txl.apply(&tx);
        }
    }

    let mut ctx = Control {
        root: root.clone(),
        person,
        txl,
        gate: Arc::new(Gate::new()),
        persist,
        variance: VarianceLog::load(root.join("variance.json")),
    };

    if let Some(u) = once {
        let (_, msg) = ctx.process_msg(&u);
        if msg.is_empty() {
            println!("I could not read that - no transaction");
        } else {
            print!("{msg}");
        }
        return;
    }

    let sock = socket_path(&root);
    if let Some(parent) = sock.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::remove_file(&sock);
    let listener = match UnixListener::bind(&sock) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("marta-daemon: cannot bind {}: {e}", sock.display());
            std::process::exit(1);
        }
    };
    let _ = fs::set_permissions(&sock, fs::Permissions::from_mode(0o660));
    let _ = listener.set_nonblocking(true);
    println!("marta-daemon listening on {}", sock.display());
    let mut last_replay = Instant::now() - Duration::from_secs(10);
    loop {
        loop {
            match listener.accept() {
                Ok((stream, _)) => handle_connection(stream, &mut ctx),
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }
        if last_replay.elapsed() >= Duration::from_secs(2) {
            ctx.replay_queues();
            last_replay = Instant::now();
        }
        thread::sleep(Duration::from_millis(200));
    }
}
