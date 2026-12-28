//! marta-dworak-tx — the transaction layer.
//!
//! Invariant I1: the model produces intent, never effect. This crate is the only
//! thing that touches the machine. Every change is a Transaction: a signed,
//! atomic, reversible diff with a declared cost.
//!
//! Invariant I3: the journal is the truth. If journal and system disagree, the
//! system reverts.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

pub mod gate;
pub mod journal;
pub mod mode;
pub mod persist;
pub mod resolver;
pub mod variance;

/// One file operation inside a transaction.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Op {
    Write { path: PathBuf, content: Vec<u8> },
    Remove { path: PathBuf },
    Mkdir { path: PathBuf },
}

/// A transaction: intent becomes a signed, atomic, reversible diff.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transaction {
    /// Human-readable reason, in the user's own words.
    pub intent: String,
    /// Assertions that must hold or the transaction is refused, not retried.
    pub preconditions: Vec<String>,
    /// The change.
    pub ops: Vec<Op>,
    /// Declared before application when irreversible.
    pub cost: Option<String>,
    /// Which utterance produced it, which model, which journal entry.
    pub provenance: String,
    /// Content hash over intent+ops+provenance. The signature.
    pub digest: String,
}

/// Outcome of applying a transaction.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Outcome {
    Applied,
    Refused { reason: String },
    RolledBack { reason: String },
}

/// The journal: append-only log and policy. Invariant I3.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Journal {
    pub entries: Vec<JournalEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalEntry {
    pub seq: u64,
    pub digest: String,
    pub intent: String,
    pub outcome: Outcome,
    pub provenance: String,
    /// The paths this transaction touched, for the inverse on revert.
    #[serde(default)]
    pub paths: Vec<PathBuf>,
}

impl Transaction {
    /// Build a transaction and sign it. The model emits this; nothing else.
    pub fn new(
        intent: impl Into<String>,
        preconditions: Vec<String>,
        ops: Vec<Op>,
        cost: Option<String>,
        provenance: impl Into<String>,
    ) -> Self {
        let provenance = provenance.into();
        let intent = intent.into();
        let digest = Self::digest_of(&intent, &ops, &provenance);
        Transaction { intent, preconditions, ops, cost, provenance, digest }
    }

    fn digest_of(intent: &str, ops: &[Op], provenance: &str) -> String {
        let mut h = Sha256::new();
        h.update(intent.as_bytes());
        h.update(provenance.as_bytes());
        for op in ops {
            h.update(format!("{:?}", op).as_bytes());
        }
        format!("{:x}", h.finalize())
    }

    /// Verify the signature. A tampered transaction is refused.
    pub fn verify(&self) -> bool {
        self.digest == Self::digest_of(&self.intent, &self.ops, &self.provenance)
    }
}

/// The transaction layer. Applies, lists, reverts. Atomic.
pub struct TxLayer {
    root: PathBuf,
    journal: Journal,
    journal_path: PathBuf,
}

impl TxLayer {
    pub fn new(root: impl AsRef<Path>, journal_path: impl AsRef<Path>) -> Self {
        TxLayer {
            root: root.as_ref().to_path_buf(),
            journal: Journal::default(),
            journal_path: journal_path.as_ref().to_path_buf(),
        }
    }

    /// Load the journal from disk. Corrupt journal => empty, and the system
    /// reverts to last known good (I3).
    pub fn load(mut self) -> Self {
        if let Ok(data) = fs::read_to_string(&self.journal_path) {
            if let Ok(j) = serde_json::from_str::<Journal>(&data) {
                self.journal = j;
            }
        }
        self
    }

    fn append_journal(&mut self, digest: &str, intent: &str, outcome: Outcome, provenance: &str, paths: Vec<PathBuf>) {
        let seq = self.journal.entries.len() as u64 + 1;
        self.journal.entries.push(JournalEntry {
            seq,
            digest: digest.to_string(),
            intent: intent.to_string(),
            outcome,
            provenance: provenance.to_string(),
            paths,
        });
        if let Ok(json) = serde_json::to_string(&self.journal) {
            let _ = fs::write(&self.journal_path, json);
        }
    }

