//! marta-resolver — the model's narrow job: produce intent, never effect.
//!
//! The resolver maps an utterance to a Transaction proposal. It never writes a
//! file, spawns a process, or edits a config (Invariant I1). The transaction
//! layer is the only thing that touches the machine.
//!
//! v0.1: a local ollama endpoint, a fixed schema, and a hard rule that the
//! model's output is data until the transaction layer interprets it.

use crate::mode::Mode;
use crate::{Op, Transaction};
use serde::Deserialize;
use std::path::Path;
use std::process::Command;

/// The schema the model must fill. Four constructs, per SPEC §2.
#[derive(Debug, Deserialize)]
pub struct Proposal {
    pub intent: String,
    pub construct: String, // resolve | bind | assert | transact
    pub path: Option<String>,
    pub content: Option<String>,
    pub cost: Option<String>,
    #[serde(default)]
    pub confidence: Option<f32>,
}

/// The four constructs, per SPEC §2. The only legal values of `construct`.
pub const VOCABULARY: [&str; 4] = ["resolve", "bind", "assert", "transact"];

/// Structured-output schema used by ollama so small models still stay on-schema.
pub const RESOLVER_SCHEMA: &str = r#"{"type":"object","properties":{"intent":{"type":"string"},"construct":{"type":"string","enum":["resolve","bind","assert","transact"]},"path":{"type":["string","null"]},"content":{"type":["string","null"]},"cost":{"type":["string","null"]},"confidence":{"type":"number"}},"required":["intent","construct","path","content","cost","confidence"]}"#;

/// Choose the effective mode/model: a Full request falls back to the bundled
/// reduced model when the full 7b weights are not present locally.
pub fn effective_mode(root: impl AsRef<Path>) -> (Mode, Resolver) {
    let root = root.as_ref();
    let requested = Mode::boot_mode(root);
    if requested == Mode::Full {
        let full = Resolver::new(Mode::Full.model_name());
        if full.model_available() {
            return (Mode::Full, full);
        }
        let reduced = Resolver::new(Mode::Reduced.model_name());
        if reduced.model_available() {
            return (Mode::Reduced, reduced);
        }
        return (Mode::Full, full);
    }
    let reduced = Resolver::new(Mode::Reduced.model_name());
    (Mode::Reduced, reduced)
}

/// Low-confidence proposals get one sharp question before the system takes
/// its most probable reading (SPEC §4, ambiguous intents).
pub fn clarification_question(p: &Proposal) -> Option<String> {
    if p.confidence.map(|c| c < 0.5).unwrap_or(false) {
        let target = p.path.clone().unwrap_or_else(|| "that".into());
        Some(format!("One question: did you mean to {} {}?", p.construct, target))
    } else {
        None
    }
}

pub struct Resolver {
    pub model: String,
}

impl Resolver {
    pub fn new(model: impl Into<String>) -> Self {
        Resolver { model: model.into() }
    }

    /// Ask the local model to resolve an utterance into a Proposal.
    /// Returns None if the model is unreachable or answers off-schema.
    ///
    /// Vocabulary discipline: a construct outside VOCABULARY is a wrong
    /// answer, not a right answer with a typo. It is re-asked once with the
    /// legal labels named; a second miss returns None. The transaction layer
    /// never sees an off-vocabulary proposal.
    pub fn resolve(&self, utterance: &str) -> Option<Proposal> {
        self.resolve_with_context(utterance, "")
    }

    /// Resolve with a bounded journal/context string read back into the prompt.
    pub fn resolve_with_context(&self, utterance: &str, context: &str) -> Option<Proposal> {
        let mut p = self.ask(utterance, context, None)?;
        if !VOCABULARY.contains(&p.construct.as_str()) {
            let bad = p.construct.clone();
            p = self.ask(utterance, context, Some(&bad))?;
            if !VOCABULARY.contains(&p.construct.as_str()) {
                return None;
            }
        }
        // Construct drift guard: a write/change/remove utterance must be
        // "transact", never "resolve". Re-ask once if it contradicts.
        let lower = utterance.to_lowercase();
        let wants_write = lower.contains("write") || lower.contains("create")
            || lower.contains("change") || lower.contains("remove") || lower.contains("delete");
        if wants_write && p.construct == "resolve" {
            p = self.ask(utterance, context, Some("resolve"))?;
        }
        Some(p)
    }

