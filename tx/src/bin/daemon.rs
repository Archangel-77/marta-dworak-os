//! marta-daemon — the persistent control plane.
//!
//! Boots without the model and stays supervised (I2). Utterances wait in a
//! queue while the model is unavailable and replay in order when it returns.
//! Every resolution reads journal context back into the prompt; bind/assert
//! persist and replay at boot; resolve is read-only.

use marta_dworak_tx::gate::Gate;
use marta_dworak_tx::journal::PersonJournals;
use marta_dworak_tx::mode::Mode;
use marta_dworak_tx::persist::Persist;
use marta_dworak_tx::resolver::{effective_mode, find_match};
use marta_dworak_tx::variance::VarianceLog;
use marta_dworak_tx::{Outcome, TxLayer};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

struct Control {
    root: PathBuf,
    txl: TxLayer,
    gate: Arc<Gate>,
    persist: Persist,
    variance: VarianceLog,
}

impl Control {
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

    /// Process one utterance. Returns false when the model is unavailable
    /// (the caller keeps the intent queued for replay).
    fn process(&mut self, utterance: &str) -> bool {
        let _guard = self.gate.enter();
        let (mode, resolver) = effective_mode(&self.root);
        if !resolver.model_available() {
            return false;
        }
        let context = self.journal_context();
        let p = match resolver.resolve_with_context(utterance, &context) {
            Some(p) => p,
            None => {
                println!("I could not read that — no transaction");
                return true;
            }
        };
        if !mode.vocabulary().contains(&p.construct.as_str()) {
            println!("I refused: '{}' is not legal in this mode", p.construct);
            return true;
        }
        if let Some(c) = p.confidence {
            if c < 0.5 {
                println!(
                    "One question: did you mean to {}? Taking the most probable reading.",
                    p.construct
                );
            }
        }
        let varied = self.variance.record(utterance, &p.construct);
        self.variance.save(self.root.join("variance.json"));
        if varied {
            println!("I resolved that differently this time");
        }
        match p.construct.as_str() {
            "resolve" => {
                let query = p.path.clone().unwrap_or_else(|| utterance.to_string());
                match find_match(&self.root, &query) {
                    Some(path) => println!(
                        "resolved: {}",
                        path.strip_prefix(&self.root).unwrap_or(&path).display()
                    ),
                    None => println!("I found no match for that description"),
                }
                return true;
            }
            "bind" => {
                let name = match p.path.clone() {
                    Some(n) if !n.trim().is_empty() => n,
                    _ => {
                        println!("I refused: bind needs a name");
                        return true;
                    }
                };
                let value = p.content.clone().unwrap_or_default();
                let tx = self.persist.bind(name.clone(), value);
                match self.txl.apply(&tx) {
                    Outcome::Applied => {
                        self.persist.save(self.root.join("persist.json"));
                        println!("done — bound {name}");
                    }
                    other => println!("I refused: {other:?}"),
                }
                return true;
            }
            "assert" => {
                let rule = p
                    .content
                    .clone()
                    .or_else(|| p.path.clone())
                    .unwrap_or_default();
                if rule.trim().is_empty() {
                    println!("I refused: assert needs a rule");
                    return true;
                }
                let tx = self.persist.assert(rule.clone());
                match self.txl.apply(&tx) {
                    Outcome::Applied => {
                        self.persist.save(self.root.join("persist.json"));
                        println!("done — asserted {rule}");
                    }
                    other => println!("I refused: {other:?}"),
                }
                return true;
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
            return true;
        }
        if mode.confirm_irreversible() && tx.cost.is_some() {
            println!(
                "confirmation required in reduced mode: {}",
                tx.cost.clone().unwrap_or_default()
            );
            return true;
        }
        match self.txl.apply(&tx) {
            Outcome::Applied => {
                println!("done — the journal holds {} entries", self.txl.list().len())
            }
            Outcome::Refused { reason } => println!("I refused: {reason}"),
            Outcome::RolledBack { reason } => println!("I rolled it back: {reason}"),
        }
        true
    }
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

    let jp = PersonJournals::default_path(&root);
    let mut txl = TxLayer::new(&root, &jp).load();
    if let Some(w) = txl.journal_warning() {
        eprintln!("journal: {w}");
    }
    if once.is_none() {
        if let Outcome::Applied = txl.reconcile() {
            // reconcile is a no-op when the journal and disk already agree
        }
    }
    let persist = Persist::load(root.join("persist.json"));
    if once.is_none() {
        for tx in persist.replay() {
            let _ = txl.apply(&tx);
        }
    }

    let mut ctx = Control {
        root: root.clone(),
        txl,
        gate: Arc::new(Gate::new()),
        persist,
        variance: VarianceLog::load(root.join("variance.json")),
    };

    if let Some(u) = once {
        if !ctx.process(&u) {
            println!("I could not read that — no transaction");
        }
        return;
    }

    let queue_path = root.join("queue.jsonl");
    loop {
        let queued: Vec<String> = fs::read_to_string(&queue_path)
            .unwrap_or_default()
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        let (_, resolver) = effective_mode(&root);
        if !queued.is_empty() && resolver.model_available() {
            let mut remaining = Vec::new();
            for u in queued {
                if !ctx.process(&u) {
                    remaining.push(u);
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
        thread::sleep(Duration::from_secs(2));
    }
}