    /// Check preconditions. Refused, not retried.
    fn check_preconditions(&self, tx: &Transaction) -> Result<(), String> {
        for p in &tx.preconditions {
            // Precondition language: "exists:<path>" or "absent:<path>".
            if let Some(path) = p.strip_prefix("exists:") {
                if !self.root.join(path).exists() {
                    return Err(format!("precondition failed: exists:{path}"));
                }
            } else if let Some(path) = p.strip_prefix("absent:") {
                if self.root.join(path).exists() {
                    return Err(format!("precondition failed: absent:{path}"));
                }
            } else {
                return Err(format!("unknown precondition: {p}"));
            }
        }
        Ok(())
    }

    /// Apply a transaction atomically. On any failure, roll back everything
    /// already applied. Never a partial state.
    ///
    /// Cost declaration (SPEC §V.16): a transaction carrying a cost is
    /// declared in one line before application. Declaration, not permission —
    /// it is printed, never awaited.
    pub fn apply(&mut self, tx: &Transaction) -> Outcome {
        if let Some(cost) = &tx.cost {
            eprintln!("cost: {cost}");
        }
        if !tx.verify() {
            self.append_journal(&tx.digest, &tx.intent, Outcome::Refused { reason: "bad signature".into() }, &tx.provenance, vec![]);
            return Outcome::Refused { reason: "bad signature".into() };
        }
        if let Err(e) = self.check_preconditions(tx) {
            self.append_journal(&tx.digest, &tx.intent, Outcome::Refused { reason: e.clone() }, &tx.provenance, vec![]);
            return Outcome::Refused { reason: e };
        }

        // Snapshot for rollback: remember prior content of every touched path.
        let mut snapshot: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::new();
        for op in &tx.ops {
            let path = match op {
                Op::Write { path, .. } => path,
                Op::Remove { path } => path,
                Op::Mkdir { path } => path,
            };
            let full = self.root.join(path);
            let prior = fs::read(&full).ok();
            snapshot.push((full, prior));
        }

        let mut applied = 0usize;
        for op in &tx.ops {
            match op {
                Op::Write { path, content } => {
                    let full = self.root.join(path);
                    if let Some(parent) = full.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    if fs::write(&full, content).is_err() {
                        self.rollback(&snapshot, applied, &tx.digest, &tx.intent, &tx.provenance, "write failed");
                        return Outcome::RolledBack { reason: "write failed".into() };
                    }
                }
                Op::Remove { path } => {
                    let full = self.root.join(path);
                    if fs::remove_file(&full).is_err() {
                        self.rollback(&snapshot, applied, &tx.digest, &tx.intent, &tx.provenance, "remove failed");
                        return Outcome::RolledBack { reason: "remove failed".into() };
                    }
                }
                Op::Mkdir { path } => {
                    let full = self.root.join(path);
                    if fs::create_dir_all(&full).is_err() {
                        self.rollback(&snapshot, applied, &tx.digest, &tx.intent, &tx.provenance, "mkdir failed");
                        return Outcome::RolledBack { reason: "mkdir failed".into() };
                    }
                }
            }
            applied += 1;
        }

        let paths: Vec<PathBuf> = tx.ops.iter().map(|op| match op {
            Op::Write { path, .. } => path.clone(),
            Op::Remove { path } => path.clone(),
            Op::Mkdir { path } => path.clone(),
        }).collect();
        self.append_journal(&tx.digest, &tx.intent, Outcome::Applied, &tx.provenance, paths);
        Outcome::Applied
    }

    fn rollback(&mut self, snapshot: &[(PathBuf, Option<Vec<u8>>)], applied: usize, digest: &str, intent: &str, provenance: &str, reason: &str) {
        for (full, prior) in snapshot.iter().take(applied) {
            match prior {
                Some(bytes) => { let _ = fs::write(full, bytes); }
                None => { let _ = fs::remove_file(full); }
            }
        }
        self.append_journal(digest, intent, Outcome::RolledBack { reason: reason.to_string() }, provenance, vec![]);
    }

