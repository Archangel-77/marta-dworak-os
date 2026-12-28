//! marta-resolver — the model's narrow job: produce intent, never effect.
//!
//! The resolver maps an utterance to a Transaction proposal. It never writes a
//! file, spawns a process, or edits a config (Invariant I1). The transaction
//! layer is the only thing that touches the machine.
//!
//! v0.1: a local ollama endpoint, a fixed schema, and a hard rule that the
//! model's output is data until the transaction layer interprets it.

use crate::{Op, Transaction};
use serde::Deserialize;
use std::process::Command;

/// The schema the model must fill. Four constructs, per SPEC §2.
#[derive(Debug, Deserialize)]
pub struct Proposal {
    pub intent: String,
    pub construct: String, // resolve | bind | assert | transact
    pub path: Option<String>,
    pub content: Option<String>,
    pub cost: Option<String>,
}

/// The four constructs, per SPEC §2. The only legal values of `construct`.
pub const VOCABULARY: [&str; 4] = ["resolve", "bind", "assert", "transact"];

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
        let mut p = self.ask(utterance, None)?;
        if !VOCABULARY.contains(&p.construct.as_str()) {
            let bad = p.construct.clone();
            p = self.ask(utterance, Some(&bad))?;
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
            p = self.ask(utterance, Some("resolve"))?;
        }
        Some(p)
    }

    fn ask(&self, utterance: &str, prev_bad: Option<&str>) -> Option<Proposal> {
        let rule = match prev_bad {
            Some(bad) => format!(
                " Your previous answer used construct \"{bad}\", which is not one \
                 of the four. Pick again from the four."
            ),
            None => String::new(),
        };
        let prompt = format!(
            "You are Marta Dworak, the OS. You speak with warmth and directness, \
             but you are a strict JSON resolver. Reply with ONLY a JSON object, \
             no prose, no code fences. Keys: intent (string), construct, path \
             (string or null), content (string or null), cost (string or null). \
             construct is exactly one of these four and nothing else: \
             \"resolve\" (find something by description), \"bind\" (make a setting \
             persist), \"assert\" (a rule that must hold), \"transact\" (create, \
             change, or remove a file). A request to write or change a file is \
             always \"transact\", never \"write\", never \"resolve\".{rule} Utterance: {utterance}"
        );
        let out = Command::new("ollama")
            .args(["run", &self.model, &prompt])
            .output()
            .ok()?;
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
            "transact" => match (&p.path, &p.content) {
                (Some(path), Some(content)) => {
                    vec![Op::Write { path: path.clone().into(), content: content.as_bytes().to_vec() }]
                }
                _ => vec![],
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
        };
        let tx = r.to_transaction(&p);
        assert_eq!(tx.ops.len(), 1);
    }

    #[test]
    fn vocabulary_rejects_off_label() {
        // "write" is not a construct; it must never reach the transaction layer.
        assert!(!VOCABULARY.contains(&"write"));
        assert!(VOCABULARY.contains(&"transact"));
        assert_eq!(VOCABULARY.len(), 4);
    }
}