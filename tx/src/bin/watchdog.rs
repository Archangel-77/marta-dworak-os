//! marta-watchdog — I3 reconciliation at boot and on a timer.
//! Compares the journal's latest post-images with the filesystem and reverts
//! any divergence.

use marta_dworak_tx::journal::PersonJournals;
use marta_dworak_tx::{Outcome, TxLayer};
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let health = args.iter().any(|a| a == "--health");
    let positional: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let root = positional
        .first()
        .map(|s| PathBuf::from(s.as_str()))
        .or_else(|| env::var("MARTA_ROOT").ok().map(PathBuf::from))
        .unwrap_or_else(|| "/var/lib/marta".into());
    let marker = positional
        .get(1)
        .map(|s| PathBuf::from(s.as_str()))
        .unwrap_or_else(|| PathBuf::from("/run/marta-healthy"));
    let _ = std::fs::create_dir_all(&root);

    let pj = PersonJournals::new(&root);
    let mut persons = pj.persons();
    if persons.is_empty() {
        persons.push(PersonJournals::default_person(&root));
    }
    let mut code = ExitCode::SUCCESS;
    for person in persons {
        let path = pj.path_for(&person);
        if !path.exists() {
            continue;
        }
        let mut txl = TxLayer::new(&root, &path).load();
        if let Some(w) = txl.journal_warning() {
            eprintln!("watchdog[{person}]: {w}");
        }
        let issues = txl.journal_issues();
        if issues.is_empty() {
            println!("watchdog[{person}]: journal and system agree");
            continue;
        }
        for issue in &issues {
            eprintln!("watchdog[{person}]: {issue}");
        }
        match txl.reconcile() {
            Outcome::Applied => {
                println!(
                    "watchdog[{person}]: reconciled {} divergence(s)",
                    issues.len()
                );
            }
            Outcome::Refused { reason } => {
                eprintln!("watchdog[{person}]: reconcile refused: {reason}");
                code = ExitCode::FAILURE;
            }
            Outcome::RolledBack { reason } => {
                eprintln!("watchdog[{person}]: reconcile rolled back: {reason}");
                code = ExitCode::FAILURE;
            }
        }
    }
    if let Some(msg) = marta_dworak_tx::slots::rollback_if_needed(
        &root,
        marta_dworak_tx::slots::now_secs(),
        &marta_dworak_tx::slots::boot_id(),
    ) {
        println!("upgrade: {msg}");
    }
    if health {
        // marta-daemon is Type=simple: it is "started" just before binding
        // /run/marta.sock, so give it a short bounded window to come online.
        let mut online = false;
        for _ in 0..50 {
            if marta_dworak_tx::ipc::daemon_online(&root) {
                online = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if code == ExitCode::SUCCESS && online {
            if let Some(msg) =
                marta_dworak_tx::slots::confirm_health(&root, &marta_dworak_tx::slots::boot_id())
            {
                println!("upgrade: {msg}");
            }
            let _ = std::fs::write(&marker, format!("healthy pid={}\n", std::process::id()));
            println!("health: declared healthy ({})", marker.display());
        } else {
            let _ = std::fs::remove_file(&marker);
            eprintln!("health: not declared (daemon_online={online})");
            code = ExitCode::FAILURE;
        }
    }
    code
}
