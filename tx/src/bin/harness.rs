//! marta-harness — drives the transaction layer with no model present.
//!
//! Purpose: a transaction bug must not be able to hide as a resolver bug.
//! This binary exercises apply / refuse / rollback / journal directly,
//! printing a pass-fail line per case. Exit code 0 iff all pass.

use marta_dworak_tx::{Op, Outcome, Transaction, TxLayer};
use std::fs;
use std::path::PathBuf;

fn root(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("marta-h-{name}"));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn check(name: &str, cond: bool) -> bool {
    println!("{:<44} {}", name, if cond { "PASS" } else { "FAIL" });
    cond
}

fn main() {
    let mut ok = true;

    // 1. Apply a write, see it on disk.
    let r = root("apply");
    let mut txl = TxLayer::new(&r, r.join("j.json"));
    let tx = Transaction::new(
        "write greeting",
        vec!["absent:g.txt".into()],
        vec![Op::Write {
            path: "g.txt".into(),
            content: b"hi".to_vec(),
        }],
        None,
        "harness",
    );
    ok &= check("apply writes file", txl.apply(&tx) == Outcome::Applied);
    ok &= check(
        "file content on disk",
        fs::read_to_string(r.join("g.txt")).unwrap() == "hi",
    );

    // 2. Precondition refusal leaves state untouched.
    let tx2 = Transaction::new(
        "write again",
        vec!["absent:g.txt".into()],
        vec![Op::Write {
            path: "g.txt".into(),
            content: b"bye".to_vec(),
        }],
        None,
        "harness",
    );
    ok &= check(
        "precondition refuses",
        matches!(txl.apply(&tx2), Outcome::Refused { .. }),
    );
    ok &= check(
        "refusal left file intact",
        fs::read_to_string(r.join("g.txt")).unwrap() == "hi",
    );

    // 3. Bad signature refused.
    let mut tx3 = Transaction::new("x", vec![], vec![Op::Mkdir { path: "d".into() }], None, "h");
    tx3.digest = "deadbeef".into();
    ok &= check(
        "bad signature refused",
        matches!(txl.apply(&tx3), Outcome::Refused { .. }),
    );

    // 4. Journal is append-only and persists across reload.
    ok &= check("journal has 3 entries", txl.list().len() == 3);
    drop(txl);
    let txl2 = TxLayer::new(&r, r.join("j.json")).load();
    ok &= check("journal survives reload", txl2.list().len() == 3);

    // 5. Mkdir round-trips.
    let r2 = root("round");
    let mut txl3 = TxLayer::new(&r2, r2.join("j.json"));
    let mk = Transaction::new(
        "mk",
        vec![],
        vec![Op::Mkdir { path: "sub".into() }],
        None,
        "h",
    );
    ok &= check("mkdir applies", txl3.apply(&mk) == Outcome::Applied);
    ok &= check("dir exists", r2.join("sub").is_dir());

    // 6. Unsafe paths are refused and never touch the filesystem.
    let r3 = root("safe");
    let escape = r3.parent().unwrap().join("marta-h-escape.txt");
    let _ = fs::remove_file(&escape);
    let mut txl4 = TxLayer::new(&r3, r3.join("j.json"));
    let parent = Transaction::new(
        "escape",
        vec![],
        vec![Op::Write {
            path: "../marta-h-escape.txt".into(),
            content: b"x".to_vec(),
        }],
        None,
        "h",
    );
    ok &= check(
        "parent-dir path refused",
        matches!(txl4.apply(&parent), Outcome::Refused { .. }),
    );
    ok &= check("escape path left absent", !escape.exists());
    let abs = Transaction::new(
        "abs",
        vec![],
        vec![Op::Write {
            path: "/tmp/marta-h-abs-escape.txt".into(),
            content: b"x".to_vec(),
        }],
        None,
        "h",
    );
    ok &= check(
        "absolute path refused",
        matches!(txl4.apply(&abs), Outcome::Refused { .. }),
    );
    ok &= check(
        "absolute escape left absent",
        !std::path::Path::new("/tmp/marta-h-abs-escape.txt").exists(),
    );

    // 7. Revert restores pre-images (overwrite and remove).
    let r4 = root("revert");
    fs::write(r4.join("old.txt"), b"before").unwrap();
    let mut txl5 = TxLayer::new(&r4, r4.join("j.json"));
    let overwrite = Transaction::new(
        "overwrite",
        vec![],
        vec![Op::Write {
            path: "old.txt".into(),
            content: b"after".to_vec(),
        }],
        None,
        "h",
    );
    ok &= check(
        "overwrite applies",
        txl5.apply(&overwrite) == Outcome::Applied,
    );
    ok &= check("revert applies", txl5.revert_last() == Outcome::Applied);
    ok &= check(
        "revert restores old content",
        fs::read_to_string(r4.join("old.txt")).unwrap() == "before",
    );

    println!("\n{}", if ok { "ALL PASS" } else { "FAILURES" });
    std::process::exit(if ok { 0 } else { 1 });
}
