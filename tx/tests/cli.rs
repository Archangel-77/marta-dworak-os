use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn bin() -> &'static str { env!("CARGO_BIN_EXE_marta") }

fn tmp(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("marta-cli-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn help_lists_commands() {
    let out = Command::new(bin()).arg("help").output().unwrap();
    assert!(out.status.success());
    let s = String::from_utf8_lossy(&out.stdout);
    for c in ["wizard", "mode", "revert", "log", "upgrade", "uninstall", "why"] {
        assert!(s.contains(c), "help missing {c}");
    }
}

#[test]
fn mode_persists_and_empty_cli_works() {
    let root = tmp("mode");
    let out = Command::new(bin()).env("MARTA_ROOT", &root).args(["mode", "cautious"]).output().unwrap();
    assert!(out.status.success());
    let out2 = Command::new(bin()).env("MARTA_ROOT", &root).arg("mode").output().unwrap();
    let s = String::from_utf8_lossy(&out2.stdout);
    assert!(s.contains("cautious") && s.contains("reduced"), "mode output: {s}");
    for cmd in ["log", "why", "revert"] {
        let o = Command::new(bin()).env("MARTA_ROOT", &root).arg(cmd).output().unwrap();
        assert!(o.status.success(), "marta {cmd} failed");
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn upgrade_keeps_previous_and_uninstall_removes() {
    let root = tmp("upgrade");
    fs::write(root.join("floor.raw"), b"old").unwrap();
    fs::write(root.join("new.raw"), b"new").unwrap();
    let out = Command::new(bin())
        .env("MARTA_ROOT", &root)
        .arg("upgrade")
        .arg(root.join("new.raw"))
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(fs::read(root.join("floor.raw")).unwrap(), b"new");
    assert_eq!(fs::read(root.join("floor.prev.raw")).unwrap(), b"old");
    let out2 = Command::new(bin()).env("MARTA_ROOT", &root).arg("uninstall").output().unwrap();
    assert!(out2.status.success());
    assert!(!root.join("floor.raw").exists());
    assert!(!root.join("floor.prev.raw").exists());
    let _ = fs::remove_dir_all(&root);
}