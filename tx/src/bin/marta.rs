// marta — the one command surface of the OS.
// Subcommands: wizard, help, mode, revert, log, upgrade, uninstall, why.
use marta_dworak_tx::gate::Gate;
use marta_dworak_tx::journal::PersonJournals;
use marta_dworak_tx::mode::Mode;
use marta_dworak_tx::persist::Persist;
use marta_dworak_tx::resolver::{effective_mode, find_match};
use marta_dworak_tx::variance::VarianceLog;
use marta_dworak_tx::{Outcome, TxLayer};
use std::env;
use std::fs;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode};

const USAGE: &str = "\
marta — speak to the OS.

  marta            talk to the OS (default)
  marta wizard     first-run setup: name, model, mode
  marta help       this text
  marta mode       show or set the mode tier
  marta model      show models or pull a tier (reduced | full)
  marta revert     undo the last transaction
  marta log        show the journal tail
  marta upgrade    apply a new floor image as a transaction
  marta uninstall  remove the OS data and floor images
  marta why        explain the last decision
";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        None => { talk(); ExitCode::SUCCESS }
        Some("wizard") => { wizard(); ExitCode::SUCCESS }
        Some("help") | Some("--help") | Some("-h") => { println!("{USAGE}"); ExitCode::SUCCESS }
        Some("mode") => { mode(&args[1..]); ExitCode::SUCCESS }
        Some("model") => { model_cmd(&args[1..]); ExitCode::SUCCESS }
        Some("revert") => { revert(); ExitCode::SUCCESS }
        Some("log") => { log(&args[1..]); ExitCode::SUCCESS }
        Some("upgrade") => { upgrade(&args[1..]); ExitCode::SUCCESS }
        Some("uninstall") => { uninstall(); ExitCode::SUCCESS }
        Some("why") => { why(); ExitCode::SUCCESS }
        Some(other) => { eprintln!("marta: unknown command '{other}'\n\n{USAGE}"); ExitCode::FAILURE }
    }
}

fn queue_utterance(root: &std::path::Path, utterance: &str) {
    let qp = root.join("queue.jsonl");
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(qp) {
        let _ = writeln!(f, "{utterance}");
    }
}

