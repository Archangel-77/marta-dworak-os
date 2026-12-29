//! marta-journal — one journal per person, per SPEC §6.4.
//!
//! The journal is the policy, and policy is personal. A shared journal would
//! make one person's bind another's law. Each person gets their own journal
//! file; the transaction layer is per-person.

use serde::{Deserialize, Serialize};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// A per-person journal store. Path is derived from the person's name.
#[derive(Debug, Clone)]
pub struct PersonJournals {
    dir: PathBuf,
}

impl PersonJournals {
    pub fn new(dir: impl AsRef<Path>) -> Self {
        PersonJournals {
            dir: dir.as_ref().to_path_buf(),
        }
    }

    /// The active person for this process: `MARTA_USER`, else a non-root
    /// login name from `USER`/`LOGNAME`, else the `name=` in
    /// `<root>/wizard.conf`, else "marta".
    pub fn default_person(root: impl AsRef<Path>) -> String {
        if let Ok(u) = std::env::var("MARTA_USER") {
            if !u.trim().is_empty() {
                return sanitize_person(u.trim());
            }
        }
        for key in ["USER", "LOGNAME"] {
            if let Ok(u) = std::env::var(key) {
                let u = u.trim();
                if !u.is_empty() && u != "root" {
                    return sanitize_person(u);
                }
            }
        }
        if let Ok(conf) = fs::read_to_string(root.as_ref().join("wizard.conf")) {
            if let Some(name) = conf
                .lines()
                .find_map(|l| l.strip_prefix("name=").map(|s| s.trim()))
            {
                if !name.is_empty() {
                    return sanitize_person(name);
                }
            }
        }
        "marta".into()
    }

    /// The `name=` preference from `<root>/wizard.conf`, if any.
    pub fn configured_name(root: impl AsRef<Path>) -> Option<String> {
        let conf = fs::read_to_string(root.as_ref().join("wizard.conf")).ok()?;
        conf.lines()
            .find_map(|l| l.strip_prefix("name=").map(|s| s.trim().to_string()))
            .filter(|n| !n.is_empty())
    }

    /// Persist the human's preferred name in `<root>/wizard.conf`.
    pub fn set_person_name(root: impl AsRef<Path>, name: &str) -> Result<(), String> {
        let root = root.as_ref();
        fs::create_dir_all(root).map_err(|e| e.to_string())?;
        let path = root.join("wizard.conf");
        let old = fs::read_to_string(&path).unwrap_or_default();
        let mut lines: Vec<String> = old
            .lines()
            .filter(|l| !l.starts_with("name="))
            .map(|l| l.to_string())
            .collect();
        lines.push(format!("name={name}"));
        fs::write(&path, lines.join("\n") + "\n").map_err(|e| e.to_string())?;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        Ok(())
    }

    /// Journal path for the active/default person.
    pub fn default_path(root: impl AsRef<Path>) -> PathBuf {
        let root = root.as_ref();
        Self::new(root).path_for(&Self::default_person(root))
    }

    /// The journal file for a person. Created on first use.
    pub fn path_for(&self, person: &str) -> PathBuf {
        self.dir
            .join(format!("{}.journal.json", sanitize_person(person)))
    }

    /// Load a person's journal, or an empty one.
    pub fn load(&self, person: &str) -> PersonJournal {
        let p = self.path_for(person);
        fs::read_to_string(p)
            .ok()
            .and_then(|d| serde_json::from_str(&d).ok())
            .unwrap_or_default()
    }

    /// List every person with a journal.
    pub fn persons(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Ok(rd) = fs::read_dir(&self.dir) {
            for e in rd.flatten() {
                if let Some(name) = e.file_name().to_str() {
                    if let Some(stem) = name.strip_suffix(".journal.json") {
                        out.push(stem.to_string());
                    }
                }
            }
        }
        out.sort();
        out
    }
}

pub fn queue_path(root: impl AsRef<Path>, person: &str) -> PathBuf {
    let p = sanitize_person(person);
    if p == "marta" {
        root.as_ref().join("queue.jsonl")
    } else {
        root.as_ref().join(format!("queue-{p}.jsonl"))
    }
}

pub fn session_path(root: impl AsRef<Path>, person: &str) -> PathBuf {
    let p = sanitize_person(person);
    if p == "marta" {
        root.as_ref().join("session.log")
    } else {
        root.as_ref().join(format!("session-{p}.log"))
    }
}

pub fn persist_path(root: impl AsRef<Path>, person: &str) -> PathBuf {
    let p = sanitize_person(person);
    if p == "marta" {
        root.as_ref().join("persist.json")
    } else {
        root.as_ref().join(format!("persist-{p}.json"))
    }
}

pub fn sanitize_person(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.trim_matches('_').is_empty() {
        "marta".into()
    } else {
        cleaned
    }
}

/// One person's journal. Append-only, like the machine journal.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct PersonJournal {
    pub person: String,
    pub entries: Vec<String>,
}

impl PersonJournal {
    pub fn append(&mut self, entry: impl Into<String>) {
        self.entries.push(entry.into());
    }

    pub fn save(&self, path: impl AsRef<Path>) {
        if let Ok(j) = serde_json::to_string(self) {
            let path = path.as_ref();
            let _ = fs::write(path, j);
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("marta-pj-{name}"));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn journals_are_per_person() {
        let d = tmp("per");
        let pj = PersonJournals::new(&d);
        let mut a = pj.load("alice");
        a.append("did x");
        a.save(pj.path_for("alice"));
        let mut b = pj.load("bob");
        b.append("did y");
        b.save(pj.path_for("bob"));

        assert_eq!(pj.load("alice").entries.len(), 1);
        assert_eq!(pj.load("bob").entries.len(), 1);
        assert_ne!(pj.path_for("alice"), pj.path_for("bob"));
    }

    #[test]
    fn persons_lists_everyone() {
        let d = tmp("list");
        let pj = PersonJournals::new(&d);
        let a = pj.load("alice");
        a.save(pj.path_for("alice"));
        let b = pj.load("bob");
        b.save(pj.path_for("bob"));
        assert_eq!(pj.persons(), vec!["alice".to_string(), "bob".to_string()]);
    }
}