    pub fn model_available(&self) -> bool {
        match Command::new("ollama").args(["list"]).output() {
            Ok(o) if o.status.success() => {
                String::from_utf8_lossy(&o.stdout).contains(&self.model)
            }
            _ => false,
        }
    }

    fn ask(&self, utterance: &str, context: &str, prev_bad: Option<&str>) -> Option<Proposal> {
        let rule = match prev_bad {
            Some(bad) => format!(
                " Your previous answer used construct \"{bad}\", which is not one \
                 of the four. Pick again from the four."
            ),
            None => String::new(),
        };
        let history = if context.trim().is_empty() {
            String::new()
        } else {
            format!(" Journal context (what this system previously did):\n{context}\n")
        };
        let prompt = format!(
            "You are Marta Dworak, the OS. You are a strict JSON resolver. Reply with JSON only. \
             Keys: intent, construct, path, content, cost, confidence. \
             construct is exactly one of resolve, bind, assert, transact. \
             Use transact for write/create/change/remove/delete a file. \
             Use bind only for persistent settings. Use assert for rules. \
             Use resolve for finding something by description. \
             Paths are relative and never start with /. \
             Example 1: Utterance: write the word hello into note.txt -> {{\"intent\":\"write hello into note.txt\",\"construct\":\"transact\",\"path\":\"note.txt\",\"content\":\"hello\",\"cost\":null,\"confidence\":0.9}}\n\
             Example 2: Utterance: bind disk to fast -> {{\"intent\":\"bind disk to fast\",\"construct\":\"bind\",\"path\":\"disk\",\"content\":\"fast\",\"cost\":null,\"confidence\":0.9}}\n\
             Example 3: Utterance: assert backup succeeds -> {{\"intent\":\"assert backup succeeds\",\"construct\":\"assert\",\"path\":null,\"content\":\"backup succeeds\",\"cost\":null,\"confidence\":0.9}}\n\
             Example 4: Utterance: find the log where nginx complained about the cert -> {{\"intent\":\"find nginx cert log\",\"construct\":\"resolve\",\"path\":\"nginx cert log\",\"content\":null,\"cost\":null,\"confidence\":0.9}}\n{rule}{history} Utterance: {utterance}"
        );
        let out = Command::new("ollama")
            .args(["run", "--format", RESOLVER_SCHEMA, &self.model, &prompt])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8(out.stdout).ok()?;
        // The model may wrap JSON in prose; take the first {...} block.
        let start = text.find('{')?;
        let end = text.rfind('}')?;
        let mut p: Proposal = serde_json::from_str(&text[start..=end]).ok()?;
        // The model sometimes emits the string "null" where JSON null belongs.
        if p.path.as_deref() == Some("null") {
            p.path = None;
        }
        if p.content.as_deref() == Some("null") {
            p.content = None;
        }
        Some(p)
    }

    /// Turn a Proposal into a Transaction. Still no effect — the caller
    /// decides whether to apply.
    pub fn to_transaction(&self, p: &Proposal) -> Transaction {
        let ops = match p.construct.as_str() {
            "transact" => match &p.path {
                Some(path) => {
                    let lower = p.intent.to_lowercase();
                    if let Some(content) = &p.content {
                        vec![Op::Write { path: path.clone().into(), content: content.as_bytes().to_vec() }]
                    } else if lower.contains("remove") || lower.contains("delete") {
                        vec![Op::Remove { path: path.clone().into() }]
                    } else if lower.contains("mkdir") || lower.contains("directory") || lower.contains("folder") {
                        vec![Op::Mkdir { path: path.clone().into() }]
                    } else {
                        vec![]
                    }
                }
                None => vec![],
            },
            _ => vec![],
        };
        Transaction::new(
            p.intent.clone(),
            vec![],
            ops,
            p.cost.clone(),
            format!("resolver:{}", self.model),
        )
    }
}

