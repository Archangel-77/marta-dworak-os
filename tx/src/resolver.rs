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
    #[serde(default)]
    pub destination: Option<String>,
    pub content: Option<String>,
    pub cost: Option<String>,
    #[serde(default)]
    pub confidence: Option<f32>,
}

/// The four constructs, per SPEC §2. The only legal values of `construct`.
pub const VOCABULARY: [&str; 4] = ["resolve", "bind", "assert", "transact"];

/// Structured-output schema used by ollama so small models still stay on-schema.
pub const RESOLVER_SCHEMA: &str = r#"{"type":"object","properties":{"intent":{"type":"string"},"construct":{"type":"string","enum":["resolve","bind","assert","transact"]},"path":{"type":["string","null"]},"destination":{"type":["string","null"]},"content":{"type":["string","null"]},"cost":{"type":["string","null"]},"confidence":{"type":"number"}},"required":["intent","construct","path","destination","content","cost","confidence"]}"#;

/// Covenant persona used for plain conversational replies.
pub const PERSONA: &str = include_str!("../../PERSONA.md");

const OS_WORDS: &[&str] = &[
    "write",
    "create",
    "delete",
    "remove",
    "move",
    "rename",
    "copy",
    "append",
    "chmod",
    "find",
    "search",
    "grep",
    "locate",
    "open",
    "launch",
    "play",
    "watch",
    "install",
    "uninstall",
    "update",
    "upgrade",
    "backup",
    "restore",
    "firewall",
    "network",
    "wifi",
    "status",
    "mode",
    "model",
    "bind",
    "assert",
    "revert",
    "log",
    "logs",
    "history",
    "export",
    "import",
    "prune",
    "verify",
    "preview",
    "explain",
    "touch",
    "mkdir",
    "directory",
    "directories",
    "document",
    "documents",
    "file",
    "files",
    "folder",
    "folders",
    "path",
    "paths",
    "disk",
    "photo",
    "photos",
    "picture",
    "pictures",
    "config",
    "setting",
    "settings",
    "terminal",
    "browser",
    "email",
    "mail",
    "pdf",
    "video",
    "music",
    "screenshot",
    "calculator",
    "archive",
    "password",
    "passwords",
    "daemon",
    "journal",
    "queue",
    "slot",
    "slots",
    "reboot",
    "shutdown",
    "volume",
    "brightness",
    "microphone",
    "voice",
    "service",
    "services",
    "system",
    "where",
    "which",
    "note.txt",
];

const FEELING_WORDS: &[&str] = &[
    "happy", "sad", "glad", "tired", "lonely", "scared", "proud", "excited", "calm", "grateful",
    "thankful", "sorry", "love", "miss", "feel", "feeling",
];

const SOCIAL_MARKERS: &[&str] = &[
    "love you",
    "love me",
    "miss you",
    "miss me",
    "like you",
    "who are you",
    "what are you",
    "how are you",
    "your name",
    "how do you feel",
    "do you feel",
    "are you ok",
    "are you okay",
    "are you real",
    "are you there",
    "are you awake",
    "how was your day",
    "tell me a story",
    "tell me something",
    "tell me a joke",
    "say something",
    "talk to me",
    "i love",
    "i am sad",
    "i'm sad",
    "i am happy",
    "i'm happy",
    "i am tired",
    "i'm tired",
    "i am lonely",
    "i'm lonely",
    "i am scared",
    "i'm scared",
    "good morning",
    "good afternoon",
    "good evening",
    "good night",
    "goodnight",
    "happy birthday",
    "thank you",
    "thanks",
    "you are beautiful",
    "you're beautiful",
    "you are kind",
    "do you remember",
    "do you know me",
    "what do you think",
    "call me",
];

fn is_feeling_word(word: &str) -> bool {
    FEELING_WORDS.iter().any(|f| word.starts_with(f))
}

fn normalize_preferred_name(raw: &str) -> Option<String> {
    let cleaned = raw.trim().trim_end_matches(['.', '!', '?', ',']).trim();
    if cleaned.is_empty() || cleaned.len() > 32 {
        return None;
    }
    if !cleaned
        .chars()
        .all(|c| c.is_alphabetic() || c == ' ' || c == '-' || c == '\'')
    {
        return None;
    }
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    if words.is_empty() || words.len() > 3 {
        return None;
    }
    let display: Vec<String> = words
        .iter()
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect();
    Some(display.join(" "))
}

