//! marta-mode — the vocabulary tiers, per SPEC §5.
//!
//! "Reduced vocabulary" is a real, named mode, not a degradation: fewer
//! constructs, no speculative transactions, explicit confirmation on anything
//! irreversible. The system announces which mode it is in at boot, because a
//! user who does not know the vocabulary has no way to know what the machine
//! can do.

use serde::{Deserialize, Serialize};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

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
            Mode::Reduced => {
                "marta: reduced mode — resolve, transact; irreversible acts confirmed".into()
            }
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

    pub fn valid_tier(tier: &str) -> bool {
        matches!(tier, "cautious" | "normal" | "bold")
    }

    /// Hardware floor (SPEC §1.2): an accelerator means Full; a CPU-only
    /// machine runs the reduced model and reduced vocabulary and says so.
    pub fn detect_hardware() -> Mode {
        let accel = Path::new("/dev/nvidia0").exists()
            || Path::new("/dev/kfd").exists()
            || Path::new("/dev/dri/renderD128").exists();
        if accel {
            Mode::Full
        } else {
            Mode::Reduced
        }
    }

    /// Boot mode: an explicit wizard.conf wins; otherwise hardware detection.
    pub fn boot_mode(root: impl AsRef<Path>) -> Mode {
        let root = root.as_ref();
        if root.join("wizard.conf").exists() {
            Mode::from_tier(&Mode::read_tier(root))
        } else {
            Mode::detect_hardware()
        }
    }

    /// The local model used by this mode tier.
    pub fn model_name(&self) -> &'static str {
        match self {
            Mode::Full => "qwen2.5:7b-instruct-q4_K_M",
            Mode::Reduced => "qwen2.5:0.5b",
        }
    }

    /// Read the configured tier from `<root>/wizard.conf` (default normal).
    pub fn read_tier(root: impl AsRef<Path>) -> String {
        fs::read_to_string(root.as_ref().join("wizard.conf"))
            .ok()
            .and_then(|c| {
                c.lines()
                    .find_map(|l| l.strip_prefix("mode=").map(|s| s.trim().to_string()))
            })
            .filter(|t| Self::valid_tier(t))
            .unwrap_or_else(|| "normal".into())
    }

    /// Persist the tier in `<root>/wizard.conf`, preserving other keys.
    pub fn write_tier(root: impl AsRef<Path>, tier: &str) -> Result<(), String> {
        if !Self::valid_tier(tier) {
            return Err(format!("invalid mode tier: {tier}"));
        }
        let root = root.as_ref();
        fs::create_dir_all(root).map_err(|e| e.to_string())?;
        let path = root.join("wizard.conf");
        let old = fs::read_to_string(&path).unwrap_or_default();
        let mut lines: Vec<String> = old
            .lines()
            .filter(|l| !l.starts_with("mode="))
            .map(|l| l.to_string())
            .collect();
        lines.push(format!("mode={tier}"));
        fs::write(&path, lines.join("\n") + "\n").map_err(|e| e.to_string())?;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        Ok(())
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

    #[test]
    fn tier_persists_in_wizard_conf() {
        let root = std::env::temp_dir().join("marta-mode-tier");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("wizard.conf"), "name=Ada\nmode=normal\n").unwrap();
        Mode::write_tier(&root, "cautious").unwrap();
        assert_eq!(Mode::read_tier(&root), "cautious");
        let data = fs::read_to_string(root.join("wizard.conf")).unwrap();
        assert!(data.contains("name=Ada"));
        let _ = fs::remove_dir_all(&root);
    }
}
