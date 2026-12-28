//! marta-mode — the vocabulary tiers, per SPEC §5.
//!
//! "Reduced vocabulary" is a real, named mode, not a degradation: fewer
//! constructs, no speculative transactions, explicit confirmation on anything
//! irreversible. The system announces which mode it is in at boot, because a
//! user who does not know the vocabulary has no way to know what the machine
//! can do.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    /// Full model, full vocabulary. x86-64 with an accelerator.
    Full,
    /// Reduced model, reduced vocabulary. ARM64 below 8GB, RISC-V.
    Reduced,
}

impl Mode {
    /// The constructs legal in this mode.
    pub fn vocabulary(&self) -> &'static [&'static str] {
        match self {
            Mode::Full => &["resolve", "bind", "assert", "transact"],
            Mode::Reduced => &["resolve", "transact"],
        }
    }

    /// Whether speculative transactions are allowed. Reduced mode: no.
    pub fn speculative(&self) -> bool {
        matches!(self, Mode::Full)
    }

    /// Whether an irreversible act needs explicit confirmation.
    pub fn confirm_irreversible(&self) -> bool {
        matches!(self, Mode::Reduced)
    }

    /// The boot announcement. A user who does not know the vocabulary has no
    /// way to know what the machine can do.
    pub fn announce(&self) -> String {
        match self {
            Mode::Full => "marta: full mode — resolve, bind, assert, transact".into(),
            Mode::Reduced => "marta: reduced mode — resolve, transact; irreversible acts confirmed".into(),
        }
    }

    /// Parse a mode tier name. "cautious" and "bold" map to Reduced and Full;
    /// "normal" maps to Full. Unknown falls back to Full.
    pub fn from_tier(tier: &str) -> Mode {
        match tier {
            "cautious" => Mode::Reduced,
            _ => Mode::Full,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_mode_drops_bind_and_assert() {
        assert_eq!(Mode::Reduced.vocabulary(), &["resolve", "transact"]);
        assert_eq!(Mode::Full.vocabulary().len(), 4);
    }

    #[test]
    fn reduced_mode_is_not_speculative() {
        assert!(!Mode::Reduced.speculative());
        assert!(Mode::Full.speculative());
    }

    #[test]
    fn reduced_mode_confirms_irreversible() {
        assert!(Mode::Reduced.confirm_irreversible());
        assert!(!Mode::Full.confirm_irreversible());
    }

    #[test]
    fn announcement_names_the_mode() {
        assert!(Mode::Reduced.announce().contains("reduced"));
        assert!(Mode::Full.announce().contains("full"));
    }
}