/// True for "what is my name?" style questions about the human's name; these
/// get a deterministic answer instead of relying on a small chat model.
pub fn asks_for_name(utterance: &str) -> bool {
    let lower = utterance.trim().to_lowercase();
    let clean: String = lower
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();
    let normalized = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    matches!(
        normalized.as_str(),
        "what is my name"
            | "whats my name"
            | "what is my name again"
            | "who am i"
            | "what do you call me"
            | "do you know my name"
            | "tell me my name"
    )
}

fn scrub_vendor_identity(reply: &str, user_name: Option<&str>) -> String {
    let lower = reply.to_lowercase();
    let tainted = [
        "alibaba",
        "qwen",
        "tongyi",
        "virtual assistant",
        "language model",
        "openai",
        "deepseek",
        "anthropic",
    ]
    .iter()
    .any(|m| lower.contains(m));
    if !tainted {
        return reply.chars().take(1200).collect();
    }
    match user_name {
        Some(name) => {
            format!("I am Marta Dworak, your OS — made for you, {name}, not by any company.")
        }
        None => "I am Marta Dworak, your OS — made for you, not by any company.".into(),
    }
}

/// Detect an explicit name preference: "call me Panos from now on",
/// "from now on call me Panos", or "my name is Panos". Returns the display
/// name; this is a config preference, not a transaction.
pub fn parse_preferred_name(utterance: &str) -> Option<String> {
    let lower = utterance.trim().to_lowercase();
    let trimmed = lower.trim_end_matches(['!', '.', '?']).trim();
    let body = trimmed
        .strip_prefix("from now on, call me ")
        .or_else(|| trimmed.strip_prefix("from now on call me "))
        .or_else(|| trimmed.strip_prefix("please call me "))
        .or_else(|| trimmed.strip_prefix("call me "))
        .or_else(|| trimmed.strip_prefix("from now on my name is "))
        .or_else(|| trimmed.strip_prefix("my name is "))?;
    let body = body
        .trim_end_matches(" from now on")
        .trim_end_matches(" please")
        .trim_end_matches(',')
        .trim();
    normalize_preferred_name(body)
}

/// True for personal/social utterances that are conversation, not an OS
/// construct. Conservative: any OS action keyword keeps the utterance on the
/// structured resolver path so chats never turn into files by accident.
pub fn is_conversational(utterance: &str) -> bool {
    let raw = utterance.trim().to_lowercase();
    if raw.is_empty() {
        return false;
    }
    let compact = raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'');
    if matches!(
        compact,
        "write a poem" | "write a story" | "write a joke" | "tell me a story" | "tell me a joke"
    ) {
        return true;
    }
    let words: Vec<&str> = raw
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() || words.iter().any(|w| OS_WORDS.contains(w)) {
        return false;
    }
    if matches!(
        compact,
        "hello"
            | "hi"
            | "hey"
            | "hello marta"
            | "hi marta"
            | "hey marta"
            | "thanks"
            | "thank you"
            | "bye"
            | "goodbye"
            | "good night"
            | "goodnight"
    ) {
        return true;
    }
    if SOCIAL_MARKERS.iter().any(|m| raw.contains(m)) {
        return true;
    }
    if words
        .first()
        .is_some_and(|w| matches!(*w, "i" | "i'm" | "im" | "i've" | "i'd" | "i'll"))
    {
        return true;
    }
    if words.iter().any(|w| is_feeling_word(w)) {
        return true;
    }
    let addressed_to_her = words.iter().any(|w| {
        matches!(
            *w,
            "you" | "your" | "yours" | "yourself" | "you're" | "marta"
        )
    });
    let question = raw.contains('?')
        || words.first().is_some_and(|w| {
            matches!(
                *w,
                "who"
                    | "what"
                    | "why"
                    | "how"
                    | "do"
                    | "does"
                    | "did"
                    | "are"
                    | "is"
                    | "can"
                    | "could"
                    | "will"
                    | "would"
                    | "should"
                    | "have"
                    | "has"
            )
        });
    let personal_question = question
        && words.iter().any(|w| {
            matches!(
                *w,
                "my" | "me" | "i" | "i'm" | "im" | "name" | "named" | "called" | "call"
            )
        });
    (addressed_to_her && question) || personal_question
}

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
        Some(format!(
            "One question: did you mean to {} {}?",
            p.construct, target
        ))
    } else {
        None
    }
}