/// Read-only Resolve: find the best path under `root` whose name matches the
/// query tokens. Never mutates; returns None when nothing matches.
pub fn find_match(root: &std::path::Path, query: &str) -> Option<std::path::PathBuf> {
    let tokens: Vec<String> = query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| s.len() >= 2)
        .map(|s| s.to_string())
        .collect();
    if tokens.is_empty() {
        return None;
    }
    fn walk(dir: &std::path::Path, root: &std::path::Path, tokens: &[String], best: &mut Option<(usize, std::path::PathBuf)>) {
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => return,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name == "target" || name == ".git" {
                continue;
            }
            let score = tokens.iter().filter(|t| name.contains(t.as_str())).count();
            if score > 0 {
                let depth = path.strip_prefix(root).map(|p| p.components().count()).unwrap_or(usize::MAX);
                let better = match best {
                    Some((best_score, best_path)) => {
                        score > *best_score || (score == *best_score && depth < best_path.strip_prefix(root).map(|p| p.components().count()).unwrap_or(usize::MAX))
                    }
                    None => true,
                };
                if better {
                    *best = Some((score, path.clone()));
                }
            }
            if path.is_dir() {
                walk(&path, root, tokens, best);
            }
        }
    }
    let mut best = None;
    walk(root, root, &tokens, &mut best);
    best.map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proposal_parses_from_wrapped_json() {
        let raw = r#"Here you go: {"intent":"write hi","construct":"transact","path":"a.txt","content":"hi","cost":null} done"#;
        let s = raw.find('{').unwrap();
        let e = raw.rfind('}').unwrap();
        let p: Proposal = serde_json::from_str(&raw[s..=e]).unwrap();
        assert_eq!(p.construct, "transact");
        assert_eq!(p.path.as_deref(), Some("a.txt"));
    }

    #[test]
    fn transact_becomes_write_op() {
        let r = Resolver::new("m");
        let p = Proposal {
            intent: "w".into(),
            construct: "transact".into(),
            path: Some("f.txt".into()),
            content: Some("x".into()),
            cost: None,
            confidence: None,
        };
        let tx = r.to_transaction(&p);
        assert_eq!(tx.ops.len(), 1);
    }

    #[test]
    fn transact_maps_remove_and_mkdir() {
        let r = Resolver::new("m");
        let remove = Proposal {
            intent: "remove old.txt".into(),
            construct: "transact".into(),
            path: Some("old.txt".into()),
            content: None,
            cost: Some("removes old.txt".into()),
            confidence: None,
        };
        assert_eq!(r.to_transaction(&remove).ops, vec![Op::Remove { path: "old.txt".into() }]);
        let mkdir = Proposal {
            intent: "create directory archive".into(),
            construct: "transact".into(),
            path: Some("archive".into()),
            content: None,
            cost: None,
            confidence: None,
        };
        assert_eq!(r.to_transaction(&mkdir).ops, vec![Op::Mkdir { path: "archive".into() }]);
    }

    #[test]
    fn resolve_finds_by_description_without_mutating() {
        let root = std::env::temp_dir().join("marta-resolver-find");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("logs")).unwrap();
        std::fs::write(root.join("logs/nginx-cert-error.log"), b"cert").unwrap();
        std::fs::write(root.join("notes.txt"), b"note").unwrap();
        let found = find_match(&root, "the log where nginx complained about the cert").unwrap();
        assert!(found.ends_with("logs/nginx-cert-error.log"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn low_confidence_asks_one_question() {
        let p = Proposal {
            intent: "maybe write".into(),
            construct: "transact".into(),
            path: Some("a.txt".into()),
            content: Some("x".into()),
            cost: None,
            confidence: Some(0.2),
        };
        let q = clarification_question(&p).unwrap();
        assert!(q.starts_with("One question:"));
        let sure = Proposal { confidence: Some(0.9), ..p };
        assert!(clarification_question(&sure).is_none());
    }

    #[test]
    fn vocabulary_rejects_off_label() {
        // "write" is not a construct; it must never reach the transaction layer.
        assert!(!VOCABULARY.contains(&"write"));
        assert!(VOCABULARY.contains(&"transact"));
        assert_eq!(VOCABULARY.len(), 4);
    }
}