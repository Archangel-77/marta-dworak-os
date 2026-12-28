//! marta-variance — resolution nondeterminism as a feature, per SPEC §6.5.
//!
//! The same utterance may resolve differently twice. The journal records the
//! variance rather than pinning it. I3 (journal outranks system) is what keeps
//! that safe.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

/// A record of how one utterance resolved, and whether it varied.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VarianceRecord {
    pub utterance: String,
    /// The construct chosen on each resolution, in order.
    pub constructs: Vec<String>,
    /// True if any two resolutions disagreed.
    pub varied: bool,
}

impl VarianceRecord {
    /// Record a resolution. Returns the updated record.
    pub fn record(mut self, construct: impl Into<String>) -> Self {
        self.constructs.push(construct.into());
        self.varied = self.constructs.windows(2).any(|w| w[0] != w[1]);
        self
    }

    pub fn new(utterance: impl Into<String>) -> Self {
        VarianceRecord {
            utterance: utterance.into(),
            constructs: Vec::new(),
            varied: false,
        }
    }
}

/// Persistent per-utterance variance across resolutions.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct VarianceLog {
    pub records: Vec<VarianceRecord>,
}

impl VarianceLog {
    pub fn load(path: impl AsRef<Path>) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|d| serde_json::from_str(&d).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: impl AsRef<Path>) {
        if let Some(parent) = path.as_ref().parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(j) = serde_json::to_string(self) {
            let path = path.as_ref();
            let _ = fs::write(path, j);
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        }
    }

    /// Record a resolution and return whether this utterance has varied.
    pub fn record(&mut self, utterance: &str, construct: &str) -> bool {
        let mut rec = self
            .records
            .iter()
            .find(|r| r.utterance == utterance)
            .cloned()
            .unwrap_or_else(|| VarianceRecord::new(utterance));
        rec = rec.record(construct);
        let varied = rec.varied;
        self.records.retain(|r| r.utterance != utterance);
        self.records.push(rec);
        varied
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_construct_is_not_varied() {
        let r = VarianceRecord::new("u")
            .record("transact")
            .record("transact");
        assert!(!r.varied);
        assert_eq!(r.constructs.len(), 2);
    }

    #[test]
    fn differing_construct_is_varied() {
        let r = VarianceRecord::new("u")
            .record("transact")
            .record("resolve");
        assert!(r.varied);
    }

    #[test]
    fn variance_log_persists_across_runs() {
        let path = std::env::temp_dir().join("marta-variance-log.json");
        let _ = fs::remove_file(&path);
        let mut log = VarianceLog::load(&path);
        assert!(!log.record("u", "transact"));
        log.save(&path);
        let mut log2 = VarianceLog::load(&path);
        assert!(log2.record("u", "resolve"));
        let _ = fs::remove_file(&path);
    }
}
