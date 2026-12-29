// marta — the one command surface of the OS.
// Subcommands: wizard, help, mode, revert, log, upgrade, uninstall, why.
use marta_dworak_tx::gate::Gate;
use marta_dworak_tx::ipc::{self, Request};
use marta_dworak_tx::journal::{self, PersonJournals};
use marta_dworak_tx::mode::Mode;
use marta_dworak_tx::persist::Persist;
use marta_dworak_tx::resolver::{
    asks_for_name, effective_mode, find_match, is_conversational, parse_preferred_name,
};
use marta_dworak_tx::variance::VarianceLog;
use marta_dworak_tx::{FileState, JournalEntry, Outcome, TxLayer};
use sha2::{Digest, Sha256};
use std::env;
use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const DEDICATION: &str =
    "Thank you for showing me how to walk again, on the path to the mountain...";

const PERSONA: &str = include_str!("../../../PERSONA.md");

const USAGE: &str = "\
marta — speak to the OS.

  marta            talk to the OS (default)
  marta wizard     first-run setup: name, model, mode
  marta help       this text
  marta persona    show the Marta Dworak persona and covenant
  marta firewall   show default-deny inbound firewall status
  marta update     package/security update status and floor upgrade guidance
  marta status     person, mode, model, daemon, queue, journal summary
  marta cancel     clear queued utterances in the daemon backlog
  marta transcript show | export <file> | clear local session transcript
  marta tpm        status | encrypt --recovery-key-file <file> | unlock
  marta sb         status | enroll-mok [der] | enroll-db [crt] | verify-keys
  marta mode       show or set the mode tier
  marta model      status/list | full | reduced | import <gguf> [name]
  marta bind       list | show <name> | set <name> <value> | unset <name>
  marta assert     list | add <rule> | remove <n> | test
  marta revert     undo the last transaction
  marta log        show the journal tail (alias: history)
  marta explain    explain the last transaction and its diff
  marta preview    resolve an utterance and show the planned ops (dry-run)
  marta verify     check journal integrity against disk
  marta export     write the journal to a JSON file
  marta import     validate and install a JSON journal file
  marta prune      keep only the newest <n> journal entries
  marta upgrade    apply a new floor image as a transaction
  marta uninstall  remove the OS data and floor images
  marta why        explain the last decision
  marta why-model  explain model selection and fallback