fn journal_context(txl: &TxLayer) -> String {
    let entries = txl.list();
    let start = entries.len().saturating_sub(20);
    entries[start..]
        .iter()
        .map(|e| format!("#{} {:?}: {} ({})", e.seq, e.outcome, e.intent, e.provenance))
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
    let mut persist = Persist::load(r.join("persist.json"));
    let mut variance = VarianceLog::load(r.join("variance.json"));
    let requested = Mode::boot_mode(&r);
    let (announced, _) = effective_mode(&r);
    println!("{}", announced.announce());
    if requested == Mode::Full && announced == Mode::Reduced {
        println!("marta: full model not local; using reduced model (run: marta model full)");
    }
    println!("Marta Dworak: I am the OS. Speak. (ctrl-d to end)");
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let utterance = match line { Ok(l) if !l.trim().is_empty() => l, _ => break };
        let _guard = gate.enter();
        let (mode, resolver) = effective_mode(&r);
        if !resolver.model_available() {
            queue_utterance(&r, &utterance);
            println!("The model is away — I queued that for when it returns.");
            continue;
        }
        let context = journal_context(&txl);
        let p = match resolver.resolve_with_context(&utterance, &context) {
            Some(p) => p,
            None => { println!("I could not read that — no transaction"); continue; }
        };
        if !mode.vocabulary().contains(&p.construct.as_str()) {
            println!("I refused: '{}' is not legal in this mode", p.construct);
            continue;
        }
        if let Some(c) = p.confidence {
            if c < 0.5 {
                println!("One question: did you mean to {}? Taking the most probable reading.", p.construct);
            }
        }
        if variance.record(&utterance, &p.construct) {
            println!("I resolved that differently this time");
        }
        variance.save(r.join("variance.json"));
        match p.construct.as_str() {
            "resolve" => {
                let query = p.path.clone().unwrap_or_else(|| utterance.clone());
                match find_match(&r, &query) {
                    Some(path) => println!("resolved: {}", path.strip_prefix(&r).unwrap_or(&path).display()),
                    None => println!("I found no match for that description"),
                }
                continue;
            }
            "bind" => {
                let name = match p.path.clone() { Some(n) if !n.trim().is_empty() => n, _ => { println!("I refused: bind needs a name"); continue; } };
                let tx = persist.bind(name.clone(), p.content.clone().unwrap_or_default());
                match txl.apply(&tx) {
                    Outcome::Applied => { persist.save(r.join("persist.json")); println!("done — bound {name}"); }
                    other => println!("I refused: {other:?}"),
                }
                continue;
            }
            "assert" => {
                let rule = p.content.clone().or_else(|| p.path.clone()).unwrap_or_default();
                if rule.trim().is_empty() { println!("I refused: assert needs a rule"); continue; }
                let tx = persist.assert(rule.clone());
                match txl.apply(&tx) {
                    Outcome::Applied => { persist.save(r.join("persist.json")); println!("done — asserted {rule}"); }
                    other => println!("I refused: {other:?}"),
                }
                continue;
            }
            _ => {}
        }
        let tx = resolver.to_transaction(&p);
        if tx.ops.is_empty() {
            println!("I have no operation for that — no transaction");
            continue;
        }
        if mode.confirm_irreversible() && tx.cost.is_some() {
            println!("confirmation required in reduced mode: {}", tx.cost.clone().unwrap_or_default());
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
    let tier = if mode.trim().is_empty() { "normal" } else { mode.trim() };
    if !Mode::valid_tier(tier) {
        println!("Unknown mode '{tier}'; using normal.");
    }
    let tier = if Mode::valid_tier(tier) { tier } else { "normal" };
    let cfg = format!(
        "name={}\nmodel={}\nmode={}\n",
        name.trim(),
        if model.trim().is_empty() { "qwen2.5:7b-instruct-q4_K_M" } else { model.trim() },
        tier,
    );
    let r = root();
    let _ = fs::create_dir_all(&r);
    let _ = fs::write(r.join("wizard.conf"), cfg);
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

fn pull_model(model: &str) {
    println!("pulling {model} ...");
    match Command::new("ollama").args(["pull", model]).status() {
        Ok(s) if s.success() => println!("model {model} ready"),
        Ok(s) => eprintln!("marta model: pull failed ({s})"),
        Err(e) => eprintln!("marta model: ollama unavailable: {e}"),
    }
}

fn model_cmd(args: &[String]) {
    match args.first().map(|s| s.as_str()) {
        Some("full") => pull_model(Mode::Full.model_name()),
        Some("reduced") => pull_model(Mode::Reduced.model_name()),
        Some("list") | None => {
            let r = root();
            let (mode, _) = effective_mode(&r);
            println!("effective mode: {} — model: {}", mode.announce(), mode.model_name());
            match Command::new("ollama").args(["list"]).output() {
                Ok(o) if o.status.success() => print!("{}", String::from_utf8_lossy(&o.stdout)),
                _ => println!("ollama unavailable"),
            }
        }
        Some(other) => eprintln!("marta model: unknown '{other}' (use: marta model [full|reduced|list])"),
    }
}

fn root() -> PathBuf {
    std::env::var("MARTA_ROOT").map(PathBuf::from)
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
    let n = args.first().and_then(|s| s.parse::<usize>().ok()).unwrap_or(10);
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
    let cur = r.join("floor.raw");
    let prev = r.join("floor.prev.raw");
    let img = args.first().cloned().unwrap_or_else(|| cur.to_string_lossy().into_owned());
    let jp = PersonJournals::default_path(&r);
    let mut txl = TxLayer::new(&r, &jp).load();
    if cur.exists() {
        let _ = fs::rename(&cur, &prev);
    }
    if std::path::Path::new(&img).exists() {
        let _ = fs::rename(&img, &cur);
        let tx = marta_dworak_tx::Transaction::new(
            format!("upgrade: {img}"), vec![], vec![], None, "marta:upgrade".to_string());
        match txl.apply(&tx) {
            Outcome::Applied => println!("upgrade: {img} applied; previous kept at {}", prev.display()),
            other => println!("upgrade: {other:?}"),
        }
    } else {
        let _ = fs::rename(&prev, &cur);
        println!("upgrade: {img} missing; rolled back to previous");
    }
}

fn uninstall() {
    let r = root();
    let mut removed = 0;
    for f in ["floor.raw", "floor.prev.raw", "wizard.conf", "persist.json", "variance.json", "queue.jsonl", "journal.json"] {
        let p = r.join(f);
        if p.exists() { let _ = fs::remove_file(&p); removed += 1; }
    }
    if let Ok(rd) = fs::read_dir(&r) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.ends_with(".journal.json") {
                if fs::remove_file(e.path()).is_ok() { removed += 1; }
            }
        }
    }
    println!("uninstall: removed {removed} file(s) from {}", r.display());
}

fn why() {
    let r = root();
    let jp = PersonJournals::default_path(&r);
    let tx = TxLayer::new(&r, &jp).load();
    match tx.list().last() {
        Some(e) => println!("why: #{} {} — {} (from {})", e.seq, e.intent, format!("{:?}", e.outcome), e.provenance),
        None => println!("why: no decisions recorded yet"),
    }
}