//! marta-doctor — on-device validation report for bare-metal checks.

use marta_dworak_tx::journal::PersonJournals;
use marta_dworak_tx::mode::Mode;
use marta_dworak_tx::resolver::{effective_mode, Resolver};
use marta_dworak_tx::TxLayer;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

struct Report {
    pass: usize,
    warn: usize,
    fail: usize,
}

impl Report {
    fn pass(&mut self, label: &str, detail: &str) {
        println!("PASS  {label}: {detail}");
        self.pass += 1;
    }
    fn warn(&mut self, label: &str, detail: &str) {
        println!("WARN  {label}: {detail}");
        self.warn += 1;
    }
    fn fail(&mut self, label: &str, detail: &str) {
        println!("FAIL  {label}: {detail}");
        self.fail += 1;
    }
}

fn read_trim(path: &str) -> String {
    fs::read_to_string(path)
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn main() -> ExitCode {
    let root = env::args()
        .nth(1)
        .map(PathBuf::from)
        .or_else(|| env::var("MARTA_ROOT").ok().map(PathBuf::from))
        .unwrap_or_else(|| "/var/lib/marta".into());
    let mut r = Report {
        pass: 0,
        warn: 0,
        fail: 0,
    };

    println!("== Marta Dworak doctor ==");
    let os = read_trim("/etc/os-release")
        .lines()
        .find(|l| l.starts_with("PRETTY_NAME="))
        .map(|l| {
            l.trim_start_matches("PRETTY_NAME=")
                .trim_matches('"')
                .to_string()
        })
        .unwrap_or_else(|| "unknown".into());
    r.pass("os", &os);

    let efi = Path::new("/sys/firmware/efi").exists();
    r.pass(
        "firmware",
        if efi { "UEFI boot" } else { "BIOS/legacy boot" },
    );
    println!("INFO  cmdline: {}", read_trim("/proc/cmdline"));
    if efi {
        let sb = fs::read_dir("/sys/firmware/efi/efivars")
            .ok()
            .and_then(|rd| {
                rd.flatten()
                    .find(|e| e.file_name().to_string_lossy().starts_with("SecureBoot-"))
            })
            .and_then(|e| fs::read(e.path()).ok())
            .and_then(|b| b.last().copied());
        match sb {
            Some(1) => r.warn(
                "secure-boot",
                "Secure Boot is ON; this unsigned GRUB needs it disabled or MOK/shim signing",
            ),
            Some(0) => r.pass(
                "secure-boot",
                "Secure Boot is off (expected for unsigned GRUB)",
            ),
            _ => println!("INFO  secure-boot: state unavailable"),
        }
    } else {
        println!("INFO  secure-boot: legacy BIOS boot (Secure Boot not applicable)");
    }

    for bin in ["marta", "marta-daemon", "marta-watchdog", "ollama"] {
        let p = format!("/usr/local/bin/{bin}");
        if Path::new(&p).exists() {
            r.pass("binary", &p);
        } else {
            r.warn("binary", &format!("{p} missing"));
        }
    }

    if Command::new("systemctl").arg("--version").output().is_ok() {
        for svc in [
            "marta-daemon.service",
            "ollama.service",
            "marta-watchdog.timer",
            "marta-health.service",
            "serial-getty@ttyS0.service",
        ] {
            match Command::new("systemctl").args(["is-active", svc]).output() {
                Ok(o) => {
                    let state = String::from_utf8_lossy(&o.stdout).trim().to_string();
                    if state == "active" {
                        r.pass("service", &format!("{svc} active"));
                    } else {
                        r.fail("service", &format!("{svc} is {state}"));
                    }
                }
                Err(e) => r.warn("service", &format!("cannot query {svc}: {e}")),
            }
        }
        let ui_active = ["sddm.service", "marta-gui.service", "marta-console.service"]
            .iter()
            .any(|svc| {
                Command::new("systemctl")
                    .args(["is-active", svc])
                    .output()
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "active")
                    .unwrap_or(false)
            });
        if ui_active {
            r.pass(
                "service",
                "display/UI active (sddm, or tty fallback marta-gui/marta-console)",
            );
        } else {
            r.fail(
                "service",
                "none of sddm.service, marta-gui.service or marta-console.service is active",
            );
        }
    } else {
        r.warn("service", "systemctl not available");
    }

    let requested = Mode::boot_mode(&root);
    let (effective, _) = effective_mode(&root);
    r.pass(
        "mode",
        &format!("requested={requested:?} effective={effective:?}"),
    );
    if requested == Mode::Full && effective == Mode::Reduced {
        r.warn(
            "model",
            "full model not local; reduced model fallback is active",
        );
    }
    if Resolver::new(Mode::Reduced.model_name()).model_available() {
        r.pass(
            "model",
            &format!("{} available", Mode::Reduced.model_name()),
        );
    } else {
        r.warn("model", &format!("{} missing", Mode::Reduced.model_name()));
    }
    if Resolver::new(Mode::Full.model_name()).model_available() {
        r.pass("model", &format!("{} available", Mode::Full.model_name()));
    } else {
        println!(
            "INFO  model: {} not installed (optional: marta model full)",
            Mode::Full.model_name()
        );
    }
    if Resolver::new(effective.model_name()).model_available() {
        r.pass("model-active", effective.model_name());
    } else {
        r.fail(
            "model-active",
            &format!("{} unavailable; intents will queue", effective.model_name()),
        );
    }

    let jp = PersonJournals::default_path(&root);
    if jp.exists() {
        let txl = TxLayer::new(&root, &jp).load();
        if let Some(w) = txl.journal_warning() {
            r.warn("journal", w);
        }
        let issues = txl.journal_issues();
        if issues.is_empty() {
            r.pass(
                "journal",
                &format!("{} entries, system agrees", txl.list().len()),
            );
        } else {
            r.fail(
                "journal",
                &format!("{} divergence(s): {}", issues.len(), issues.join("; ")),
            );
        }
    } else {
        r.pass("journal", "no transactions yet");
    }

    let cpu = read_trim("/proc/cpuinfo")
        .lines()
        .find(|l| l.starts_with("model name"))
        .and_then(|l| l.split_once(':'))
        .map(|(_, v)| v.trim().to_string())
        .unwrap_or_else(|| "unknown CPU".into());
    let mem_kb = read_trim("/proc/meminfo")
        .lines()
        .find(|l| l.starts_with("MemTotal:"))
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    println!("INFO  cpu: {cpu}");
    println!("INFO  memory: {} MiB", mem_kb / 1024);
    let accel = Path::new("/dev/nvidia0").exists()
        || Path::new("/dev/kfd").exists()
        || Path::new("/dev/dri/renderD128").exists();
    println!(
        "INFO  accelerator detected: {}",
        if accel {
            "yes"
        } else {
            "no (reduced model tier)"
        }
    );
    if Path::new("/usr/local/lib/ollama/vulkan/libggml-vulkan.so").exists() {
        r.pass("gpu-runner", "ollama Vulkan backend present");
    } else {
        r.warn("gpu-runner", "ollama Vulkan backend missing");
    }
    let cuda_dir = Path::new("/usr/local/lib/ollama/cuda_v12").exists()
        || Path::new("/usr/local/lib/ollama/cuda_v13").exists();
    if cuda_dir {
        r.pass("gpu-runner", "ollama CUDA backend present");
    } else {
        println!("INFO  gpu-runner: CUDA backend not bundled (optional MARTA_CUDA=cuda_v12 build)");
    }
    let mut icds = Vec::new();
    if let Ok(rd) = fs::read_dir("/usr/share/vulkan/icd.d") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.ends_with(".json") {
                icds.push(name);
            }
        }
    }
    icds.sort();
    if icds.is_empty() {
        r.warn("vulkan", "no Vulkan ICD found (CPU-only)");
    } else {
        r.pass("vulkan", &format!("ICD: {}", icds.join(", ")));
    }
    let tpm = Path::new("/dev/tpmrm0").exists() || Path::new("/dev/tpm0").exists();
    if tpm {
        r.pass("tpm", "TPM 2.0 device present");
    } else {
        println!("INFO  tpm: no TPM device (optional; TPM-bound state encryption unavailable)");
    }
    let luks = Path::new("/var/lib/marta.luks");
    if luks.exists() {
        let crypttab = read_trim("/etc/crypttab");
        if crypttab.contains("marta-state") {
            r.pass(
                "tpm-luks",
                "encrypted state volume configured (marta-state)",
            );
        } else {
            r.warn(
                "tpm-luks",
                "marta-state LUKS exists but /etc/crypttab has no marta-state entry",
            );
        }
    } else {
        println!("INFO  tpm-luks: encrypted state not configured (run: marta tpm encrypt)");
    }
    let root_crypttab = read_trim("/etc/crypttab");
    if root_crypttab.contains("marta-root") {
        if Path::new("/boot/marta-root.luks").exists()
            || Path::new("/dev/mapper/marta-root").exists()
        {
            r.pass("root-luks", "encrypted root configured (marta-root)");
        } else {
            r.warn(
                "root-luks",
                "marta-root crypttab entry present but detached header/mapping missing",
            );
        }
    } else if Path::new("/boot/marta-root.luks").exists() {
        r.warn(
            "root-luks",
            "detached header present but /etc/crypttab has no marta-root entry",
        );
    } else {
        println!("INFO  root-luks: root filesystem not encrypted");
    }
    let mut disks = Vec::new();
    if let Ok(rd) = fs::read_dir("/sys/block") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("loop")
                || name.starts_with("ram")
                || name.starts_with("zram")
                || name.starts_with("sr")
            {
                continue;
            }
            disks.push(name);
        }
    }
    disks.sort();
    r.pass("disks", &disks.join(", "));

    println!(
        "== result: {} pass, {} warn, {} fail ==",
        r.pass, r.warn, r.fail
    );
    if r.fail == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
