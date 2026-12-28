//! marta-daemon — the control plane. Wires the resolver to the floor's
//! journal so a live utterance becomes a live transaction (SPEC §7 step 9).
//!
//! The loop: utterance -> resolver -> Transaction -> transaction layer ->
//! journal. The model never touches the machine (I1); the journal is the
//! truth (I3); the floor boots without this daemon (I2).

use marta_dworak_tx::resolver::Resolver;
use marta_dworak_tx::gate::Gate;
use marta_dworak_tx::mode::Mode;
use marta_dworak_tx::variance::VarianceRecord;
use marta_dworak_tx::{Outcome, TxLayer};
use std::env;
use std::path::PathBuf;
use std::sync::Arc;

fn main() {
    let args: Vec<String> = env::args().collect();
    let utterance = args.get(1).cloned().unwrap_or_else(|| {
        "write the word hello into note.txt".to_string()
    });
    let root = PathBuf::from(args.get(2).cloned().unwrap_or_else(|| "/var/lib/marta".into()));
    let _ = std::fs::create_dir_all(&root);

    let resolver = Resolver::new("qwen2.5:7b-instruct-q4_K_M");
    let mut txl = TxLayer::new(&root, root.join("journal.json")).load();
    let gate = Arc::new(Gate::new());

    // Mode tier: read from wizard.conf if present, else Full.
    let tier = std::fs::read_to_string(root.join("wizard.conf"))
        .ok()
        .and_then(|c| c.lines().find_map(|l| l.strip_prefix("mode=")).map(|s| s.to_string()))
        .unwrap_or_else(|| "normal".into());
    let mode = Mode::from_tier(&tier);
    println!("{}", mode.announce());

    println!("you said: {utterance}");
    // Serialize: one transaction at a time (SPEC §6.3).
    let _guard = gate.enter();
    match resolver.resolve(&utterance) {
        None => println!("I could not read that — no transaction"),
        Some(p) => {
            let tx = resolver.to_transaction(&p);
            println!("I will {} — {} step(s)", p.construct, tx.ops.len());
            // Variance: record how this utterance resolved (SPEC §6.5).
            let vr = VarianceRecord::new(&utterance).record(&p.construct);
            if vr.varied { println!("I resolved that differently this time"); }
            match txl.apply(&tx) {
                Outcome::Applied => println!("done — the journal holds {} entries", txl.list().len()),
                Outcome::Refused { reason } => println!("I refused: {reason}"),
                Outcome::RolledBack { reason } => println!("I rolled it back: {reason}"),
            }
        }
    }
}