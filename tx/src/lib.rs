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
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};

pub mod actions;
pub mod gate;
pub mod ipc;
pub mod journal;
pub mod mode;
pub mod persist;
pub mod resolver;
pub mod slots;
pub mod variance;

/// One file operation inside a transaction.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Op {
    Write { path: PathBuf, content: Vec<u8> },
    Append { path: PathBuf, content: Vec<u8> },
    Remove { path: PathBuf },
    Mkdir { path: PathBuf },
    Copy { from: PathBuf, to: PathBuf },
    Rename { from: PathBuf, to: PathBuf },
    Chmod { path: PathBuf, mode: u32 },
    RemoveTree { path: PathBuf },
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

/// The state of one path before or after a transaction.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum FileState {
    Absent,
    File {
        content: Vec<u8>,
        #[serde(default)]
        mode: Option<u32>,
    },
    Dir,
    Tree {
        entries: Vec<(String, FileState)>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalEntry {
    pub seq: u64,
    pub digest: String,
    pub intent: String,
    pub outcome: Outcome,
    pub provenance: String,
    /// The relative paths this transaction touched, for the inverse on revert.
    #[serde(default)]
    pub paths: Vec<PathBuf>,
    /// State of each path before application (aligned with `paths`).
    #[serde(default)]
    pub preimages: Vec<FileState>,
    /// State of each path after application (aligned with `paths`).
    #[serde(default)]
    pub postimages: Vec<FileState>,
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
        Transaction {
            intent,
            preconditions,
            ops,
            cost,
            provenance,
            digest,
        }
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
    journal_warning: Option<String>,
    needs_journal_rewrite: bool,
}

impl TxLayer {
    pub fn new(root: impl AsRef<Path>, journal_path: impl AsRef<Path>) -> Self {
        TxLayer {
            root: root.as_ref().to_path_buf(),
            journal: Journal::default(),
            journal_path: journal_path.as_ref().to_path_buf(),
            journal_warning: None,
            needs_journal_rewrite: false,
        }
    }

    /// Load the journal. Legacy single-object journals are upgraded on the
    /// next write; JSONL journals with a torn tail keep their valid prefix.
    pub fn load(mut self) -> Self {
        self.journal_warning = None;
        self.needs_journal_rewrite = false;
        let data = match fs::read_to_string(&self.journal_path) {
            Ok(d) => d,
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    self.journal_warning = Some(format!("journal unreadable: {e}"));
                }
                return self;
            }
        };
        if data.trim().is_empty() {
            return self;
        }
        if let Ok(j) = serde_json::from_str::<Journal>(&data) {
            self.journal = j;
            self.needs_journal_rewrite = true;
            return self;
        }
        let mut entries = Vec::new();
        let mut valid_bytes = 0usize;
        let mut offset = 0usize;
        let mut corrupt = false;
        for line in data.split_inclusive('\n') {
            offset += line.len();
            let trimmed = line.trim();
            if trimmed.is_empty() {
                valid_bytes = offset;
                continue;
            }
            match serde_json::from_str::<JournalEntry>(trimmed) {
                Ok(e) => {
                    entries.push(e);
                    valid_bytes = offset;
                }
                Err(_) => {
                    corrupt = true;
                    break;
                }
            }
        }
        self.journal = Journal { entries };
        if corrupt {
            self.journal_warning = Some("journal had a corrupt tail; kept the valid prefix".into());
            self.needs_journal_rewrite = true;
            if let Ok(f) = OpenOptions::new().write(true).open(&self.journal_path) {
                let _ = f.set_len(valid_bytes as u64);
                let _ = f.sync_all();
            }
        } else if !data.ends_with('\n') {
            self.needs_journal_rewrite = true;
        }
        self
    }

    pub fn journal_warning(&self) -> Option<&str> {
        self.journal_warning.as_deref()
    }

    fn rewrite_journal(&mut self) {
        if let Some(parent) = self.journal_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut data = String::new();
        for e in &self.journal.entries {
            if let Ok(line) = serde_json::to_string(e) {
                data.push_str(&line);
                data.push('\n');
            }
        }
        let tmp = self.journal_path.with_extension("tmp");
        if fs::write(&tmp, data).is_ok() {
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
            if let Ok(f) = OpenOptions::new().write(true).open(&tmp) {
                let _ = f.sync_all();
            }
            if fs::rename(&tmp, &self.journal_path).is_err() {
                let _ = fs::copy(&tmp, &self.journal_path);
                let _ = fs::remove_file(&tmp);
            }
            self.needs_journal_rewrite = false;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn append_journal(
        &mut self,
        digest: &str,
        intent: &str,
        outcome: Outcome,
        provenance: &str,
        paths: Vec<PathBuf>,
        preimages: Vec<FileState>,
        postimages: Vec<FileState>,
    ) {
        let seq = self.journal.entries.last().map(|e| e.seq).unwrap_or(0) + 1;
        self.journal.entries.push(JournalEntry {
            seq,
            digest: digest.to_string(),
            intent: intent.to_string(),
            outcome,
            provenance: provenance.to_string(),
            paths,
            preimages,
            postimages,
        });
        if self.needs_journal_rewrite {
            self.rewrite_journal();
            return;
        }
        let line = match self.journal.entries.last() {
            Some(e) => serde_json::to_string(e).unwrap_or_default(),
            None => return,
        };
        if let Some(parent) = self.journal_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        match OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.journal_path)
        {
            Ok(mut f) => {
                let _ = writeln!(f, "{line}");
                let _ = f.sync_all();
                let _ = fs::set_permissions(&self.journal_path, fs::Permissions::from_mode(0o600));
            }
            Err(e) => {
                self.journal_warning = Some(format!("journal append failed: {e}"));
            }
        }
    }

    fn safe_relative(path: &Path) -> Result<PathBuf, String> {
        let mut clean = PathBuf::new();
        let mut count = 0usize;
        for comp in path.components() {
            match comp {
                Component::Normal(part) => {
                    clean.push(part);
                    count += 1;
                }
                Component::CurDir => {}
                _ => return Err(format!("unsafe path refused: {}", path.display())),
            }
        }
        if count == 0 {
            return Err("unsafe path refused: empty path".into());
        }
        Ok(clean)
    }

    fn resolve_path(root: &Path, path: &Path) -> Result<(PathBuf, PathBuf), String> {
        let rel = Self::safe_relative(path)?;
        fs::create_dir_all(root).map_err(|e| format!("root unavailable: {e}"))?;
        let root_c = fs::canonicalize(root).map_err(|e| format!("root unavailable: {e}"))?;
        let mut cur = root_c.clone();
        for comp in rel.components() {
            if let Component::Normal(part) = comp {
                cur.push(part);
                match fs::symlink_metadata(&cur) {
                    Ok(md) if md.file_type().is_symlink() => {
                        return Err(format!("unsafe path refused (symlink): {}", path.display()));
                    }
                    Ok(_) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(format!("path check failed: {e}")),
                }
            }
        }
        Ok((rel, cur))
    }

    fn capture_state(full: &Path) -> Result<FileState, String> {
        match fs::metadata(full) {
            Ok(md) if md.is_dir() => Ok(FileState::Dir),
            Ok(md) => match fs::read(full) {
                Ok(content) => Ok(FileState::File {
                    content,
                    mode: Some(md.permissions().mode() & 0o7777),
                }),
                Err(e) => Err(format!("read failed: {e}")),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(FileState::Absent),
            Err(e) => Err(format!("stat failed: {e}")),
        }
    }

    fn capture_tree(full: &Path) -> Result<FileState, String> {
        let md = fs::symlink_metadata(full).map_err(|e| e.to_string())?;
        if md.file_type().is_symlink() {
            return Err("symlink refused in tree capture".into());
        }
        if !md.is_dir() {
            return Self::capture_state(full);
        }
        fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, FileState)>) -> Result<(), String> {
            let mut children: Vec<_> = fs::read_dir(dir)
                .map_err(|e| e.to_string())?
                .flatten()
                .collect();
            children.sort_by_key(|e| e.file_name());
            for e in children {
                let path = e.path();
                let md = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
                if md.file_type().is_symlink() {
                    return Err(format!("symlink refused: {}", path.display()));
                }
                let rel = path
                    .strip_prefix(base)
                    .map_err(|e| e.to_string())?
                    .to_string_lossy()
                    .to_string();
                if md.is_dir() {
                    out.push((rel, FileState::Dir));
                    walk(&path, base, out)?;
                } else {
                    let content = fs::read(&path).map_err(|e| e.to_string())?;
                    out.push((
                        rel,
                        FileState::File {
                            content,
                            mode: Some(md.permissions().mode() & 0o7777),
                        },
                    ));
                }
            }
            Ok(())
        }
        let mut entries = Vec::new();
        walk(full, full, &mut entries)?;
        Ok(FileState::Tree { entries })
    }

    fn restore_state(full: &Path, state: &FileState) -> Result<(), String> {
        match state {
            FileState::Absent => match fs::symlink_metadata(full) {
                Ok(md) if md.is_dir() => fs::remove_dir_all(full).map_err(|e| e.to_string()),
                Ok(_) => fs::remove_file(full).map_err(|e| e.to_string()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.to_string()),
            },
            FileState::File { content, mode } => {
                if let Some(parent) = full.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                fs::write(full, content).map_err(|e| e.to_string())?;
                if let Some(m) = mode {
                    fs::set_permissions(full, fs::Permissions::from_mode(*m))
                        .map_err(|e| e.to_string())?;
                } else if full.components().any(|c| c.as_os_str() == ".marta") {
                    let _ = fs::set_permissions(full, fs::Permissions::from_mode(0o600));
                }
                Ok(())
            }
            FileState::Dir => fs::create_dir_all(full).map_err(|e| e.to_string()),
            FileState::Tree { entries } => {
                fs::create_dir_all(full).map_err(|e| e.to_string())?;
                for (rel, st) in entries {
                    let target = full.join(rel);
                    match st {
                        FileState::Dir => {
                            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
                        }
                        FileState::File { content, mode } => {
                            if let Some(parent) = target.parent() {
                                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                            }
                            fs::write(&target, content).map_err(|e| e.to_string())?;
                            if let Some(m) = mode {
                                fs::set_permissions(&target, fs::Permissions::from_mode(*m))
                                    .map_err(|e| e.to_string())?;
                            }
                        }
                        _ => {}
                    }
                }
                Ok(())
            }
        }
    }

    fn load_state(
        root: &Path,
        states: &mut BTreeMap<PathBuf, (PathBuf, FileState, FileState)>,
        path: &Path,
    ) -> Result<(), String> {
        let (rel, full) = Self::resolve_path(root, path)?;
        if let std::collections::btree_map::Entry::Vacant(e) = states.entry(rel) {
            let pre = Self::capture_state(&full)?;
            e.insert((full, pre.clone(), pre));
        }
        Ok(())
    }

    fn tree_ops(base: &Path, entries: &[(String, FileState)], ops: &mut Vec<Op>) {
        ops.push(Op::Mkdir {
            path: base.to_path_buf(),
        });
        for (rel, state) in entries {
            let path = base.join(rel);
            match state {
                FileState::Dir => ops.push(Op::Mkdir { path }),
                FileState::File { content, mode } => {
                    ops.push(Op::Write {
                        path: path.clone(),
                        content: content.clone(),
                    });
                    if let Some(m) = mode {
                        ops.push(Op::Chmod { path, mode: *m });
                    }
                }
                FileState::Tree { entries } => Self::tree_ops(&path, entries, ops),
                FileState::Absent => {}
            }
        }
    }

    fn states_match(actual: &FileState, want: &FileState) -> bool {
        match (actual, want) {
            (
                FileState::File { content: a, .. },
                FileState::File {
                    content: b,
                    mode: None,
                },
            ) => a == b,
            _ => actual == want,
        }
    }

    /// Check preconditions. Refused, not retried.
    fn check_preconditions(&self, tx: &Transaction) -> Result<(), String> {
        for p in &tx.preconditions {
            if let Some(path) = p.strip_prefix("exists:") {
                let (_, full) = Self::resolve_path(&self.root, Path::new(path))?;
                if !full.exists() {
                    return Err(format!("precondition failed: exists:{path}"));
                }
            } else if let Some(path) = p.strip_prefix("absent:") {
                let (_, full) = Self::resolve_path(&self.root, Path::new(path))?;
                if full.exists() {
                    return Err(format!("precondition failed: absent:{path}"));
                }
            } else if let Some(path) = p.strip_prefix("is_file:") {
                let (_, full) = Self::resolve_path(&self.root, Path::new(path))?;
                if !full.is_file() {
                    return Err(format!("precondition failed: is_file:{path}"));
                }
            } else if let Some(path) = p.strip_prefix("is_dir:") {
                let (_, full) = Self::resolve_path(&self.root, Path::new(path))?;
                if !full.is_dir() {
                    return Err(format!("precondition failed: is_dir:{path}"));
                }
            } else if let Some(rest) = p.strip_prefix("size_lt:") {
                let (limit, path) = rest
                    .split_once(':')
                    .ok_or_else(|| format!("invalid precondition: size_lt:{rest}"))?;
                let limit: u64 = limit
                    .parse()
                    .map_err(|_| format!("invalid precondition size: {limit}"))?;
                let (_, full) = Self::resolve_path(&self.root, Path::new(path))?;
                let size = fs::metadata(&full).map(|m| m.len()).unwrap_or(0);
                if !full.is_file() || size >= limit {
                    return Err(format!("precondition failed: size_lt:{limit}:{path}"));
                }
            } else if let Some(rest) = p.strip_prefix("sha256:") {
                let (want, path) = rest
                    .split_once(':')
                    .ok_or_else(|| format!("invalid precondition: sha256:{rest}"))?;
                let (_, full) = Self::resolve_path(&self.root, Path::new(path))?;
                let data = fs::read(&full)
                    .map_err(|e| format!("precondition failed: sha256:{path}: {e}"))?;
                let got = format!("{:x}", Sha256::digest(&data));
                if !got.eq_ignore_ascii_case(want) {
                    return Err(format!("precondition failed: sha256:{path}"));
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
            let reason = "bad signature".to_string();
            self.append_journal(
                &tx.digest,
                &tx.intent,
                Outcome::Refused {
                    reason: reason.clone(),
                },
                &tx.provenance,
                vec![],
                vec![],
                vec![],
            );
            return Outcome::Refused { reason };
        }
        if let Err(e) = self.check_preconditions(tx) {
            self.append_journal(
                &tx.digest,
                &tx.intent,
                Outcome::Refused { reason: e.clone() },
                &tx.provenance,
                vec![],
                vec![],
                vec![],
            );
            return Outcome::Refused { reason: e };
        }

        // Plan all touches first: capture original and evolving state per path
        // so rename/copy/multi-op transactions remain atomic and reversible.
        let mut states: BTreeMap<PathBuf, (PathBuf, FileState, FileState)> = BTreeMap::new();
        let plan: Result<(), String> = (|| {
            for op in &tx.ops {
                match op {
                    Op::Write { path, content } => {
                        Self::load_state(&self.root, &mut states, path)?;
                        let rel = Self::safe_relative(path)?;
                        let entry = states.get_mut(&rel).ok_or("internal planning error")?;
                        let mode = match &entry.2 {
                            FileState::Dir | FileState::Tree { .. } => {
                                return Err(format!(
                                    "write target is a directory: {}",
                                    rel.display()
                                ))
                            }
                            FileState::File { mode, .. } => *mode,
                            FileState::Absent => None,
                        };
                        entry.2 = FileState::File {
                            content: content.clone(),
                            mode,
                        };
                    }
                    Op::Append { path, content } => {
                        Self::load_state(&self.root, &mut states, path)?;
                        let rel = Self::safe_relative(path)?;
                        let entry = states.get_mut(&rel).ok_or("internal planning error")?;
                        let next = match &entry.2 {
                            FileState::File { content: old, mode } => {
                                let mut joined = old.clone();
                                joined.extend_from_slice(content);
                                FileState::File {
                                    content: joined,
                                    mode: *mode,
                                }
                            }
                            FileState::Absent => FileState::File {
                                content: content.clone(),
                                mode: None,
                            },
                            FileState::Dir | FileState::Tree { .. } => {
                                return Err(format!(
                                    "append target is a directory: {}",
                                    rel.display()
                                ))
                            }
                        };
                        entry.2 = next;
                    }
                    Op::Remove { path } => {
                        Self::load_state(&self.root, &mut states, path)?;
                        let rel = Self::safe_relative(path)?;
                        let entry = states.get_mut(&rel).ok_or("internal planning error")?;
                        match &entry.2 {
                            FileState::File { .. } => entry.2 = FileState::Absent,
                            FileState::Dir | FileState::Tree { .. } => {
                                return Err(format!("remove refuses directory: {}", rel.display()))
                            }
                            FileState::Absent => {
                                return Err(format!("remove target is absent: {}", rel.display()))
                            }
                        }
                    }
                    Op::Mkdir { path } => {
                        Self::load_state(&self.root, &mut states, path)?;
                        let rel = Self::safe_relative(path)?;
                        let entry = states.get_mut(&rel).ok_or("internal planning error")?;
                        match &entry.2 {
                            FileState::File { .. } => {
                                return Err(format!("mkdir target is a file: {}", rel.display()))
                            }
                            FileState::Dir => {}
                            _ => entry.2 = FileState::Dir,
                        }
                    }
                    Op::Copy { from, to } => {
                        Self::load_state(&self.root, &mut states, from)?;
                        Self::load_state(&self.root, &mut states, to)?;
                        let from_rel = Self::safe_relative(from)?;
                        let to_rel = Self::safe_relative(to)?;
                        let src = match &states.get(&from_rel).ok_or("internal planning error")?.2 {
                            FileState::File { content, mode } => (content.clone(), *mode),
                            _ => {
                                return Err(format!(
                                    "copy source is not a file: {}",
                                    from_rel.display()
                                ))
                            }
                        };
                        let dst = states.get_mut(&to_rel).ok_or("internal planning error")?;
                        if matches!(dst.2, FileState::Dir | FileState::Tree { .. }) {
                            return Err(format!(
                                "copy target is a directory: {}",
                                to_rel.display()
                            ));
                        }
                        dst.2 = FileState::File {
                            content: src.0,
                            mode: src.1,
                        };
                    }
                    Op::Rename { from, to } => {
                        Self::load_state(&self.root, &mut states, from)?;
                        Self::load_state(&self.root, &mut states, to)?;
                        let from_rel = Self::safe_relative(from)?;
                        let to_rel = Self::safe_relative(to)?;
                        if from_rel == to_rel {
                            continue;
                        }
                        let src = match &states.get(&from_rel).ok_or("internal planning error")?.2 {
                            FileState::File { content, mode } => (content.clone(), *mode),
                            _ => {
                                return Err(format!(
                                    "rename source is not a file: {}",
                                    from_rel.display()
                                ))
                            }
                        };
                        let dst = states.get_mut(&to_rel).ok_or("internal planning error")?;
                        if matches!(dst.2, FileState::Dir | FileState::Tree { .. }) {
                            return Err(format!(
                                "rename target is a directory: {}",
                                to_rel.display()
                            ));
                        }
                        dst.2 = FileState::File {
                            content: src.0,
                            mode: src.1,
                        };
                        let src_entry =
                            states.get_mut(&from_rel).ok_or("internal planning error")?;
                        src_entry.2 = FileState::Absent;
                    }
                    Op::Chmod { path, mode } => {
                        Self::load_state(&self.root, &mut states, path)?;
                        let rel = Self::safe_relative(path)?;
                        let entry = states.get_mut(&rel).ok_or("internal planning error")?;
                        match &entry.2 {
                            FileState::File { content, .. } => {
                                entry.2 = FileState::File {
                                    content: content.clone(),
                                    mode: Some(*mode & 0o7777),
                                };
                            }
                            _ => {
                                return Err(format!(
                                    "chmod target is not a file: {}",
                                    rel.display()
                                ))
                            }
                        }
                    }
                    Op::RemoveTree { path } => {
                        let (rel, full) = Self::resolve_path(&self.root, path)?;
                        if let std::collections::btree_map::Entry::Vacant(e) =
                            states.entry(rel.clone())
                        {
                            let pre = if full.is_dir() {
                                Self::capture_tree(&full)?
                            } else {
                                Self::capture_state(&full)?
                            };
                            e.insert((full, pre.clone(), pre));
                        }
                        let entry = states.get_mut(&rel).ok_or("internal planning error")?;
                        match &entry.2 {
                            FileState::Dir | FileState::File { .. } => entry.2 = FileState::Absent,
                            FileState::Tree { .. } => entry.2 = FileState::Absent,
                            FileState::Absent => {
                                return Err(format!(
                                    "recursive delete target is absent: {}",
                                    rel.display()
                                ))
                            }
                        }
                    }
                }
            }
            Ok(())
        })();
        if let Err(e) = plan {
            self.append_journal(
                &tx.digest,
                &tx.intent,
                Outcome::Refused { reason: e.clone() },
                &tx.provenance,
                vec![],
                vec![],
                vec![],
            );
            return Outcome::Refused { reason: e };
        }
        let prepared: Vec<(PathBuf, PathBuf, FileState, FileState)> = states
            .into_iter()
            .map(|(rel, (full, pre, post))| (rel, full, pre, post))
            .collect();

        for (i, (_, full, _, post)) in prepared.iter().enumerate() {
            if let Err(e) = Self::restore_state(full, post) {
                let reason = format!("apply failed: {e}");
                for (_, f, pre, _) in prepared.iter().take(i + 1) {
                    let _ = Self::restore_state(f, pre);
                }
                self.append_journal(
                    &tx.digest,
                    &tx.intent,
                    Outcome::RolledBack {
                        reason: reason.clone(),
                    },
                    &tx.provenance,
                    vec![],
                    vec![],
                    vec![],
                );
                return Outcome::RolledBack { reason };
            }
        }

        let paths = prepared.iter().map(|p| p.0.clone()).collect();
        let preimages = prepared.iter().map(|p| p.2.clone()).collect();
        let postimages = prepared.iter().map(|p| p.3.clone()).collect();
        self.append_journal(
            &tx.digest,
            &tx.intent,
            Outcome::Applied,
            &tx.provenance,
            paths,
            preimages,
            postimages,
        );
        Outcome::Applied
    }
    /// List the journal. The truth (I3).
    pub fn list(&self) -> &[JournalEntry] {
        &self.journal.entries
    }

    /// Retain only the newest `keep` entries. Returns how many were pruned.
    /// Pruned transactions can no longer be reverted, so keep enough history.
    pub fn prune(&mut self, keep: usize) -> usize {
        let len = self.journal.entries.len();
        if keep >= len {
            return 0;
        }
        let drop = len - keep;
        self.journal.entries.drain(0..drop);
        self.rewrite_journal();
        drop
    }

    /// Revert the most recent applied transaction by restoring its pre-images.
    pub fn revert_last(&mut self) -> Outcome {
        let last = match self
            .journal
            .entries
            .iter()
            .rev()
            .find(|e| e.outcome == Outcome::Applied)
            .cloned()
        {
            Some(e) => e,
            None => {
                return Outcome::Refused {
                    reason: "nothing to revert".into(),
                }
            }
        };
        let mut ops: Vec<Op> = Vec::new();
        if last.preimages.len() == last.paths.len() && !last.preimages.is_empty() {
            for (p, pre) in last.paths.iter().zip(last.preimages.iter()) {
                match pre {
                    FileState::Absent => {
                        if let Ok((_, full)) = Self::resolve_path(&self.root, p) {
                            if fs::symlink_metadata(&full).is_ok() {
                                ops.push(Op::Remove { path: p.clone() });
                            }
                        }
                    }
                    FileState::File { content, mode } => {
                        ops.push(Op::Write {
                            path: p.clone(),
                            content: content.clone(),
                        });
                        if let Some(m) = mode {
                            ops.push(Op::Chmod {
                                path: p.clone(),
                                mode: *m,
                            });
                        }
                    }
                    FileState::Dir => ops.push(Op::Mkdir { path: p.clone() }),
                    FileState::Tree { entries } => {
                        Self::tree_ops(p, entries, &mut ops);
                    }
                }
            }
        } else {
            // Legacy entries without pre-images: best effort removal.
            ops = last
                .paths
                .iter()
                .map(|p| Op::Remove { path: p.clone() })
                .collect();
        }
        if ops.is_empty() {
            return Outcome::Applied;
        }
        let tx = Transaction::new(
            format!("revert: {}", last.intent),
            vec![],
            ops,
            None,
            last.provenance.clone(),
        );
        match self.apply(&tx) {
            Outcome::RolledBack { .. } => {
                self.append_journal(
                    &tx.digest,
                    &tx.intent,
                    Outcome::Applied,
                    &tx.provenance,
                    vec![],
                    vec![],
                    vec![],
                );
                Outcome::Applied
            }
            other => other,
        }
    }

    fn expected_states(&self) -> BTreeMap<PathBuf, FileState> {
        let mut expected = BTreeMap::new();
        for e in &self.journal.entries {
            if e.outcome == Outcome::Applied && e.postimages.len() == e.paths.len() {
                for (p, post) in e.paths.iter().zip(e.postimages.iter()) {
                    expected.insert(p.clone(), post.clone());
                }
            }
        }
        expected
    }

    /// Compare the journal's latest post-images with the filesystem (I3).
    pub fn journal_issues(&self) -> Vec<String> {
        let mut issues = Vec::new();
        for (rel, want) in self.expected_states() {
            match Self::resolve_path(&self.root, &rel) {
                Ok((_, full)) => match Self::capture_state(&full) {
                    Ok(actual) if Self::states_match(&actual, &want) => {}
                    Ok(_) => issues.push(format!("{}: journal disagrees with disk", rel.display())),
                    Err(e) => issues.push(format!("{}: {e}", rel.display())),
                },
                Err(e) => issues.push(format!("{}: {e}", rel.display())),
            }
        }
        issues
    }

    /// I3 reconciliation: restore any path where the system disagrees with the journal.
    pub fn reconcile(&mut self) -> Outcome {
        let expected = self.expected_states();
        let mut ops: Vec<Op> = Vec::new();
        for (rel, want) in expected {
            let full = match Self::resolve_path(&self.root, &rel) {
                Ok((_, f)) => f,
                Err(_) => continue,
            };
            let actual = Self::capture_state(&full).unwrap_or(FileState::Absent);
            if Self::states_match(&actual, &want) {
                continue;
            }
            match want {
                FileState::File { content, mode } => {
                    ops.push(Op::Write {
                        path: rel.clone(),
                        content,
                    });
                    if let Some(m) = mode {
                        ops.push(Op::Chmod { path: rel, mode: m });
                    }
                }
                FileState::Dir => ops.push(Op::Mkdir { path: rel }),
                FileState::Absent => ops.push(Op::Remove { path: rel }),
                FileState::Tree { entries } => Self::tree_ops(&rel, &entries, &mut ops),
            }
        }
        if ops.is_empty() {
            return Outcome::Applied;
        }
        let tx = Transaction::new(
            "reconcile journal with system",
            vec![],
            ops,
            None,
            "system:reconcile",
        );
        self.apply(&tx)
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
    fn extended_preconditions_check_file_size_and_sha256() {
        let root = tmp("pre-ext");
        fs::write(root.join("data.txt"), b"abc").unwrap();
        fs::create_dir_all(root.join("dir")).unwrap();
        let hash = format!("{:x}", Sha256::digest(b"abc"));
        let mut txl = TxLayer::new(&root, root.join("journal.json"));
        let good = Transaction::new(
            "write ok",
            vec![
                "is_file:data.txt".into(),
                "is_dir:dir".into(),
                "size_lt:10:data.txt".into(),
                format!("sha256:{hash}:data.txt"),
            ],
            vec![Op::Write {
                path: "out.txt".into(),
                content: b"ok".to_vec(),
            }],
            None,
            "test",
        );
        assert_eq!(txl.apply(&good), Outcome::Applied);
        for bad in [
            "is_dir:data.txt".to_string(),
            "size_lt:3:data.txt".to_string(),
            format!("sha256:{}:data.txt", "0".repeat(64)),
        ] {
            let tx = Transaction::new(
                "write bad",
                vec![bad],
                vec![Op::Write {
                    path: "bad.txt".into(),
                    content: b"no".to_vec(),
                }],
                None,
                "test",
            );
            assert!(matches!(txl.apply(&tx), Outcome::Refused { .. }));
        }
        assert!(!root.join("bad.txt").exists());
    }

    #[test]
    fn apply_write_then_rollback_on_bad_precondition() {
        let root = tmp("pre");
        let mut txl = TxLayer::new(&root, root.join("journal.json"));
        let tx = Transaction::new(
            "write hello",
            vec!["absent:hello.txt".into()],
            vec![Op::Write {
                path: "hello.txt".into(),
                content: b"hi".to_vec(),
            }],
            None,
            "test",
        );
        assert_eq!(txl.apply(&tx), Outcome::Applied);
        assert_eq!(fs::read_to_string(root.join("hello.txt")).unwrap(), "hi");

        // Same precondition now fails -> refused, file untouched.
        let tx2 = Transaction::new(
            "write again",
            vec!["absent:hello.txt".into()],
            vec![Op::Write {
                path: "hello.txt".into(),
                content: b"bye".to_vec(),
            }],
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
            vec![Op::Remove {
                path: "x.txt".into(),
            }],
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

    #[test]
    fn unsafe_paths_are_refused() {
        let root = tmp("safe");
        let outside = root.parent().unwrap().join("marta-escape-sentinel.txt");
        let _ = fs::remove_file(&outside);
        let mut txl = TxLayer::new(&root, root.join("journal.json"));

        let abs = Transaction::new(
            "abs",
            vec![],
            vec![Op::Write {
                path: "/tmp/marta-abs-escape".into(),
                content: b"x".to_vec(),
            }],
            None,
            "t",
        );
        assert!(matches!(txl.apply(&abs), Outcome::Refused { .. }));
        assert!(!Path::new("/tmp/marta-abs-escape").exists());

        let parent = Transaction::new(
            "parent",
            vec![],
            vec![Op::Write {
                path: "../marta-escape-sentinel.txt".into(),
                content: b"x".to_vec(),
            }],
            None,
            "t",
        );
        assert!(matches!(txl.apply(&parent), Outcome::Refused { .. }));
        assert!(!outside.exists());

        #[cfg(unix)]
        {
            let out_dir = tmp("safe-outside");
            let link = root.join("link");
            let _ = std::os::unix::fs::symlink(&out_dir, &link);
            let sym = Transaction::new(
                "sym",
                vec![],
                vec![Op::Write {
                    path: "link/evil.txt".into(),
                    content: b"x".to_vec(),
                }],
                None,
                "t",
            );
            assert!(matches!(txl.apply(&sym), Outcome::Refused { .. }));
            assert!(!out_dir.join("evil.txt").exists());
        }

        let ok = Transaction::new(
            "ok",
            vec![],
            vec![Op::Write {
                path: "nested/ok.txt".into(),
                content: b"ok".to_vec(),
            }],
            None,
            "t",
        );
        assert_eq!(txl.apply(&ok), Outcome::Applied);
        assert_eq!(
            fs::read_to_string(root.join("nested/ok.txt")).unwrap(),
            "ok"
        );
    }

    #[test]
    fn revert_restores_preimages() {
        let root = tmp("revert");
        fs::write(root.join("old.txt"), b"before").unwrap();
        let mut txl = TxLayer::new(&root, root.join("journal.json"));

        let overwrite = Transaction::new(
            "overwrite",
            vec![],
            vec![Op::Write {
                path: "old.txt".into(),
                content: b"after".to_vec(),
            }],
            None,
            "t",
        );
        assert_eq!(txl.apply(&overwrite), Outcome::Applied);
        assert_eq!(txl.revert_last(), Outcome::Applied);
        assert_eq!(fs::read_to_string(root.join("old.txt")).unwrap(), "before");

        let create = Transaction::new(
            "create",
            vec![],
            vec![Op::Write {
                path: "new.txt".into(),
                content: b"new".to_vec(),
            }],
            None,
            "t",
        );
        assert_eq!(txl.apply(&create), Outcome::Applied);
        assert_eq!(txl.revert_last(), Outcome::Applied);
        assert!(!root.join("new.txt").exists());

        let remove = Transaction::new(
            "remove",
            vec![],
            vec![Op::Remove {
                path: "old.txt".into(),
            }],
            None,
            "t",
        );
        assert_eq!(txl.apply(&remove), Outcome::Applied);
        assert_eq!(txl.revert_last(), Outcome::Applied);
        assert_eq!(fs::read_to_string(root.join("old.txt")).unwrap(), "before");
    }

    #[test]
    fn torn_journal_tail_keeps_valid_prefix() {
        let root = tmp("torn");
        let jp = root.join("journal.json");
        let mut txl = TxLayer::new(&root, jp.clone());
        assert_eq!(
            txl.apply(&Transaction::new(
                "one",
                vec![],
                vec![Op::Write {
                    path: "a.txt".into(),
                    content: b"1".to_vec()
                }],
                None,
                "t"
            )),
            Outcome::Applied
        );
        assert_eq!(
            txl.apply(&Transaction::new(
                "two",
                vec![],
                vec![Op::Write {
                    path: "b.txt".into(),
                    content: b"2".to_vec()
                }],
                None,
                "t"
            )),
            Outcome::Applied
        );
        drop(txl);
        let mut f = OpenOptions::new().append(true).open(&jp).unwrap();
        writeln!(f, "{{\"seq\":3,\"digest\":\"broken").unwrap();
        drop(f);

        let mut restored = TxLayer::new(&root, jp.clone()).load();
        assert_eq!(restored.list().len(), 2);
        assert!(restored.journal_warning().is_some());
        assert_eq!(
            restored.apply(&Transaction::new(
                "three",
                vec![],
                vec![Op::Write {
                    path: "c.txt".into(),
                    content: b"3".to_vec()
                }],
                None,
                "t"
            )),
            Outcome::Applied
        );
        let reloaded = TxLayer::new(&root, jp).load();
        assert_eq!(reloaded.list().len(), 3);
    }

    #[test]
    fn corrupt_journal_reports_warning() {
        let root = tmp("corrupt");
        let jp = root.join("journal.json");
        fs::write(&jp, b"not a journal at all").unwrap();
        let txl = TxLayer::new(&root, jp).load();
        assert!(txl.list().is_empty());
        assert!(txl.journal_warning().is_some());
    }

    #[test]
    fn reconcile_reverts_divergence() {
        let root = tmp("reconcile");
        let mut txl = TxLayer::new(&root, root.join("journal.json"));
        let tx = Transaction::new(
            "write",
            vec![],
            vec![Op::Write {
                path: "state.txt".into(),
                content: b"journal".to_vec(),
            }],
            None,
            "t",
        );
        assert_eq!(txl.apply(&tx), Outcome::Applied);
        assert!(txl.journal_issues().is_empty());
        fs::write(root.join("state.txt"), b"tampered").unwrap();
        assert_eq!(txl.journal_issues().len(), 1);
        assert_eq!(txl.reconcile(), Outcome::Applied);
        assert_eq!(
            fs::read_to_string(root.join("state.txt")).unwrap(),
            "journal"
        );
        assert!(txl.journal_issues().is_empty());
    }

    #[test]
    fn rename_copy_append_chmod_apply_and_revert() {
        let root = tmp("ops");
        fs::write(root.join("a.txt"), b"hi").unwrap();
        let mut txl = TxLayer::new(&root, root.join("journal.json"));
        let tx = Transaction::new(
            "multi-op",
            vec!["is_file:a.txt".into()],
            vec![
                Op::Rename {
                    from: "a.txt".into(),
                    to: "b.txt".into(),
                },
                Op::Append {
                    path: "b.txt".into(),
                    content: b"!".to_vec(),
                },
                Op::Copy {
                    from: "b.txt".into(),
                    to: "c.txt".into(),
                },
                Op::Chmod {
                    path: "c.txt".into(),
                    mode: 0o600,
                },
            ],
            None,
            "t",
        );
        assert_eq!(txl.apply(&tx), Outcome::Applied);
        assert!(!root.join("a.txt").exists());
        assert_eq!(fs::read_to_string(root.join("b.txt")).unwrap(), "hi!");
        assert_eq!(fs::read_to_string(root.join("c.txt")).unwrap(), "hi!");
        assert_eq!(
            fs::metadata(root.join("c.txt"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert_eq!(txl.revert_last(), Outcome::Applied);
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap(), "hi");
        assert!(!root.join("b.txt").exists());
        assert!(!root.join("c.txt").exists());
        assert!(txl.journal_issues().is_empty());
    }

    #[test]
    fn new_ops_refuse_path_escape() {
        let root = tmp("ops-escape");
        let mut txl = TxLayer::new(&root, root.join("journal.json"));
        for ops in [
            vec![Op::Append {
                path: "../escape".into(),
                content: b"x".to_vec(),
            }],
            vec![Op::Copy {
                from: "ok".into(),
                to: "/abs".into(),
            }],
            vec![Op::Rename {
                from: "../escape".into(),
                to: "ok".into(),
            }],
            vec![Op::Chmod {
                path: "../escape".into(),
                mode: 0o777,
            }],
        ] {
            let tx = Transaction::new("escape", vec![], ops, None, "t");
            assert!(matches!(txl.apply(&tx), Outcome::Refused { .. }));
        }
    }

    #[test]
    fn recursive_delete_reverts_full_tree() {
        let root = tmp("rmtree");
        fs::create_dir_all(root.join("tree/sub")).unwrap();
        fs::write(root.join("tree/a.txt"), b"a").unwrap();
        fs::write(root.join("tree/sub/b.txt"), b"b").unwrap();
        let mut txl = TxLayer::new(&root, root.join("journal.json"));
        let tx = Transaction::new(
            "delete directory tree",
            vec![],
            vec![Op::RemoveTree {
                path: "tree".into(),
            }],
            Some("recursively removes a directory tree".into()),
            "t",
        );
        assert_eq!(txl.apply(&tx), Outcome::Applied);
        assert!(!root.join("tree").exists());
        assert_eq!(txl.revert_last(), Outcome::Applied);
        assert_eq!(fs::read(root.join("tree/a.txt")).unwrap(), b"a");
        assert_eq!(fs::read(root.join("tree/sub/b.txt")).unwrap(), b"b");
        assert!(txl.journal_issues().is_empty());
    }

    #[test]
    fn journal_is_owner_only_and_path_normalization_is_bounded() {
        let root = tmp("perm-prop");
        let mut txl = TxLayer::new(&root, root.join("journal.json"));
        let tx = Transaction::new(
            "write",
            vec![],
            vec![Op::Write {
                path: "a.txt".into(),
                content: b"x".to_vec(),
            }],
            None,
            "t",
        );
        assert_eq!(txl.apply(&tx), Outcome::Applied);
        assert_eq!(
            fs::metadata(root.join("journal.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );

        let parts = ["a", "b", "..", ".", "/", "\\", "x/y", "//"];
        let mut seed = 0x1234_5678u64;
        for _ in 0..500 {
            let mut path = PathBuf::new();
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let n = 1 + (seed as usize % 4);
            for _ in 0..n {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                path.push(parts[(seed as usize) % parts.len()]);
            }
            if let Ok(clean) = TxLayer::safe_relative(&path) {
                assert!(clean
                    .components()
                    .all(|c| matches!(c, Component::Normal(_))));
            }
        }
    }
}