";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        None => {
            talk();
            ExitCode::SUCCESS
        }
        Some("wizard") => {
            wizard();
            ExitCode::SUCCESS
        }
        Some("help") | Some("--help") | Some("-h") => {
            println!("\"{DEDICATION}\"\n\n{USAGE}");
            ExitCode::SUCCESS
        }
        Some("persona") => {
            print!("{PERSONA}");
            if !PERSONA.ends_with('\n') {
                println!();
            }
            ExitCode::SUCCESS
        }
        Some("status") => {
            status();
            ExitCode::SUCCESS
        }
        Some("firewall") => {
            firewall_status();
            ExitCode::SUCCESS
        }
        Some("update") => {
            update_cmd(&args[1..]);
            ExitCode::SUCCESS
        }
        Some("cancel") => {
            cancel();
            ExitCode::SUCCESS
        }
        Some("transcript") => {
            transcript_cmd(&args[1..]);
            ExitCode::SUCCESS
        }
        Some("tpm") => {
            tpm_cmd(&args[1..]);
            ExitCode::SUCCESS
        }
        Some("sb") => sb_cmd(&args[1..]),
        Some("mode") => {
            mode(&args[1..]);
            ExitCode::SUCCESS
        }
        Some("model") => {
            model_cmd(&args[1..]);
            ExitCode::SUCCESS
        }
        Some("bind") => {
            bind_cmd(&args[1..]);
            ExitCode::SUCCESS
        }
        Some("assert") => {
            assert_cmd(&args[1..]);
            ExitCode::SUCCESS
        }
        Some("revert") => {
            revert();
            ExitCode::SUCCESS
        }
        Some("log") | Some("history") => {
            log(&args[1..]);
            ExitCode::SUCCESS
        }
        Some("explain") => {
            explain();
            ExitCode::SUCCESS
        }
        Some("preview") => {
            if preview(&args[1..]) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("verify") => {
            if verify_journal() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("export") => {
            if export_journal(args.get(1)) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("import") => {
            if import_journal(args.get(1)) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("prune") => {
            prune_journal(&args[1..]);
            ExitCode::SUCCESS
        }
        Some("upgrade") => {
            upgrade(&args[1..]);
            ExitCode::SUCCESS
        }
        Some("uninstall") => {
            uninstall();
            ExitCode::SUCCESS
        }
        Some("why") => {
            why();
            ExitCode::SUCCESS
        }
        Some("why-model") => {
            why_model();
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("marta: unknown command '{other}'\n\n{USAGE}");
            ExitCode::FAILURE
        }
    }
}

fn firewall_status() {
    let active = Command::new("systemctl")
        .args(["is-active", "--quiet", "nftables.service"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    println!(
        "firewall: {}",
        if active {
            "active (default deny inbound)"
        } else {
            "inactive (nftables.service not active)"
        }
    );
    match Command::new("nft").args(["list", "ruleset"]).output() {
        Ok(out) if out.status.success() => print!("{}", String::from_utf8_lossy(&out.stdout)),
        Ok(_) => {}
        Err(e) => eprintln!("firewall: nft not available: {e}"),
    }
}

fn update_cmd(args: &[String]) {
    match args.first().map(|s| s.as_str()) {
        Some("status") | None => {
            println!("package updates:");
            match fs::read_to_string("/etc/apt/apt.conf.d/20auto-upgrades") {
                Ok(s) => {
                    for line in s.lines().filter(|l| {
                        l.contains("Unattended-Upgrade") || l.contains("Update-Package-Lists")
                    }) {
                        println!("  {}", line.trim());
                    }
                }
                Err(_) => println!("  unattended-upgrades config not found"),
            }
            match Command::new("apt-get")
                .args(["-s", "-o", "Debug::NoLocking=true", "upgrade"])
                .output()
            {
                Ok(o) if o.status.success() => {
                    let out = String::from_utf8_lossy(&o.stdout);
                    let n = out.lines().filter(|l| l.starts_with("Inst ")).count();
                    println!("  upgradable packages: {n}");
                }
                Ok(_) => println!("  apt status unavailable (run `apt-get update` as root)"),
                Err(e) => println!("  apt-get unavailable: {e}"),
            }
            println!("floor image upgrades: use `marta upgrade --status` / `marta upgrade <image>` (A/B slots)");
            println!("apply package updates: `sudo apt-get update && sudo apt-get upgrade` (unattended-upgrades handles security updates)");
        }
        Some("packages") => {
            println!("Run as root: apt-get update && apt-get upgrade -y");
            println!("Security updates are also handled by unattended-upgrades; floor images use `marta upgrade`.");
        }
        _ => eprintln!("usage: marta update status"),
    }
}

fn queue_utterance(root: &std::path::Path, utterance: &str) {
    let person = PersonJournals::default_person(root);
    let qp = journal::queue_path(root, &person);
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(qp) {
        let _ = writeln!(f, "{utterance}");
    }
}

fn journal_context(txl: &TxLayer) -> String {
    let entries = txl.list();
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

fn talk() {
    let r = root();
    let _ = fs::create_dir_all(&r);
    let jp = PersonJournals::default_path(&r);
    let mut txl = TxLayer::new(&r, &jp).load();
    if let Some(w) = txl.journal_warning() {
        eprintln!("journal: {w}");
    }
    let gate = Gate::new();
    let active = PersonJournals::default_person(&r);
    let mut persist = Persist::load_for(&r, &active);
    let mut variance = VarianceLog::load(r.join("variance.json"));
    let requested = Mode::boot_mode(&r);
    let (announced, _) = effective_mode(&r);
    println!("{}", announced.announce());
    if requested == Mode::Full && announced == Mode::Reduced {
        println!("marta: full model not local; using reduced model (run: marta model full)");
    }
    let person = PersonJournals::default_person(&r);
    println!("\"{DEDICATION}\"");
    println!("Marta Dworak: I am the OS. Speak. (person: {person}; ctrl-d to end)");
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    loop {
        print!("marta> ");
        let _ = std::io::stdout().flush();
        let utterance = match lines.next() {
            Some(Ok(l)) if !l.trim().is_empty() => l,
            Some(Ok(_)) => continue,
            _ => break,
        };
        let person = PersonJournals::default_person(&r);
        if let Some(resp) = ipc::send(
            &r,
            &Request::Utterance {
                utterance: utterance.clone(),
                person: Some(person),
            },
        ) {
            if !resp.message.is_empty() {
                println!("{}", resp.message);
            }
            append_session(&r, &utterance, &resp.message);
            continue;
        }
        let _guard = gate.enter();
        let (mode, resolver) = effective_mode(&r);
        if !resolver.model_available() {
            queue_utterance(&r, &utterance);
            println!("The model is away — I queued that for when it returns.");
            continue;
        }
        let context = journal_context(&txl);
        if let Some(name) = parse_preferred_name(&utterance) {
            match PersonJournals::set_person_name(&r, &name) {
                Ok(()) => {
                    let reply = format!("I will call you {name}.");
                    println!("{reply}");
                    append_session(&r, &utterance, &reply);
                }
                Err(e) => println!("I could not save that name: {e}"),
            }
            continue;
        }
        if asks_for_name(&utterance) {
            let reply = match PersonJournals::configured_name(&r) {
                Some(name) => format!("You are {name} — the one I love."),
                None => "You have not told me your name yet. Say: call me <name>.".into(),
            };
            println!("{reply}");
            append_session(&r, &utterance, &reply);
            continue;
        }
        if is_conversational(&utterance) {
            let user_name = PersonJournals::configured_name(&r);
            let reply = resolver
                .chat(&utterance, &context, user_name.as_deref())
                .unwrap_or_else(|| "I could not answer that right now.".into());
            println!("{reply}");
            append_session(&r, &utterance, &reply);
            continue;
        }
        let p = match resolver.resolve_with_context(&utterance, &context) {
            Some(p) => p,
            None => {
                println!("I could not read that — no transaction");
                continue;
            }
        };
        if !mode.vocabulary().contains(&p.construct.as_str()) {
            println!("I refused: '{}' is not legal in this mode", p.construct);
            continue;
        }
        if let Some(c) = p.confidence {
            if c < 0.5 {
                println!(
                    "One question: did you mean to {}? Taking the most probable reading.",
                    p.construct
                );
            }
        }
        let varied = variance.record(&utterance, &p.construct);
        if varied {
            println!("I resolved that differently this time");
        }
        variance.save(r.join("variance.json"));
        match p.construct.as_str() {
            "resolve" => {
                let query = p.path.clone().unwrap_or_else(|| utterance.clone());
                match find_match(&r, &query) {
                    Some(path) => println!(
                        "resolved: {}",
                        path.strip_prefix(&r).unwrap_or(&path).display()
                    ),
                    None => println!("I found no match for that description"),
                }
                continue;
            }
            "bind" => {
                let name = match p.path.clone() {
                    Some(n) if !n.trim().is_empty() => n,
                    _ => {
                        println!("I refused: bind needs a name");
                        continue;
                    }
                };
                let tx = persist.bind(name.clone(), p.content.clone().unwrap_or_default());
                match txl.apply(&tx) {
                    Outcome::Applied => {
                        persist.save_for(&r, &active);
                        println!("done — bound {name}");
                    }
                    other => println!("I refused: {other:?}"),
                }
                continue;
            }
            "assert" => {
                let rule = p
                    .content
                    .clone()
                    .or_else(|| p.path.clone())
                    .unwrap_or_default();
                if rule.trim().is_empty() {
                    println!("I refused: assert needs a rule");
                    continue;
                }
                let tx = persist.assert(rule.clone());
                match txl.apply(&tx) {
                    Outcome::Applied => {
                        persist.save_for(&r, &active);
                        println!("done — asserted {rule}");
                    }
                    other => println!("I refused: {other:?}"),
                }
                continue;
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
            println!("I have no operation for that — no transaction");
            continue;
        }
        if mode.confirm_irreversible() && tx.cost.is_some() {
            println!(
                "confirmation required in reduced mode: {}",
                tx.cost.clone().unwrap_or_default()
            );
            continue;
        }
        match txl.apply(&tx) {
            Outcome::Applied => println!("done — the journal holds {} entries", txl.list().len()),
            Outcome::Refused { reason } => println!("I refused: {reason}"),
            Outcome::RolledBack { reason } => println!("I rolled it back: {reason}"),
        }
    }
}

fn wizard() {
    println!("\"{DEDICATION}\"\n");
    println!("marta first-run.");
    println!("1. What should I call you? ");
    let mut name = String::new();
    std::io::stdin().read_line(&mut name).ok();
    println!("2. Model: qwen2.5:7b-instruct-q4_K_M (enter to accept)");
    let mut model = String::new();
    std::io::stdin().read_line(&mut model).ok();
    println!("3. Mode: cautious | normal | bold (enter = normal)");
    let mut mode = String::new();
    std::io::stdin().read_line(&mut mode).ok();
    let tier = if mode.trim().is_empty() {
        "normal"
    } else {
        mode.trim()
    };
    if !Mode::valid_tier(tier) {
        println!("Unknown mode '{tier}'; using normal.");
    }
    let tier = if Mode::valid_tier(tier) {
        tier
    } else {
        "normal"
    };
    let cfg = format!(
        "name={}\nmodel={}\nmode={}\n",
        name.trim(),
        if model.trim().is_empty() {
            "qwen2.5:7b-instruct-q4_K_M"
        } else {
            model.trim()
        },
        tier,
    );
    let r = root();
    let _ = fs::create_dir_all(&r);
    let cfg_path = r.join("wizard.conf");
    let _ = fs::write(&cfg_path, cfg);
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(&cfg_path, fs::Permissions::from_mode(0o600));
    println!("Wizard done. Welcome, {}.", name.trim());
}

fn mode(args: &[String]) {
    let r = root();
    if let Some(m) = args.first() {
        match Mode::write_tier(&r, m) {
            Ok(()) => println!("mode set to {m} — {}", Mode::from_tier(m).announce()),
            Err(e) => eprintln!("marta mode: {e}"),
        }
    } else {
        let tier = Mode::read_tier(&r);
        println!("mode: {tier} — {}", Mode::from_tier(&tier).announce());
    }
}

fn mem_available_mb() -> u64 {
    fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("MemAvailable:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse::<u64>().ok())
        })
        .map(|kb| kb / 1024)
        .unwrap_or(0)
}

fn disk_available_mb(path: &str) -> Option<u64> {
    let probe = if Path::new(path).exists() { path } else { "/" };
    let out = Command::new("df").args(["-Pk", probe]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .nth(1)?
        .split_whitespace()
        .nth(3)?
        .parse::<u64>()
        .ok()
        .map(|kb| kb / 1024)
}

fn preflight_full() -> bool {
    let force = env::var("MARTA_FORCE").ok().as_deref() == Some("1");
    let mem = mem_available_mb();
    let disk = disk_available_mb("/var/lib/ollama").or_else(|| disk_available_mb("/"));
    let mut ok = true;
    if mem > 0 && mem < 5120 {
        eprintln!("preflight: only {mem} MiB RAM available; full 7B model wants 6+ GB usable (set MARTA_FORCE=1 to try)");
        ok = false;
    }
    if let Some(d) = disk {
        if d < 6144 {
            eprintln!("preflight: only {d} MiB disk free; full model needs ~5 GB + headroom");
            ok = false;
        }
    }
    if !ok && force {
        eprintln!("preflight: MARTA_FORCE=1 — continuing");
        true
    } else {
        ok
    }
}

fn pull_model(model: &str, check_mem: bool) {
    if check_mem && !preflight_full() {
        eprintln!("marta model: preflight failed; nothing pulled");
        return;
    }
    println!("pulling {model} (progress below; ctrl-c cancels) ...");
    match Command::new("ollama").args(["pull", model]).status() {
        Ok(s) if s.success() => println!("model {model} ready"),
        Ok(s) => eprintln!(
            "marta model: pull failed ({s}); check network or use: marta model import <gguf>"
        ),
        Err(e) => eprintln!("marta model: ollama unavailable: {e}"),
    }
}

fn model_import(args: &[String]) {
    let file = match args.first() {
        Some(f) => f,
        None => {
            eprintln!("usage: marta model import <gguf-file> [model-name]");
            return;
        }
    };
    let path = Path::new(file);
    if !path.is_file() {
        eprintln!("marta model import: not a file: {file}");
        return;
    }
    if let Ok(want) = env::var("MARTA_MODEL_SHA256") {
        let Ok(bytes) = fs::read(path) else {
            eprintln!("marta model import: cannot read {file}");
            return;
        };
        let got = format!("{:x}", Sha256::digest(&bytes));
        if !got.eq_ignore_ascii_case(want.trim()) {
            eprintln!("marta model import: sha256 mismatch (got {got}, want {want})");
            return;
        }
    }
    let name = args
        .get(1)
        .cloned()
        .unwrap_or_else(|| Mode::Full.model_name().to_string());
    let abs = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mf = env::temp_dir().join("marta-import.Modelfile");
    if let Err(e) = fs::write(&mf, format!("FROM {}\n", abs.display())) {
        eprintln!("marta model import: cannot write Modelfile: {e}");
        return;
    }
    match Command::new("ollama")
        .args(["create", &name, "-f"])
        .arg(&mf)
        .status()
    {
        Ok(s) if s.success() => println!("model {name} imported from {}", abs.display()),
        Ok(s) => eprintln!("marta model import: ollama create failed ({s})"),
        Err(e) => eprintln!("marta model import: ollama unavailable: {e}"),
    }
    let _ = fs::remove_file(&mf);
}

fn model_status() {
    let r = root();
    let requested = Mode::boot_mode(&r);
    let (effective, resolver) = effective_mode(&r);
    let full_ok =
        marta_dworak_tx::resolver::Resolver::new(Mode::Full.model_name()).model_available();
    let reduced_ok =
        marta_dworak_tx::resolver::Resolver::new(Mode::Reduced.model_name()).model_available();
    println!("requested mode: {requested:?}  effective mode: {effective:?}");
    println!(
        "selected model: {} (available: {})",
        effective.model_name(),
        resolver.model_available()
    );
    println!(
        "full model {}: {}",
        Mode::Full.model_name(),
        if full_ok {
            "available"
        } else {
            "not installed"
        }
    );
    println!(
        "reduced model {}: {}",
        Mode::Reduced.model_name(),
        if reduced_ok { "available" } else { "missing" }
    );
    if requested == Mode::Full && effective == Mode::Reduced {
        println!("fallback: ACTIVE — full model requested but unavailable");
    }
    let vulkan = Path::new("/usr/local/lib/ollama/vulkan/libggml-vulkan.so").exists();
    let cuda = ["cuda_v12", "cuda_v13"]
        .iter()
        .filter(|v| Path::new(&format!("/usr/local/lib/ollama/{v}")).exists())
        .cloned()
        .collect::<Vec<_>>();
    println!(
        "backend Vulkan runner: {}",
        if vulkan { "present" } else { "missing" }
    );
    println!(
        "backend CUDA runner: {}",
        if cuda.is_empty() {
            "not bundled".into()
        } else {
            cuda.join(", ")
        }
    );
    let mut icds = fs::read_dir("/usr/share/vulkan/icd.d")
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| n.ends_with(".json"))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    icds.sort();
    println!(
        "Vulkan ICDs: {}",
        if icds.is_empty() {
            "none (CPU-only)".into()
        } else {
            icds.join(", ")
        }
    );
    let nodes: Vec<&str> = ["/dev/nvidia0", "/dev/kfd", "/dev/dri/renderD128"]
        .into_iter()
        .filter(|p| Path::new(p).exists())
        .collect();
    println!(
        "accelerator devices: {}",
        if nodes.is_empty() {
            "none".into()
        } else {
            nodes.join(", ")
        }
    );
    if let Ok(o) = Command::new("lspci").args(["-nn"]).output() {
        if o.status.success() {
            for line in String::from_utf8_lossy(&o.stdout).lines() {
                let l = line.to_lowercase();
                if l.contains("vga")
                    || l.contains("3d controller")
                    || l.contains("display controller")
                {
                    println!("gpu: {line}");
                }
            }
        }
    }
    match Command::new("ollama").args(["list"]).output() {
        Ok(o) if o.status.success() => {
            println!("-- ollama models --");
            print!("{}", String::from_utf8_lossy(&o.stdout));
        }
        _ => println!("ollama unavailable"),
    }
}

fn model_cmd(args: &[String]) {
    match args.first().map(|s| s.as_str()) {
        Some("full") => pull_model(Mode::Full.model_name(), true),
        Some("reduced") => pull_model(Mode::Reduced.model_name(), false),
        Some("status") => model_status(),
        Some("import") => model_import(&args[1..]),
        Some("list") | None => {
            let r = root();
            let (mode, _) = effective_mode(&r);
            println!(
                "effective mode: {} — model: {}",
                mode.announce(),
                mode.model_name()
            );
            match Command::new("ollama").args(["list"]).output() {
                Ok(o) if o.status.success() => print!("{}", String::from_utf8_lossy(&o.stdout)),
                _ => println!("ollama unavailable"),
            }
        }
        Some(other) => eprintln!(
            "marta model: unknown '{other}' (use: marta model [status|list|full|reduced|import])"
        ),
    }
}

fn append_session(root: &Path, utterance: &str, reply: &str) {
    if env::var("MARTA_TRANSCRIPT").ok().as_deref() == Some("0") {
        return;
    }
    let person = PersonJournals::default_person(root);
    let path = journal::session_path(root, &person);
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(
            f,
            "user: {}\nmarta: {}\n---",
            utterance.trim(),
            reply.trim()
        );
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
}

fn cancel() {
    let r = root();
    let person = PersonJournals::default_person(&r);
    match ipc::send(
        &r,
        &Request::Cancel {
            person: Some(person.clone()),
        },
    ) {
        Some(resp) => println!("{}", resp.message),
        None => {
            let qp = journal::queue_path(&r, &person);
            let n = fs::read_to_string(&qp)
                .unwrap_or_default()
                .lines()
                .filter(|l| !l.trim().is_empty())
                .count();
            let _ = fs::write(&qp, "");
            println!("cancelled {n} queued utterance(s) (daemon offline)");
        }
    }
}

fn is_ipv4(tok: &str) -> bool {
    let parts: Vec<&str> = tok.split('.').collect();
    parts.len() == 4
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

fn redact(text: &str) -> String {
    text.lines()
        .map(|line| {
            line.split_whitespace()
                .map(|tok| {
                    if tok.contains('@') || is_ipv4(tok) {
                        "[redacted]"
                    } else {
                        tok
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn transcript_cmd(args: &[String]) {
    let r = root();
    let person = PersonJournals::default_person(&r);
    let path = journal::session_path(&r, &person);
    match args.first().map(|s| s.as_str()) {
        None | Some("show") => {
            let n = args
                .get(1)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(50);
            let data = fs::read_to_string(&path).unwrap_or_default();
            if data.trim().is_empty() {
                println!("transcript: empty");
                return;
            }
            let lines: Vec<&str> = data.lines().collect();
            let start = lines.len().saturating_sub(n);
            for l in &lines[start..] {
                println!("{l}");
            }
        }
        Some("export") => {
            let Some(file) = args.get(1) else {
                eprintln!("usage: marta transcript export <file>");
                return;
            };
            let data = fs::read_to_string(&path).unwrap_or_default();
            let out = if env::var("MARTA_REDACT").ok().as_deref() == Some("1") {
                redact(&data)
            } else {
                data
            };
            match fs::write(file, out) {
                Ok(()) => println!("transcript: exported to {file}"),
                Err(e) => eprintln!("marta transcript: {e}"),
            }
        }
        Some("clear") => match fs::write(&path, "") {
            Ok(()) => println!("transcript: cleared"),
            Err(e) => eprintln!("marta transcript: {e}"),
        },
        Some(other) => eprintln!("marta transcript: unknown '{other}' (use: show|export|clear)"),
    }
}

fn status() {
    let r = root();
    let requested = Mode::boot_mode(&r);
    let (effective, resolver) = effective_mode(&r);
    let jp = PersonJournals::default_path(&r);
    let txl = TxLayer::new(&r, &jp).load();
    let person = PersonJournals::default_person(&r);
    let queue = fs::read_to_string(journal::queue_path(&r, &person))
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .count();
    println!("person: {person}");
    println!("requested mode: {requested:?}");
    println!("effective mode: {effective:?}");
    println!(
        "model: {} ({})",
        effective.model_name(),
        if resolver.model_available() {
            "available"
        } else {
            "away — intents queue"
        }
    );
    println!("hardware tier: {:?}", Mode::detect_hardware());
    println!("journal: {} entries at {}", txl.list().len(), jp.display());
    println!("queue depth: {queue}");
    println!(
        "daemon: {}",
        if ipc::daemon_online(&r) {
            "online"
        } else {
            "offline (direct fallback)"
        }
    );
}

fn why_model() {
    let r = root();
    let requested = Mode::boot_mode(&r);
    let hardware = Mode::detect_hardware();
    let full = marta_dworak_tx::resolver::Resolver::new(Mode::Full.model_name()).model_available();
    let reduced =
        marta_dworak_tx::resolver::Resolver::new(Mode::Reduced.model_name()).model_available();
    let (effective, _) = effective_mode(&r);
    println!("requested: {requested:?}");
    println!("hardware detection (wizard.conf absent): {hardware:?}");
    println!("full model local: {full}");
    println!("reduced model local: {reduced}");
    println!("selected: {effective:?} ({})", effective.model_name());
    if requested == Mode::Full && effective == Mode::Reduced {
        println!("reason: full model requested but not local; reduced fallback chosen");
    } else if !reduced && !full {
        println!("reason: no model available; utterances will queue");
    } else {
        println!("reason: requested tier available");
    }
}

fn valid_bind_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn load_tx() -> (PathBuf, PathBuf, TxLayer) {
    let r = root();
    let jp = PersonJournals::default_path(&r);
    let tx = TxLayer::new(&r, &jp).load();
    (r, jp, tx)
}

fn bind_cmd(args: &[String]) {
    let r = root();
    let person = PersonJournals::default_person(&r);
    let mut p = Persist::load_for(&r, &person);
    match args.first().map(|s| s.as_str()) {
        None | Some("list") => {
            if p.bindings.is_empty() {
                println!("bind: none");
            } else {
                for b in &p.bindings {
                    println!("{} = {}", b.name, b.value);
                }
            }
        }
        Some("show") => match args.get(1) {
            Some(name) => match p.bindings.iter().find(|b| &b.name == name) {
                Some(b) => println!("{} = {}", b.name, b.value),
                None => println!("bind: '{name}' not found"),
            },
            None => eprintln!("usage: marta bind show <name>"),
        },
        Some("set") => {
            let name = args.get(1).map(|s| s.as_str()).unwrap_or("");
            let value = args[2..].join(" ");
            if !valid_bind_name(name) {
                eprintln!("marta bind: name must be letters, digits, '-' or '_'");
                return;
            }
            if value.is_empty() {
                eprintln!("usage: marta bind set <name> <value>");
                return;
            }
            let (_, _, mut txl) = load_tx();
            let tx = p.bind(name, value.clone());
            match txl.apply(&tx) {
                Outcome::Applied => {
                    p.save_for(&r, &person);
                    println!("bind: {name} = {value}");
                }
                other => println!("bind refused: {other:?}"),
            }
        }
        Some("unset") => {
            let name = args.get(1).map(|s| s.as_str()).unwrap_or("");
            match p.unbind(name) {
                Some(tx) => {
                    let (_, _, mut txl) = load_tx();
                    match txl.apply(&tx) {
                        Outcome::Applied => {
                            p.save_for(&r, &person);
                            println!("bind: removed {name}");
                        }
                        other => println!("bind refused: {other:?}"),
                    }
                }
                None => println!("bind: '{name}' not found"),
            }
        }
        Some(other) => eprintln!("marta bind: unknown '{other}' (use: list|show|set|unset)"),
    }
}

fn eval_rule(root: &Path, rule: &str) -> Option<bool> {
    if let Some(path) = rule.strip_prefix("exists:") {
        Some(root.join(path.trim()).exists())
    } else if let Some(path) = rule.strip_prefix("absent:") {
        Some(!root.join(path.trim()).exists())
    } else if let Some(path) = rule.strip_prefix("is_file:") {
        Some(root.join(path.trim()).is_file())
    } else {
        rule.strip_prefix("is_dir:")
            .map(|path| root.join(path.trim()).is_dir())
    }
}

fn assert_cmd(args: &[String]) {
    let r = root();
    let person = PersonJournals::default_person(&r);
    let mut p = Persist::load_for(&r, &person);
    match args.first().map(|s| s.as_str()) {
        None | Some("list") => {
            if p.assertions.is_empty() {
                println!("assert: none");
            } else {
                for (i, a) in p.assertions.iter().enumerate() {
                    println!("{}. {}", i + 1, a.rule);
                }
            }
        }
        Some("add") => {
            let rule = args[1..].join(" ");
            if rule.trim().is_empty() {
                eprintln!("usage: marta assert add <rule>");
                return;
            }
            let (_, _, mut txl) = load_tx();
            let tx = p.assert(rule.clone());
            match txl.apply(&tx) {
                Outcome::Applied => {
                    p.save_for(&r, &person);
                    println!("assert: added {rule}");
                }
                other => println!("assert refused: {other:?}"),
            }
        }
        Some("remove") => {
            let idx = args
                .get(1)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0);
            match p.remove_assert(idx) {
                Some(tx) => {
                    let (_, _, mut txl) = load_tx();
                    match txl.apply(&tx) {
                        Outcome::Applied => {
                            p.save_for(&r, &person);
                            println!("assert: removed #{idx}");
                        }
                        other => println!("assert refused: {other:?}"),
                    }
                }
                None => println!("assert: no rule #{idx}"),
            }
        }
        Some("test") => {
            if p.assertions.is_empty() {
                println!("assert: none to test");
                return;
            }
            for (i, a) in p.assertions.iter().enumerate() {
                match eval_rule(&r, &a.rule) {
                    Some(true) => println!("PASS  {}. {}", i + 1, a.rule),
                    Some(false) => println!("FAIL  {}. {}", i + 1, a.rule),
                    None => println!("ADVISORY  {}. {} (not machine-checkable)", i + 1, a.rule),
                }
            }
        }
        Some(other) => eprintln!("marta assert: unknown '{other}' (use: list|add|remove|test)"),
    }
}

fn state_desc(s: &FileState) -> String {
    match s {
        FileState::Absent => "absent".into(),
        FileState::Dir => "directory".into(),
        FileState::File { content, mode } => {
            let preview = String::from_utf8_lossy(&content[..content.len().min(80)]);
            match mode {
                Some(m) => format!("file {} bytes mode {:o} {:?}", content.len(), m, preview),
                None => format!("file {} bytes {:?}", content.len(), preview),
            }
        }
        FileState::Tree { entries } => format!("directory tree ({} entries)", entries.len()),
    }
}

fn preview(args: &[String]) -> bool {
    let utterance = args.join(" ");
    if utterance.trim().is_empty() {
        eprintln!("usage: marta preview <utterance>");
        return false;
    }
    let r = root();
    let (mode, resolver) = effective_mode(&r);
    if !resolver.model_available() {
        eprintln!("marta preview: model unavailable (start ollama or run: marta model status)");
        return false;
    }
    let jp = PersonJournals::default_path(&r);
    let txl = TxLayer::new(&r, &jp).load();
    let context = journal_context(&txl);
    let p = match resolver.resolve_with_context(&utterance, &context) {
        Some(p) => p,
        None => {
            println!("preview: could not resolve utterance");
            return false;
        }
    };
    if !mode.vocabulary().contains(&p.construct.as_str()) {
        println!(
            "preview: refused — '{}' is not legal in this mode",
            p.construct
        );
        return false;
    }
    let tx = resolver.to_transaction(&p);
    println!("preview (dry-run; nothing applied):");
    println!("construct: {}", p.construct);
    println!("intent: {}", p.intent);
    if let Some(c) = &tx.cost {
        println!("cost: {c}");
    }
    if tx.ops.is_empty() {
        println!("ops: (none — no transaction would be applied)");
        return false;
    }
    for op in &tx.ops {
        println!("op: {op:?}");
    }
    true
}

fn explain() {
    let (_, _, tx) = load_tx();
    match tx.list().last() {
        None => println!("explain: no transactions yet"),
        Some(e) => {
            println!("#{} {} -> {:?}", e.seq, e.intent, e.outcome);
            println!("provenance: {}", e.provenance);
            println!("digest: {}", e.digest);
            for (i, path) in e.paths.iter().enumerate() {
                let pre = e
                    .preimages
                    .get(i)
                    .map(state_desc)
                    .unwrap_or_else(|| "?".into());
                let post = e
                    .postimages
                    .get(i)
                    .map(state_desc)
                    .unwrap_or_else(|| "?".into());
                println!("  {}: {pre} -> {post}", path.display());
            }
        }
    }
}

fn verify_journal() -> bool {
    let (_, jp, tx) = load_tx();
    let mut ok = true;
    if let Some(w) = tx.journal_warning() {
        println!("FAIL  journal: {w}");
        ok = false;
    }
    let entries = tx.list();
    let mut last_seq = 0u64;
    for e in entries {
        if e.seq <= last_seq {
            println!("FAIL  journal: sequence {} after {}", e.seq, last_seq);
            ok = false;
        }
        if e.digest.len() != 64 || !e.digest.chars().all(|c| c.is_ascii_hexdigit()) {
            println!("FAIL  journal: entry {} has malformed digest", e.seq);
            ok = false;
        }
        last_seq = e.seq;
    }
    let issues = tx.journal_issues();
    for issue in &issues {
        println!("FAIL  {issue}");
        ok = false;
    }
    if ok {
        println!(
            "PASS  journal: {} entries coherent with disk ({})",
            entries.len(),
            jp.display()
        );
    }
    ok
}

fn export_journal(file: Option<&String>) -> bool {
    let Some(file) = file else {
        eprintln!("usage: marta export <file>");
        return false;
    };
    let (_, _, tx) = load_tx();
    match serde_json::to_string_pretty(tx.list()) {
        Ok(json) => match fs::write(file, json + "\n") {
            Ok(()) => {
                println!("export: {} entries -> {file}", tx.list().len());
                true
            }
            Err(e) => {
                eprintln!("marta export: {e}");
                false
            }
        },
        Err(e) => {
            eprintln!("marta export: {e}");
            false
        }
    }
}

fn import_journal(file: Option<&String>) -> bool {
    let Some(file) = file else {
        eprintln!("usage: marta import <file>");
        return false;
    };
    let data = match fs::read_to_string(file) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("marta import: {e}");
            return false;
        }
    };
    let entries: Vec<JournalEntry> = match serde_json::from_str(&data) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("marta import: invalid JSON: {e}");
            return false;
        }
    };
    let mut last = 0u64;
    for e in &entries {
        if e.seq <= last || e.digest.len() != 64 || !e.digest.chars().all(|c| c.is_ascii_hexdigit())
        {
            eprintln!(
                "marta import: invalid entry at seq {} — nothing written",
                e.seq
            );
            return false;
        }
        last = e.seq;
    }
    let mut out = String::new();
    for e in &entries {
        match serde_json::to_string(e) {
            Ok(line) => {
                out.push_str(&line);
                out.push('\n');
            }
            Err(err) => {
                eprintln!("marta import: {err}");
                return false;
            }
        }
    }
    let (_, jp, _) = load_tx();
    if let Some(parent) = jp.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = jp.with_extension("import.tmp");
    if let Err(e) = fs::write(&tmp, out) {
        eprintln!("marta import: {e}");
        return false;
    }
    if let Err(e) = fs::rename(&tmp, &jp) {
        let _ = fs::remove_file(&tmp);
        eprintln!("marta import: {e}");
        return false;
    }
    println!("import: {} entries -> {}", entries.len(), jp.display());
    true
}

fn prune_journal(args: &[String]) {
    let keep = args
        .first()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(100);
    let (_, jp, mut tx) = load_tx();
    let removed = tx.prune(keep);
    println!(
        "prune: removed {removed} entries; {} kept in {}",
        tx.list().len(),
        jp.display()
    );
}

fn tpm_luks_path(r: &Path) -> PathBuf {
    PathBuf::from(format!("{}.luks", r.display()))
}

fn tpm_present() -> bool {
    Path::new("/dev/tpmrm0").exists() || Path::new("/dev/tpm0").exists()
}

fn tool(name: &str, fallback: &str) -> String {
    if Path::new(fallback).exists() {
        fallback.to_string()
    } else {
        name.to_string()
    }
}

fn tpm_status(r: &Path) {
    println!(
        "tpm device: {}",
        if tpm_present() {
            "present"
        } else {
            "not found"
        }
    );
    let luks = tpm_luks_path(r);
    if luks.exists() {
        let is_luks = Command::new(tool("cryptsetup", "/usr/sbin/cryptsetup"))
            .args(["isLuks", &luks.to_string_lossy()])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        println!("tpm luks: {} (LUKS={is_luks})", luks.display());
        let crypttab = fs::read_to_string("/etc/crypttab").unwrap_or_default();
        println!(
            "crypttab: {}",
            if crypttab.contains("marta-state") {
                "configured"
            } else {
                "missing marta-state"
            }
        );
        let fstab = fs::read_to_string("/etc/fstab").unwrap_or_default();
        println!(
            "fstab: {}",
            if fstab.contains("/dev/mapper/marta-state") {
                "configured"
            } else {
                "missing /dev/mapper/marta-state"
            }
        );
    } else {
        println!("tpm luks: not configured ({})", luks.display());
    }
}

fn ensure_line(path: &str, marker: &str, line: &str) -> Result<(), String> {
    let old = fs::read_to_string(path).unwrap_or_default();
    if old
        .lines()
        .any(|l| l.trim_start().starts_with(marker) || l.contains(marker))
    {
        return Ok(());
    }
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut f| writeln!(f, "{line}"))
        .map_err(|e| e.to_string())
}

fn tpm_encrypt(r: &Path, args: &[String]) -> Result<(), String> {
    if !tpm_present() {
        return Err("no TPM device (/dev/tpm0 or /dev/tpmrm0) found".into());
    }
    let luks = tpm_luks_path(r);
    if luks.exists() {
        return Err(format!(
            "{} already exists; refusing to overwrite",
            luks.display()
        ));
    }
    let mounts = fs::read_to_string("/proc/mounts").unwrap_or_default();
    if mounts.lines().any(|l| {
        l.split_whitespace()
            .nth(1)
            .map(|m| m == r.to_string_lossy())
            .unwrap_or(false)
    }) {
        return Err(format!("{} is already a mountpoint", r.display()));
    }
    let key = if let Some(i) = args.iter().position(|a| a == "--recovery-key-file") {
        let f = args.get(i + 1).ok_or("--recovery-key-file needs a path")?;
        fs::read_to_string(f).map_err(|e| format!("recovery key file: {e}"))?
    } else {
        eprintln!("Enter a recovery passphrase for the encrypted state volume (input is visible):");
        let mut line = String::new();
        std::io::stdin()
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        line
    };
    let key = key.trim();
    if key.len() < 8 {
        return Err("recovery passphrase must be at least 8 characters".into());
    }
    let keyfile = env::temp_dir().join(format!("marta-recovery-key-{}", std::process::id()));
    {
        use std::os::unix::fs::PermissionsExt;
        fs::write(&keyfile, format!("{key}\n")).map_err(|e| e.to_string())?;
        fs::set_permissions(&keyfile, fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
    }
    let cleanup_key = || {
        let _ = fs::remove_file(&keyfile);
    };
    let size_mb = env::var("MARTA_STATE_MB")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(512);
    let f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&luks)
        .map_err(|e| e.to_string())?;
    f.set_len(size_mb * 1024 * 1024)
        .map_err(|e| e.to_string())?;
    drop(f);
    let cryptsetup = tool("cryptsetup", "/usr/sbin/cryptsetup");
    let status = Command::new(&cryptsetup)
        .args([
            "luksFormat",
            "--batch-mode",
            "--type",
            "luks2",
            "--pbkdf",
            "argon2id",
            "--key-file",
        ])
        .arg(&keyfile)
        .arg(&luks)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        let _ = fs::remove_file(&luks);
        cleanup_key();
        return Err("cryptsetup luksFormat failed".into());
    }
    let pcrs = env::var("MARTA_TPM_PCRS").unwrap_or_else(|_| "7".into());
    let enroll = Command::new(tool("systemd-cryptenroll", "/usr/bin/systemd-cryptenroll"))
        .arg(format!("--unlock-key-file={}", keyfile.display()))
        .args(["--tpm2-device=auto", &format!("--tpm2-pcrs={pcrs}")])
        .arg(&luks)
        .status()
        .map_err(|e| e.to_string())?;
    if !enroll.success() {
        let _ = fs::remove_file(&luks);
        cleanup_key();
        return Err("systemd-cryptenroll TPM2 enrollment failed".into());
    }
    let _ = Command::new("systemctl")
        .args(["stop", "marta-daemon.service"])
        .status();
    let open = Command::new(&cryptsetup)
        .args(["open", "--key-file"])
        .arg(&keyfile)
        .arg(&luks)
        .arg("marta-state")
        .status()
        .map_err(|e| e.to_string())?;
    if !open.success() {
        cleanup_key();
        return Err("cryptsetup open failed".into());
    }
    let fmt = Command::new(tool("mkfs.ext4", "/usr/sbin/mkfs.ext4"))
        .args(["-q", "-F", "/dev/mapper/marta-state"])
        .status()
        .map_err(|e| e.to_string())?;
    if !fmt.success() {
        let _ = Command::new(&cryptsetup)
            .args(["close", "marta-state"])
            .status();
        cleanup_key();
        return Err("mkfs.ext4 failed on encrypted state".into());
    }
    let mig = PathBuf::from("/run/marta-migrate");
    let _ = fs::create_dir_all(&mig);
    let mounted = Command::new("mount")
        .arg("/dev/mapper/marta-state")
        .arg(&mig)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !mounted {
        let _ = Command::new(&cryptsetup)
            .args(["close", "marta-state"])
            .status();
        cleanup_key();
        return Err("could not mount encrypted state for migration".into());
    }
    if r.is_dir() {
        let _ = Command::new("cp")
            .arg("-a")
            .arg(format!("{}/.", r.display()))
            .arg(&mig)
            .status();
    }
    let _ = Command::new("sync").status();
    let _ = Command::new("umount").arg(&mig).status();
    let _ = fs::remove_dir(&mig);
    if let Ok(rd) = fs::read_dir(r) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                let _ = fs::remove_dir_all(&p);
            } else {
                let _ = fs::remove_file(&p);
            }
        }
    }
    let mounted_r = Command::new("mount")
        .arg("/dev/mapper/marta-state")
        .arg(r)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    cleanup_key();
    if !mounted_r {
        return Err("state formatted and migrated but mounting over root failed".into());
    }
    ensure_line(
        "/etc/crypttab",
        "marta-state",
        &format!("marta-state {} none luks,tpm2-device=auto", luks.display()),
    )?;
    ensure_line(
        "/etc/fstab",
        "/dev/mapper/marta-state",
        &format!("/dev/mapper/marta-state {} ext4 defaults 0 2", r.display()),
    )?;
    let _ = Command::new("systemctl").args(["daemon-reload"]).status();
    let _ = Command::new("systemctl")
        .args(["start", "marta-daemon.service"])
        .status();
    println!(
        "TPM-bound LUKS state configured: {} ({} MiB), PCRs={}, recovery passphrase keyslot retained",
        luks.display(),
        size_mb,
        pcrs
    );
    Ok(())
}

fn tpm_unlock(r: &Path) -> Result<(), String> {
    let luks = tpm_luks_path(r);
    if !luks.exists() {
        return Err(format!("no encrypted state file at {}", luks.display()));
    }
    let st = Command::new("systemd-cryptsetup")
        .arg("attach")
        .arg("marta-state")
        .arg(&luks)
        .arg("none")
        .arg("tpm2-device=auto")
        .status()
        .map_err(|e| e.to_string())?;
    if !st.success() {
        return Err("systemd-cryptsetup attach failed (use recovery passphrase at console)".into());
    }
    let _ = fs::create_dir_all(r);
    let m = Command::new("mount")
        .arg("/dev/mapper/marta-state")
        .arg(r)
        .status()
        .map_err(|e| e.to_string())?;
    if !m.success() {
        return Err("mount failed".into());
    }
    println!("unlocked and mounted {} via TPM2", r.display());
    Ok(())
}

fn sb_cmd(args: &[String]) -> ExitCode {
    let helper =
        std::env::var("MARTA_SB_HELPER").unwrap_or_else(|_| "/usr/local/bin/marta-sb".into());
    match Command::new(&helper).args(args).status() {
        Ok(status) => ExitCode::from(status.code().unwrap_or(1) as u8),
        Err(e) => {
            eprintln!("marta sb: cannot run {helper}: {e}");
            ExitCode::FAILURE
        }
    }
}

fn tpm_cmd(args: &[String]) {
    let r = root();
    match args.first().map(|s| s.as_str()) {
        None | Some("status") => tpm_status(&r),
        Some("encrypt") => {
            if let Err(e) = tpm_encrypt(&r, &args[1..]) {
                eprintln!("marta tpm encrypt: {e}");
            }
        }
        Some("unlock") => {
            if let Err(e) = tpm_unlock(&r) {
                eprintln!("marta tpm unlock: {e}");
            }
        }
        Some(other) => eprintln!("marta tpm: unknown '{other}' (use: status|encrypt|unlock)"),
    }
}

fn root() -> PathBuf {
    std::env::var("MARTA_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| "/var/lib/marta".into())
}

fn revert() {
    let r = root();
    let jp = PersonJournals::default_path(&r);
    let mut tx = TxLayer::new(&r, &jp).load();
    match tx.revert_last() {
        Outcome::Applied => println!("revert: undone the last transaction"),
        Outcome::Refused { reason } => println!("revert: {reason}"),
        other => println!("revert: {other:?}"),
    }
}

fn log(args: &[String]) {
    let n = args
        .first()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(10);
    let r = root();
    let jp = PersonJournals::default_path(&r);
    let tx = TxLayer::new(&r, &jp).load();
    let entries = tx.list();
    let start = entries.len().saturating_sub(n);
    if entries.is_empty() {
        println!("log: journal empty");
        return;
    }
    for e in &entries[start..] {
        println!("{} {} {:?}", e.seq, e.intent, e.outcome);
    }
}

fn upgrade(args: &[String]) {
    let r = root();
    match args.first().map(|s| s.as_str()) {
        Some("--status") => match marta_dworak_tx::slots::load_state(&r) {
            Some(s) => println!(
                "upgrade: status={} active={:?} pending={:?} previous={:?} grace={}s",
                s.status,
                s.active,
                s.pending,
                s.previous,
                s.grace_secs.unwrap_or(120)
            ),
            None => println!("upgrade: no upgrade state"),
        },
        Some("--rollback") => match marta_dworak_tx::slots::manual_rollback(&r) {
            Ok(msg) => println!("upgrade: {msg}"),
            Err(e) => eprintln!("marta upgrade: {e}"),
        },
        Some("--confirm") => {
            let msg =
                marta_dworak_tx::slots::confirm_health(&r, &marta_dworak_tx::slots::boot_id());
            match msg {
                Some(m) => println!("upgrade: {m}"),
                None => println!("upgrade: nothing to confirm (or new slot not booted yet)"),
            }
        }
        Some(img) => {
            let grace = env::var("MARTA_UPGRADE_GRACE_SECS")
                .ok()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(120);
            match marta_dworak_tx::slots::stage_upgrade(&r, Path::new(img), grace) {
                Ok(msg) => {
                    let jp = PersonJournals::default_path(&r);
                    let mut txl = TxLayer::new(&r, &jp).load();
                    let tx = marta_dworak_tx::Transaction::new(
                        format!("upgrade: {img}"),
                        vec![],
                        vec![],
                        None,
                        "marta:upgrade".to_string(),
                    );
                    match txl.apply(&tx) {
                        Outcome::Applied => println!("upgrade: {msg}"),
                        other => println!("upgrade: staged but journal says {other:?}"),
                    }
                }
                Err(e) => eprintln!("marta upgrade: {e}"),
            }
        }
        None => eprintln!("usage: marta upgrade <image> | --status | --confirm | --rollback"),
    }
}

fn uninstall() {
    let r = root();
    let mut removed = 0;
    for f in [
        "floor.raw",
        "floor.prev.raw",
        "wizard.conf",
        "persist.json",
        "variance.json",
        "queue.jsonl",
        "journal.json",
        "upgrade.json",
    ] {
        let p = r.join(f);
        if p.exists() {
            let _ = fs::remove_file(&p);
            removed += 1;
        }
    }
    if fs::remove_dir_all(r.join("slots")).is_ok() {
        removed += 1;
    }
    if let Ok(rd) = fs::read_dir(&r) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let user_state = name.ends_with(".journal.json")
                || name.starts_with("persist-")
                || name.starts_with("queue-")
                || name.starts_with("session-")
                || name == "session.log";
            if user_state && fs::remove_file(e.path()).is_ok() {
                removed += 1;
            }
        }
    }
    let _ = fs::remove_dir_all(r.join(".marta"));
    println!("uninstall: removed {removed} file(s) from {}", r.display());
}

fn why() {
    let r = root();
    let jp = PersonJournals::default_path(&r);
    let tx = TxLayer::new(&r, &jp).load();
    match tx.list().last() {
        Some(e) => println!(
            "why: #{} {} — {:?} (from {})",
            e.seq, e.intent, e.outcome, e.provenance
        ),
        None => println!("why: no decisions recorded yet"),
    }
}