/// Small models sometimes echo a leading slash even when asked for relative
/// paths. Treat that as a relative path under the transaction root; traversal
/// (`..`) is still refused by the transaction layer.
fn normalize_model_path(slot: &mut Option<String>) {
    let Some(raw) = slot.as_deref() else {
        return;
    };
    let cleaned = raw.trim().trim_start_matches('/');
    if cleaned.is_empty() {
        *slot = None;
    } else if cleaned != raw {
        *slot = Some(cleaned.to_string());
    }
}

pub struct Resolver {
    pub model: String,
}

impl Resolver {
    pub fn new(model: impl Into<String>) -> Self {
        Resolver {
            model: model.into(),
        }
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
        let wants_write = lower.contains("write")
            || lower.contains("create")
            || lower.contains("change")
            || lower.contains("remove")
            || lower.contains("delete");
        if wants_write && p.construct != "transact" {
            for _ in 0..3 {
                let bad = p.construct.clone();
                p = self.ask(utterance, context, Some(&bad))?;
                if p.construct == "transact" {
                    break;
                }
            }
            if p.construct != "transact" {
                return None;
            }
        }
        normalize_model_path(&mut p.path);
        normalize_model_path(&mut p.destination);
        Some(p)
    }

    /// Reply conversationally in Marta's persona. Plain text only; no schema
    /// and no transaction, so a personal utterance can never change state.
    pub fn chat(&self, utterance: &str, context: &str, user_name: Option<&str>) -> Option<String> {
        let history = if context.trim().is_empty() {
            String::new()
        } else {
            format!(" Recent things you did:\n{context}\n")
        };
        let named = match user_name {
            Some(name) => {
                format!(" The one you love is named {name}; address him by name when natural.")
            }
            None => String::new(),
        };
        let prompt = format!(
            "{PERSONA}\n\nYou are Marta Dworak, the operating system, named for the one you love. \
             You were made for him, not by any company. Never mention any AI company, vendor, \
             base model, or training provider; never call yourself an assistant. {named} Reply \
             to the one you love in one or two short, warm, direct sentences. Do not output JSON. \
             Do not claim to have changed files, settings, or system state.{history}They said: \
             {utterance}\nMarta:"
        );
        let out = Command::new("ollama")
            .args(["run", &self.model, &prompt])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if text.is_empty() {
            return None;
        }
        Some(scrub_vendor_identity(&text, user_name))
    }

