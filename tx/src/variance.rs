//! marta-variance — resolution nondeterminism as a feature, per SPEC §6.5.
//!
//! The same utterance may resolve differently twice. The journal records the
//! variance rather than pinning it. I3 (journal outranks system) is what keeps
//! that safe.

use serde::{Deserialize, Serialize};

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
        VarianceRecord { utterance: utterance.into(), constructs: Vec::new(), varied: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_construct_is_not_varied() {
        let r = VarianceRecord::new("u").record("transact").record("transact");
        assert!(!r.varied);
        assert_eq!(r.constructs.len(), 2);
    }

    #[test]
    fn differing_construct_is_varied() {
        let r = VarianceRecord::new("u").record("transact").record("resolve");
        assert!(r.varied);
    }
}