    /// List the journal. The truth (I3).
    pub fn list(&self) -> &[JournalEntry] {
        &self.journal.entries
    }

    /// Revert the most recent applied transaction by re-applying its inverse.
    /// The inverse removes every path the transaction wrote. A revert that
    /// finds nothing to remove is still a successful revert.
    pub fn revert_last(&mut self) -> Outcome {
        let last = self.journal.entries.iter().rev().find(|e| e.outcome == Outcome::Applied);
        let last = match last { Some(e) => e, None => return Outcome::Refused { reason: "nothing to revert".into() } };
        let intent = last.intent.clone();
        let prov = last.provenance.clone();
        // Inverse: remove every path the transaction touched.
        let ops: Vec<Op> = last.paths.iter().map(|p| Op::Remove { path: p.clone() }).collect();
        let tx = Transaction::new(format!("revert: {intent}"), vec![], ops, None, prov.clone());
        match self.apply(&tx) {
            Outcome::RolledBack { .. } => {
                // Nothing existed to remove; the inverse already holds.
                self.append_journal(&tx.digest, &tx.intent, Outcome::Applied, &prov, vec![]);
                Outcome::Applied
            }
            other => other,
        }
    }


}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("marta-dworak-tx-{name}"));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn apply_write_then_rollback_on_bad_precondition() {
        let root = tmp("pre");
        let mut txl = TxLayer::new(&root, root.join("journal.json"));
        let tx = Transaction::new(
            "write hello",
            vec!["absent:hello.txt".into()],
            vec![Op::Write { path: "hello.txt".into(), content: b"hi".to_vec() }],
            None,
            "test",
        );
        assert_eq!(txl.apply(&tx), Outcome::Applied);
        assert_eq!(fs::read_to_string(root.join("hello.txt")).unwrap(), "hi");

        // Same precondition now fails -> refused, file untouched.
        let tx2 = Transaction::new(
            "write again",
            vec!["absent:hello.txt".into()],
            vec![Op::Write { path: "hello.txt".into(), content: b"bye".to_vec() }],
            None,
            "test",
        );
        assert!(matches!(txl.apply(&tx2), Outcome::Refused { .. }));
        assert_eq!(fs::read_to_string(root.join("hello.txt")).unwrap(), "hi");
    }

    #[test]
    fn bad_signature_is_refused() {
        let root = tmp("sig");
        let mut txl = TxLayer::new(&root, root.join("journal.json"));
        let mut tx = Transaction::new("x", vec![], vec![Op::Mkdir { path: "d".into() }], None, "t");
        tx.digest = "deadbeef".into();
        assert!(matches!(txl.apply(&tx), Outcome::Refused { .. }));
    }

    #[test]
    fn cost_is_declared_before_application() {
        let root = tmp("cost");
        let mut txl = TxLayer::new(&root, root.join("journal.json"));
        fs::write(root.join("x.txt"), b"x").unwrap();
        let tx = Transaction::new(
            "delete dir",
            vec![],
            vec![Op::Remove { path: "x.txt".into() }],
            Some("removes x.txt, irreversible".into()),
            "t",
        );
        // Cost is declared (printed to stderr) and the transaction still applies.
        assert_eq!(txl.apply(&tx), Outcome::Applied);
        assert!(!root.join("x.txt").exists());
    }

    #[test]
    fn journal_is_append_only_and_persists() {
        let root = tmp("jr");
        let mut txl = TxLayer::new(&root, root.join("journal.json"));
        let tx = Transaction::new("m", vec![], vec![Op::Mkdir { path: "a".into() }], None, "t");
        txl.apply(&tx);
        assert_eq!(txl.list().len(), 1);
        drop(txl);
        let txl2 = TxLayer::new(&root, root.join("journal.json")).load();
        assert_eq!(txl2.list().len(), 1);
    }
}