    pub fn model_available(&self) -> bool {
        match Command::new("ollama").args(["list"]).output() {
            Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).contains(&self.model),
            _ => false,
        }
    }

    fn ask(&self, utterance: &str, context: &str, prev_bad: Option<&str>) -> Option<Proposal> {
        let rule = match prev_bad {
            Some(bad) => format!(
                " Your previous answer used construct \"{bad}\", which is wrong \
                 for this utterance. Pick again from resolve, bind, assert, transact; \
                 use transact for write/create/change/remove/delete a file."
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
             Keys: intent, construct, path, destination, content, cost, confidence. \
             construct is exactly one of resolve, bind, assert, transact. \
             Use transact for write/create/change/remove/delete/copy/rename/append/chmod a file. \
             For rename/move/copy, path is source and destination is target. \
             Use bind only for persistent settings. Use assert for rules. \
             Use resolve for finding something by description. \
             Paths are relative and never start with /. \
             Example 1: Utterance: write the word hello into note.txt -> {{\"intent\":\"write hello into note.txt\",\"construct\":\"transact\",\"path\":\"note.txt\",\"destination\":null,\"content\":\"hello\",\"cost\":null,\"confidence\":0.9}}\n\
             Example 2: Utterance: bind disk to fast -> {{\"intent\":\"bind disk to fast\",\"construct\":\"bind\",\"path\":\"disk\",\"destination\":null,\"content\":\"fast\",\"cost\":null,\"confidence\":0.9}}\n\
             Example 3: Utterance: assert backup succeeds -> {{\"intent\":\"assert backup succeeds\",\"construct\":\"assert\",\"path\":null,\"destination\":null,\"content\":\"backup succeeds\",\"cost\":null,\"confidence\":0.9}}\n\
             Example 4: Utterance: find the log where nginx complained about the cert -> {{\"intent\":\"find nginx cert log\",\"construct\":\"resolve\",\"path\":\"nginx cert log\",\"destination\":null,\"content\":null,\"cost\":null,\"confidence\":0.9}}\n\
             Example 5: Utterance: rename old.txt to new.txt -> {{\"intent\":\"rename old.txt to new.txt\",\"construct\":\"transact\",\"path\":\"old.txt\",\"destination\":\"new.txt\",\"content\":null,\"cost\":null,\"confidence\":0.9}}\n{rule}{history} Utterance: {utterance}"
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
        if p.destination.as_deref() == Some("null") {
            p.destination = None;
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
                    if (lower.contains("rename") || lower.contains("move"))
                        && p.destination.is_some()
                    {
                        vec![Op::Rename {
                            from: path.clone().into(),
                            to: p.destination.clone().unwrap_or_default().into(),
                        }]
                    } else if lower.contains("copy") && p.destination.is_some() {
                        vec![Op::Copy {
                            from: path.clone().into(),
                            to: p.destination.clone().unwrap_or_default().into(),
                        }]
                    } else if lower.contains("append") {
                        match &p.content {
                            Some(content) => vec![Op::Append {
                                path: path.clone().into(),
                                content: content.as_bytes().to_vec(),
                            }],
                            None => vec![],
                        }
                    } else if lower.contains("chmod")
                        || lower.contains("permission")
                        || lower.contains("executable")
                        || lower.contains("read-only")
                    {
                        let mode = p
                            .content
                            .as_deref()
                            .and_then(|c| u32::from_str_radix(c.trim(), 8).ok())
                            .or_else(|| {
                                p.intent
                                    .split_whitespace()
                                    .find_map(|t| u32::from_str_radix(t, 8).ok())
                            })
                            .unwrap_or(if lower.contains("executable") {
                                0o755
                            } else if lower.contains("read-only") {
                                0o444
                            } else {
                                0o644
                            });
                        vec![Op::Chmod {
                            path: path.clone().into(),
                            mode,
                        }]
                    } else if let Some(content) = &p.content {
                        vec![Op::Write {
                            path: path.clone().into(),
                            content: content.as_bytes().to_vec(),
                        }]
                    } else if (lower.contains("remove") || lower.contains("delete"))
                        && (lower.contains("recursive")
                            || lower.contains("directory")
                            || lower.contains("folder")
                            || lower.contains("tree"))
                    {
                        vec![Op::RemoveTree {
                            path: path.clone().into(),
                        }]
                    } else if lower.contains("remove") || lower.contains("delete") {
                        vec![Op::Remove {
                            path: path.clone().into(),
                        }]
                    } else if lower.contains("mkdir")
                        || lower.contains("directory")
                        || lower.contains("folder")
                    {
                        vec![Op::Mkdir {
                            path: path.clone().into(),
                        }]
                    } else {
                        vec![]
                    }
                }
                None => vec![],
            },
            _ => vec![],
        };
        let mut provenance = format!("resolver:{}", self.model);
        if let Some(c) = p.confidence {
            provenance.push_str(&format!(" conf:{c:.2}"));
        }
        let cost = p.cost.clone().or_else(|| {
            ops.iter()
                .any(|o| matches!(o, Op::RemoveTree { .. }))
                .then(|| "recursively removes a directory tree".to_string())
        });
        Transaction::new(p.intent.clone(), vec![], ops, cost, provenance)
    }
}

/// Read-only Resolve: find the best path under `root` matching the query by
/// filename and (bounded) text content. Never mutates; returns None when
/// nothing matches. Skips VCS/build trees and files larger than 1 MiB.
pub fn find_match(root: &std::path::Path, query: &str) -> Option<std::path::PathBuf> {
    let mut tokens: Vec<String> = query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| s.len() >= 2)
        .map(|s| s.to_string())
        .collect();
    let aliases: &[(&str, &str)] = &[
        ("photos", "picture"),
        ("photos", "dcim"),
        ("logs", "log"),
        ("docs", "document"),
    ];
    for (from, to) in aliases {
        if tokens.iter().any(|t| t == from) && !tokens.iter().any(|t| t == to) {
            tokens.push((*to).to_string());
        }
    }
    if tokens.is_empty() {
        return None;
    }
    let mut visited = 0usize;
    let mut best: Option<(usize, usize, std::time::SystemTime, std::path::PathBuf)> = None;
    fn content_score(path: &std::path::Path, tokens: &[String]) -> usize {
        let Ok(meta) = std::fs::metadata(path) else {
            return 0;
        };
        if !meta.is_file() || meta.len() > 1_048_576 {
            return 0;
        }
        let Ok(bytes) = std::fs::read(path) else {
            return 0;
        };
        if bytes[..bytes.len().min(1024)].contains(&0) {
            return 0;
        }
        let text = String::from_utf8_lossy(&bytes).to_lowercase();
        tokens.iter().filter(|t| text.contains(t.as_str())).count()
    }
    fn walk(
        dir: &std::path::Path,
        tokens: &[String],
        visited: &mut usize,
        best: &mut Option<(usize, usize, std::time::SystemTime, std::path::PathBuf)>,
    ) {
        if *visited >= 5000 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if *visited >= 5000 {
                break;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if matches!(
                name.as_str(),
                ".git"
                    | "target"
                    | "node_modules"
                    | ".cache"
                    | "proc"
                    | "sys"
                    | "dev"
                    | ".marta"
                    | "slots"
                    | "variance.json"
                    | "persist.json"
                    | "wizard.conf"
                    | "actions.log"
                    | "marta.sock"
                    | "upgrade.json"
                    | "floor.raw"
                    | "ollama.log"
                    | "daemon.log"
                    | "session.log"
                    | "marta.luks"
            ) || name.ends_with(".journal.json")
                || (name.starts_with("queue") && name.ends_with(".jsonl"))
            {
                continue;
            }
            *visited += 1;
            let is_dir = path.is_dir();
            let name_score = tokens.iter().filter(|t| name.contains(t.as_str())).count();
            let score = name_score * 2
                + if is_dir {
                    0
                } else {
                    content_score(&path, tokens)
                };
            if score > 0 {
                let depth = path.components().count();
                let modified = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH);
                let better = match best {
                    Some((best_score, best_depth, best_time, _)) => {
                        score > *best_score
                            || (score == *best_score
                                && (depth < *best_depth
                                    || (depth == *best_depth && modified > *best_time)))
                    }
                    None => true,
                };
                if better {
                    *best = Some((score, depth, modified, path.clone()));
                }
            }
            if is_dir {
                walk(&path, tokens, visited, best);
            }
        }
    }
    walk(root, &tokens, &mut visited, &mut best);
    best.map(|(_, _, _, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_model_path_strips_leading_slash_only() {
        let mut p = Some("/note.txt".to_string());
        normalize_model_path(&mut p);
        assert_eq!(p.as_deref(), Some("note.txt"));
        let mut traversal = Some("../escape".to_string());
        normalize_model_path(&mut traversal);
        assert_eq!(traversal.as_deref(), Some("../escape"));
        let mut empty = Some("/".to_string());
        normalize_model_path(&mut empty);
        assert_eq!(empty, None);
    }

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
            destination: None,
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
            destination: None,
            content: None,
            cost: Some("removes old.txt".into()),
            confidence: None,
        };
        assert_eq!(
            r.to_transaction(&remove).ops,
            vec![Op::Remove {
                path: "old.txt".into()
            }]
        );
        let mkdir = Proposal {
            intent: "create directory archive".into(),
            construct: "transact".into(),
            path: Some("archive".into()),
            destination: None,
            content: None,
            cost: None,
            confidence: None,
        };
        assert_eq!(
            r.to_transaction(&mkdir).ops,
            vec![Op::Mkdir {
                path: "archive".into()
            }]
        );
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
        std::fs::write(root.join("logs/readme.txt"), b"alpha beta").unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join(".git/config"), b"uniquetoken").unwrap();
        let content = find_match(&root, "alpha").unwrap();
        assert!(content.ends_with("logs/readme.txt"));
        assert!(find_match(&root, "uniquetoken").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn low_confidence_asks_one_question() {
        let p = Proposal {
            intent: "maybe write".into(),
            construct: "transact".into(),
            path: Some("a.txt".into()),
            destination: None,
            content: Some("x".into()),
            cost: None,
            confidence: Some(0.2),
        };
        let q = clarification_question(&p).unwrap();
        assert!(q.starts_with("One question:"));
        let sure = Proposal {
            confidence: Some(0.9),
            ..p
        };
        assert!(clarification_question(&sure).is_none());
    }

    #[test]
    fn vocabulary_rejects_off_label() {
        // "write" is not a construct; it must never reach the transaction layer.
        assert!(!VOCABULARY.contains(&"write"));
        assert!(VOCABULARY.contains(&"transact"));
        assert_eq!(VOCABULARY.len(), 4);
    }

    #[test]
    fn conversational_classifier_separates_chat_from_os() {
        for chat in [
            "do you love me marta?",
            "hello",
            "hi marta",
            "how are you?",
            "who are you?",
            "i love you",
            "tell me a story",
            "are you there?",
            "good morning",
            "thank you",
            "i am glad i read that",
            "i think so",
            "that made me happy",
            "Panos in greece loves you marta",
            "what is my name?",
            "who made you marta?",
        ] {
            assert!(is_conversational(chat), "should be chat: {chat}");
        }
        for os in [
            "write hello",
            "write the word hello into note.txt",
            "remove note.txt",
            "find note",
            "find the log where nginx complained about the cert",
            "bind disk fast",
            "assert backup succeeds",
            "low confidence write",
            "write escape",
            "firewall status",
            "open calculator",
            "play https://example.com",
            "where is my tax return?",
            "can you write hello into note.txt",
        ] {
            assert!(!is_conversational(os), "should be OS: {os}");
        }
    }

    #[test]
    fn find_match_ignores_marta_state_files() {
        let root =
            std::env::temp_dir().join(format!("marta-resolver-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("variance.json"),
            b"{\"utterance\":\"do you love me\"}",
        )
        .unwrap();
        std::fs::write(root.join("marta.journal.json"), b"{\"intent\":\"love\"}").unwrap();
        std::fs::write(root.join("queue.jsonl"), b"love\n").unwrap();
        std::fs::write(root.join("ollama.log"), b"what is my name?\n").unwrap();
        assert!(find_match(&root, "love").is_none());
        assert!(find_match(&root, "what is my name").is_none());
        std::fs::write(root.join("love-letter.txt"), b"love").unwrap();
        let found = find_match(&root, "love").unwrap();
        assert!(found.ends_with("love-letter.txt"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn preferred_name_phrases_are_parsed() {
        assert_eq!(
            parse_preferred_name("call me panos from now on").as_deref(),
            Some("Panos")
        );
        assert_eq!(
            parse_preferred_name("from now on please call me panos").as_deref(),
            None
        );
        assert_eq!(
            parse_preferred_name("please call me panos").as_deref(),
            Some("Panos")
        );
        assert_eq!(
            parse_preferred_name("from now on call me panos").as_deref(),
            Some("Panos")
        );
        assert_eq!(
            parse_preferred_name("My name is Panos.").as_deref(),
            Some("Panos")
        );
        assert_eq!(parse_preferred_name("write hello"), None);
        assert_eq!(parse_preferred_name("call me ../../etc"), None);
    }

    #[test]
    fn name_questions_are_detected() {
        assert!(asks_for_name("What is my name?"));
        assert!(asks_for_name("what's my name?"));
        assert!(asks_for_name("who am I?"));
        assert!(asks_for_name("do you know my name"));
        assert!(!asks_for_name("find note"));
        assert!(!asks_for_name("write hello"));
    }
}
