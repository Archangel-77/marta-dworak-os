//! A/B versioned floor-image stash with pending-upgrade health gating.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpgradeState {
    #[serde(default)]
    pub active: Option<String>,
    #[serde(default)]
    pub pending: Option<String>,
    #[serde(default)]
    pub previous: Option<String>,
    #[serde(default)]
    pub pending_boot_id: Option<String>,
    #[serde(default)]
    pub pending_since: Option<u64>,
    #[serde(default)]
    pub grace_secs: Option<u64>,
    #[serde(default)]
    pub status: String,
}

pub fn state_path(root: &Path) -> PathBuf {
    root.join("upgrade.json")
}

pub fn slots_dir(root: &Path) -> PathBuf {
    root.join("slots")
}

pub fn load_state(root: &Path) -> Option<UpgradeState> {
    fs::read_to_string(state_path(root))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

pub fn save_state(root: &Path, state: &UpgradeState) -> Result<(), String> {
    let _ = fs::create_dir_all(root);
    let tmp = state_path(root).with_extension("json.tmp");
    let data = serde_json::to_string_pretty(state).map_err(|e| e.to_string())?;
    fs::write(&tmp, data).map_err(|e| e.to_string())?;
    fs::rename(&tmp, state_path(root)).map_err(|e| e.to_string())
}

pub fn boot_id() -> String {
    fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .unwrap_or_else(|_| "unknown".into())
        .trim()
        .to_string()
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn other_slot(slot: &str) -> String {
    if slot == "b" {
        "a".into()
    } else {
        "b".into()
    }
}

/// Stage `src` into the inactive slot and make it the active floor image.
/// The previous slot stays available until health confirms the new one.
pub fn stage_upgrade(root: &Path, src: &Path, grace_secs: u64) -> Result<String, String> {
    if !src.is_file() {
        return Err(format!("image missing: {}", src.display()));
    }
    let slots = slots_dir(root);
    fs::create_dir_all(&slots).map_err(|e| e.to_string())?;
    let prev_state = load_state(root).unwrap_or_default();
    let active = prev_state.active.clone().unwrap_or_else(|| "a".into());
    let next = other_slot(&active);
    let cur = root.join("floor.raw");
    if cur.is_file() {
        fs::copy(&cur, slots.join(format!("slot-{active}.raw"))).map_err(|e| e.to_string())?;
        fs::copy(&cur, root.join("floor.prev.raw")).map_err(|e| e.to_string())?;
    }
    let new_slot = slots.join(format!("slot-{next}.raw"));
    fs::copy(src, &new_slot).map_err(|e| e.to_string())?;
    fs::copy(src, &cur).map_err(|e| e.to_string())?;
    let state = UpgradeState {
        active: Some(active.clone()),
        pending: Some(next.clone()),
        previous: Some(active.clone()),
        pending_boot_id: Some(boot_id()),
        pending_since: Some(now_secs()),
        grace_secs: Some(grace_secs),
        status: "pending".into(),
    };
    save_state(root, &state)?;
    Ok(format!(
        "upgrade staged: slot {next} pending (previous slot {active}); health must confirm within {grace_secs}s after reboot"
    ))
}

/// Confirm a pending slot once we have actually booted into a different boot.
pub fn confirm_health(root: &Path, current_boot: &str) -> Option<String> {
    let mut state = load_state(root)?;
    let pending = state.pending.clone()?;
    if state.pending_boot_id.as_deref() == Some(current_boot) {
        return None;
    }
    state.active = Some(pending.clone());
    state.previous = None;
    state.pending = None;
    state.status = "confirmed".into();
    save_state(root, &state).ok()?;
    Some(format!("upgrade confirmed on slot {pending}"))
}

/// Automatic rollback: pending slot that was booted but not confirmed in time.
pub fn rollback_if_needed(root: &Path, now: u64, current_boot: &str) -> Option<String> {
    let mut state = load_state(root)?;
    let pending = state.pending.clone()?;
    if state.pending_boot_id.as_deref() == Some(current_boot) {
        return None;
    }
    let due = state.pending_since.unwrap_or(0) + state.grace_secs.unwrap_or(120);
    if now < due {
        return None;
    }
    let previous = state
        .previous
        .clone()
        .unwrap_or_else(|| other_slot(&pending));
    let prev_slot = slots_dir(root).join(format!("slot-{previous}.raw"));
    let prev_source = if prev_slot.is_file() {
        prev_slot
    } else {
        root.join("floor.prev.raw")
    };
    if !prev_source.is_file() {
        return None;
    }
    let pending_slot = slots_dir(root).join(format!("slot-{pending}.raw"));
    let _ = fs::copy(&prev_source, root.join("floor.raw"));
    if pending_slot.is_file() {
        let _ = fs::copy(&pending_slot, root.join("floor.prev.raw"));
    }
    state.active = Some(previous.clone());
    state.pending = None;
    state.status = "rolled_back".into();
    save_state(root, &state).ok()?;
    Some(format!(
        "upgrade rolled back: pending slot {pending} missed health window; active slot restored to {previous}"
    ))
}

/// Manual rollback of a pending or confirmed upgrade.
pub fn manual_rollback(root: &Path) -> Result<String, String> {
    let mut state = load_state(root).ok_or("no upgrade state to roll back")?;
    let active = state.active.clone().unwrap_or_else(|| "a".into());
    let current_slot_name = state.pending.clone().unwrap_or_else(|| active.clone());
    let previous = state
        .previous
        .clone()
        .unwrap_or_else(|| other_slot(&current_slot_name));
    let prev_slot = slots_dir(root).join(format!("slot-{previous}.raw"));
    let source = if prev_slot.is_file() {
        prev_slot
    } else {
        root.join("floor.prev.raw")
    };
    if !source.is_file() {
        return Err("previous slot image is missing".into());
    }
    let current_slot = slots_dir(root).join(format!("slot-{current_slot_name}.raw"));
    if root.join("floor.raw").is_file() {
        let _ = fs::copy(root.join("floor.raw"), &current_slot);
    }
    fs::copy(&source, root.join("floor.raw")).map_err(|e| e.to_string())?;
    if current_slot.is_file() {
        let _ = fs::copy(&current_slot, root.join("floor.prev.raw"));
    }
    state.active = Some(previous.clone());
    state.pending = None;
    state.status = "rolled_back".into();
    save_state(root, &state)?;
    Ok(format!("rolled back active floor image to slot {previous}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("marta-slots-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn failed_slot_rolls_back_after_grace_and_confirm_keeps_new() {
        let root = tmp("roll");
        fs::write(root.join("floor.raw"), b"old").unwrap();
        fs::write(root.join("new.raw"), b"new").unwrap();
        let msg = stage_upgrade(&root, &root.join("new.raw"), 5).unwrap();
        assert!(msg.contains("slot b pending"));
        assert_eq!(fs::read(root.join("floor.raw")).unwrap(), b"new");
        assert_eq!(fs::read(root.join("floor.prev.raw")).unwrap(), b"old");
        // Same boot id: watchdog must not roll back before the reboot.
        assert!(rollback_if_needed(&root, u64::MAX, &boot_id()).is_none());
        // Different boot before deadline: still waiting.
        assert!(rollback_if_needed(&root, 1, "old-boot").is_none());
        // Different boot after deadline: automatic rollback to slot a.
        let msg = rollback_if_needed(&root, u64::MAX, "old-boot").unwrap();
        assert!(msg.contains("rolled back"));
        assert_eq!(fs::read(root.join("floor.raw")).unwrap(), b"old");
        let _ = fs::remove_dir_all(&root);

        let root = tmp("confirm");
        fs::write(root.join("floor.raw"), b"old").unwrap();
        fs::write(root.join("new.raw"), b"new").unwrap();
        stage_upgrade(&root, &root.join("new.raw"), 60).unwrap();
        assert!(confirm_health(&root, &boot_id()).is_none());
        let msg = confirm_health(&root, "old-boot").unwrap();
        assert!(msg.contains("confirmed"));
        assert_eq!(load_state(&root).unwrap().status, "confirmed");
        assert_eq!(fs::read(root.join("floor.raw")).unwrap(), b"new");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn manual_rollback_restores_previous() {
        let root = tmp("manual");
        fs::write(root.join("floor.raw"), b"old").unwrap();
        fs::write(root.join("new.raw"), b"new").unwrap();
        stage_upgrade(&root, &root.join("new.raw"), 60).unwrap();
        manual_rollback(&root).unwrap();
        assert_eq!(fs::read(root.join("floor.raw")).unwrap(), b"old");
        let _ = fs::remove_dir_all(&root);
    }
}
