//! marta-watchdog — I3 reconciliation at boot and on a timer.
//! Compares the journal's latest post-images with the filesystem and reverts
//! any divergence.

use marta_dworak_tx::journal::PersonJournals;
use marta_dworak_tx::{Outcome, TxLayer};
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let root = env::args()
        .nth(1)
        .map(PathBuf::from)
        .or_else(|| env::var("MARTA_ROOT").ok().map(PathBuf::from))
        .unwrap_or_else(|| "/var/lib/marta".into());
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
    code
}
