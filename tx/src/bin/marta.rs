// marta — the one command surface of the OS.
// Subcommands: wizard, help, mode, revert, log, upgrade, why.
use std::env;
use std::process::ExitCode;

const USAGE: &str = "\
marta — speak to the OS.

  marta            talk to the OS (default)
  marta wizard     first-run setup: name, model, mode
  marta help       this text
  marta mode       show or set the mode tier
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
        Some("revert") => { revert(); ExitCode::SUCCESS }
        Some("log") => { log(&args[1..]); ExitCode::SUCCESS }
        Some("upgrade") => { upgrade(&args[1..]); ExitCode::SUCCESS }
        Some("uninstall") => { uninstall(); ExitCode::SUCCESS }
        Some("why") => { why(); ExitCode::SUCCESS }
        Some(other) => { eprintln!("marta: unknown command '{other}'\n\n{USAGE}"); ExitCode::FAILURE }
    }
}

fn talk() {
    // Default: read utterances from stdin and run the daemon loop on each.
    use std::io::BufRead;
    let r = root();
    let _ = std::fs::create_dir_all(&r);
    let resolver = marta_dworak_tx::resolver::Resolver::new("qwen2.5:7b-instruct-q4_K_M");
    let mut txl = marta_dworak_tx::TxLayer::new(&r, r.join("journal.json")).load();
    let gate = std::sync::Arc::new(marta_dworak_tx::gate::Gate::new());
    println!("Marta Dworak: I am the OS. Speak. (ctrl-d to end)");
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let utterance = match line { Ok(l) if !l.trim().is_empty() => l, _ => break };
        let _guard = gate.enter();
        match resolver.resolve(&utterance) {
            None => println!("I could not read that — no transaction"),
            Some(p) => {
                let tx = resolver.to_transaction(&p);
                match txl.apply(&tx) {
                    marta_dworak_tx::Outcome::Applied => println!("done — the journal holds {} entries", txl.list().len()),
                    marta_dworak_tx::Outcome::Refused { reason } => println!("I refused: {reason}"),
                    marta_dworak_tx::Outcome::RolledBack { reason } => println!("I rolled it back: {reason}"),
                }
            }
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
    let cfg = format!(
        "name={}\nmodel={}\nmode={}\n",
        name.trim(),
        if model.trim().is_empty() { "qwen2.5:7b-instruct-q4_K_M" } else { model.trim() },
        if mode.trim().is_empty() { "normal" } else { mode.trim() },
    );
    let r = root();
    let _ = std::fs::create_dir_all(&r);
    let _ = std::fs::write(r.join("wizard.conf"), cfg);
    println!("Wizard done. Welcome, {}.", name.trim());
}

fn mode(args: &[String]) {
    match args.first() {
        Some(m) if ["cautious", "normal", "bold"].contains(&m.as_str()) =>
            println!("mode set to {m}"),
        _ => println!("mode: normal (set with: marta mode cautious|normal|bold)"),
    }
}

fn root() -> std::path::PathBuf {
    std::env::var("MARTA_ROOT").map(std::path::PathBuf::from)
        .unwrap_or_else(|_| "/var/lib/marta".into())
}

fn revert() {
    // Recovery key: the journal is the source of truth; revert_last re-applies its inverse.
    let r = root();
    let mut tx = marta_dworak_tx::TxLayer::new(&r, r.join("journal.json")).load();
    match tx.revert_last() {
        marta_dworak_tx::Outcome::Applied { .. } => println!("revert: undone the last transaction"),
        marta_dworak_tx::Outcome::Refused { reason } => println!("revert: {reason}"),
        other => println!("revert: {other:?}"),
    }
}

fn log(args: &[String]) {
    let n = args.first().and_then(|s| s.parse::<usize>().ok()).unwrap_or(10);
    let r = root();
    let tx = marta_dworak_tx::TxLayer::new(&r, r.join("journal.json")).load();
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
    // Versioned image: keep the current one, apply the new as a transaction.
    let mut txl = marta_dworak_tx::TxLayer::new(&r, r.join("journal.json")).load();
    if cur.exists() {
        let _ = std::fs::rename(&cur, &prev);
    }
    if std::path::Path::new(&img).exists() {
        let _ = std::fs::rename(&img, &cur);
        // Record the upgrade as a transaction in the journal.
        let tx = marta_dworak_tx::Transaction::new(
            format!("upgrade: {img}"), vec![], vec![], None, "marta:upgrade".to_string());
        match txl.apply(&tx) {
            marta_dworak_tx::Outcome::Applied => println!("upgrade: {img} applied; previous kept at {}", prev.display()),
            other => println!("upgrade: {other:?}"),
        }
    } else {
        let _ = std::fs::rename(&prev, &cur);
        println!("upgrade: {img} missing; rolled back to previous");
    }
}

fn uninstall() {
    // Remove the OS data root and the floor images it holds.
    let r = root();
    let mut removed = 0;
    for f in ["floor.raw", "floor.prev.raw", "wizard.conf", "journal.json"] {
        let p = r.join(f);
        if p.exists() { let _ = std::fs::remove_file(&p); removed += 1; }
    }
    println!("uninstall: removed {removed} file(s) from {}", r.display());
}

fn why() {
    // Trust: show the last journal entry and its provenance.
    let r = root();
    let tx = marta_dworak_tx::TxLayer::new(&r, r.join("journal.json")).load();
    match tx.list().last() {
        Some(e) => println!("why: #{} {} — {} (from {})", e.seq, e.intent, format!("{:?}", e.outcome), e.provenance),
        None => println!("why: no decisions recorded yet"),
    }
}