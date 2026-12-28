//! marta-persist — Bind and Assert, the persistent constructs.
//!
//! Bind  = make a setting persist.  Assert = a rule that must hold.
//! Both outlive the session and are re-applied at boot from the journal
//! (SPEC §2). Neither mutates the machine directly; each produces a
//! Transaction the transaction layer applies.

use crate::{Op, Transaction};
use serde::{Deserialize, Serialize};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// A binding: a name to a value, persisted.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Binding {
    pub name: String,
    pub value: String,
}

/// An assertion: a rule that must hold, re-checked at boot.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Assertion {
    pub rule: String,
}

/// The persistent store. Append-only, like the journal.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Persist {
    pub bindings: Vec<Binding>,
    pub assertions: Vec<Assertion>,
    #[serde(skip)]
    pub scope: String,
}

impl Persist {
    pub fn load(path: impl AsRef<Path>) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|d| serde_json::from_str(&d).ok())
            .unwrap_or_default()
    }

    pub fn load_for(root: impl AsRef<Path>, person: &str) -> Self {
        let p = crate::journal::sanitize_person(person);
        let mut persist = Self::load(crate::journal::persist_path(root, &p));
        if p != "marta" {
            persist.scope = p;
        }
        persist
    }

    pub fn save_for(&self, root: impl AsRef<Path>, person: &str) {
        let p = crate::journal::sanitize_person(person);
        self.save(crate::journal::persist_path(root, &p));
    }

    fn dir(&self) -> PathBuf {
        if self.scope.is_empty() {
            PathBuf::from(".marta")
        } else {
            PathBuf::from(".marta").join(&self.scope)
        }
    }

    pub fn save(&self, path: impl AsRef<Path>) {
        if let Ok(j) = serde_json::to_string(self) {
            let path = path.as_ref();
            let _ = fs::write(path, j);
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        }
    }

    /// Bind a name. Returns the transaction that materializes it.
    pub fn bind(&mut self, name: impl Into<String>, value: impl Into<String>) -> Transaction {
        let name = name.into();
        let value = value.into();
        self.bindings.retain(|b| b.name != name);
        self.bindings.push(Binding {
            name: name.clone(),
            value: value.clone(),
        });
        Transaction::new(
            format!("bind {name}"),
            vec![],
            vec![Op::Write {
                path: self.dir().join(format!("{name}.bind")),
                content: value.into_bytes(),
            }],
            None,
            "bind",
        )
    }

    /// Assert a rule. Duplicate rules are ignored. Returns the transaction
    /// that records it.
    pub fn assert(&mut self, rule: impl Into<String>) -> Transaction {
        let rule = rule.into();
        let index = match self.assertions.iter().position(|a| a.rule == rule) {
            Some(i) => i + 1,
            None => {
                self.assertions.push(Assertion { rule: rule.clone() });
                self.assertions.len()
            }
        };
        Transaction::new(
            format!("assert {rule}"),
            vec![],
            vec![Op::Write {
                path: self.dir().join(format!("assert-{index}.rule")),
                content: rule.into_bytes(),
            }],
            None,
            "assert",
        )
    }

    /// Remove a binding. Returns the transaction that removes its file.
    pub fn unbind(&mut self, name: &str) -> Option<Transaction> {
        if !self.bindings.iter().any(|b| b.name == name) {
            return None;
        }
        self.bindings.retain(|b| b.name != name);
        Some(Transaction::new(
            format!("unbind {name}"),
            vec![],
            vec![Op::Remove {
                path: self.dir().join(format!("{name}.bind")),
            }],
            None,
            "bind",
        ))
    }

    /// Remove the Nth assertion (1-based). Returns the transaction.
    pub fn remove_assert(&mut self, index: usize) -> Option<Transaction> {
        if index == 0 || index > self.assertions.len() {
            return None;
        }
        let rule = self.assertions.remove(index - 1).rule;
        Some(Transaction::new(
            format!("remove assert {rule}"),
            vec![],
            vec![Op::Remove {
                path: self.dir().join(format!("assert-{index}.rule")),
            }],
            None,
            "assert",
        ))
    }

    /// Re-apply every binding and assertion at boot. Returns the transactions.
    pub fn replay(&self) -> Vec<Transaction> {
        let mut txs = Vec::new();
        for b in &self.bindings {
            txs.push(Transaction::new(
                format!("replay bind {}", b.name),
                vec![],
                vec![Op::Write {
                    path: self.dir().join(format!("{}.bind", b.name)),
                    content: b.value.as_bytes().to_vec(),
                }],
                None,
                "replay",
            ));
        }
        for (i, a) in self.assertions.iter().enumerate() {
            txs.push(Transaction::new(
                format!("replay assert {}", a.rule),
                vec![],
                vec![Op::Write {
                    path: self.dir().join(format!("assert-{}.rule", i + 1)),
                    content: a.rule.as_bytes().to_vec(),
                }],
                None,
                "replay",
            ));
        }
        txs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_then_replay_reproduces() {
        let mut p = Persist::default();
        p.bind("disk", "/fast");
        let txs = p.replay();
        assert_eq!(txs.len(), 1);
        assert_eq!(txs[0].ops.len(), 1);
    }

    #[test]
    fn bind_is_idempotent_by_name() {
        let mut p = Persist::default();
        p.bind("disk", "/slow");
        p.bind("disk", "/fast");
        assert_eq!(p.bindings.len(), 1);
        assert_eq!(p.bindings[0].value, "/fast");
    }

    #[test]
    fn assert_records_rule_and_dedupes() {
        let mut p = Persist::default();
        p.assert("backup must succeed");
        p.assert("backup must succeed");
        assert_eq!(p.assertions.len(), 1);
        assert_eq!(p.replay().len(), 1);
    }

    #[test]
    fn unbind_and_remove_assert_emit_transactions() {
        let mut p = Persist::default();
        p.bind("disk", "/fast");
        p.assert("exists:notes.txt");
        assert!(p.unbind("disk").is_some());
        assert!(p.unbind("disk").is_none());
        assert!(p.remove_assert(1).is_some());
        assert!(p.remove_assert(1).is_none());
        assert!(p.bindings.is_empty());
        assert!(p.assertions.is_empty());
    }
}
