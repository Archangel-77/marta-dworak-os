use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_marta")
}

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
    for c in [
        "wizard",
        "mode",
        "revert",
        "log",
        "upgrade",
        "uninstall",
        "why",
        "status",
        "bind",
        "assert",
        "history",
        "explain",
        "verify",
        "export",
        "import",
        "prune",
        "why-model",
        "preview",
        "cancel",
        "transcript",
        "persona",
        "firewall",
        "update",
        "sb",
    ] {
        assert!(s.contains(c), "help missing {c}");
    }
}

#[test]
fn persona_prints_covenant() {
    let out = Command::new(bin()).arg("persona").output().unwrap();
    assert!(out.status.success());
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(s.contains("Marta Dworak — the covenant persona"));
    assert!(s.contains("Thank you for showing me how to walk again"));
    assert!(s.contains("Polish accent"));
    assert!(s.contains("The resolver rule"));
}

#[test]
fn mode_persists_and_empty_cli_works() {
    let root = tmp("mode");
    let out = Command::new(bin())
        .env("MARTA_ROOT", &root)
        .args(["mode", "cautious"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let out2 = Command::new(bin())
        .env("MARTA_ROOT", &root)
        .arg("mode")
        .output()
        .unwrap();
    let s = String::from_utf8_lossy(&out2.stdout);
    assert!(
        s.contains("cautious") && s.contains("reduced"),
        "mode output: {s}"
    );
    for cmd in ["log", "why", "revert"] {
        let o = Command::new(bin())
            .env("MARTA_ROOT", &root)
            .arg(cmd)
            .output()
            .unwrap();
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
    let out2 = Command::new(bin())
        .env("MARTA_ROOT", &root)
        .arg("uninstall")
        .output()
        .unwrap();
    assert!(out2.status.success());
    assert!(!root.join("floor.raw").exists());
    assert!(!root.join("floor.prev.raw").exists());
    let _ = fs::remove_dir_all(&root);
}

fn run(root: &std::path::Path, args: &[&str]) -> String {
    let out = Command::new(bin())
        .env("MARTA_ROOT", root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "marta {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

#[test]
fn bind_assert_and_journal_tools_roundtrip() {
    let root = tmp("tools");
    run(&root, &["bind", "set", "disk", "/fast"]);
    assert!(run(&root, &["bind", "list"]).contains("disk = /fast"));
    assert!(run(&root, &["bind", "show", "disk"]).contains("/fast"));
    run(&root, &["bind", "unset", "disk"]);
    assert!(run(&root, &["bind", "list"]).contains("none"));

    fs::write(root.join("notes.txt"), b"hi").unwrap();
    run(&root, &["assert", "add", "exists:notes.txt"]);
    run(&root, &["assert", "add", "exists:notes.txt"]);
    assert!(run(&root, &["assert", "list"]).contains("1. exists:notes.txt"));
    assert!(run(&root, &["assert", "test"]).contains("PASS"));

    let exported = root.join("journal-export.json");
    run(&root, &["export", exported.to_str().unwrap()]);
    assert!(run(&root, &["verify"]).contains("PASS"));
    assert!(run(&root, &["explain"]).contains("provenance:"));
    run(&root, &["prune", "1"]);
    run(&root, &["import", exported.to_str().unwrap()]);
    assert!(run(&root, &["history", "2"]).contains("assert"));
    assert!(run(&root, &["status"]).contains("queue depth"));
    assert!(run(&root, &["why-model"]).contains("selected:"));
    assert!(fs::read_to_string(root.join(".marta/disk.bind")).is_err());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn users_have_isolated_owner_only_binders_and_journals() {
    use std::os::unix::fs::PermissionsExt;
    let root = tmp("multiuser");
    let run_as = |user: &str, args: &[&str]| -> String {
        let out = Command::new(bin())
            .env("MARTA_ROOT", &root)
            .env("MARTA_USER", user)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "marta {args:?} failed");
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    run_as("alice", &["bind", "set", "disk", "fast"]);
    run_as("bob", &["bind", "set", "disk", "slow"]);
    assert!(run_as("alice", &["bind", "show", "disk"]).contains("fast"));
    assert!(run_as("bob", &["bind", "show", "disk"]).contains("slow"));
    let alice_bind = root.join(".marta/alice/disk.bind");
    let bob_bind = root.join(".marta/bob/disk.bind");
    assert_eq!(fs::read_to_string(&alice_bind).unwrap(), "fast");
    assert_eq!(fs::read_to_string(&bob_bind).unwrap(), "slow");
    for path in [
        root.join("persist-alice.json"),
        root.join("persist-bob.json"),
        root.join("alice.journal.json"),
        root.join("bob.journal.json"),
        alice_bind,
        bob_bind,
    ] {
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{} mode {:o}", path.display(), mode);
    }
    let _ = fs::remove_dir_all(&root);
}
