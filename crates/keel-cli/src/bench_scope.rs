//! Put the entire benchmark, including the cold build, outside the terminal's
//! scope. The small parent stays outside so it can report a killed benchmark.
use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

use keel_core::{Code, Diagnostic};

use crate::Coded;

const MARKER: &str = "KEEL_BENCH_SCOPE";
const MIB: u64 = 1024 * 1024;

fn bounded() -> bool {
    let Ok(groups) = fs::read_to_string("/proc/self/cgroup") else {
        return false;
    };
    let Some(group) = groups.lines().find_map(|l| l.strip_prefix("0::/")) else {
        return false;
    };
    let dir = Path::new("/sys/fs/cgroup").join(group);
    let read = |file: &str| {
        fs::read_to_string(dir.join(file))
            .ok()?
            .trim()
            .parse::<u64>()
            .ok()
    };
    read("memory.high").is_some_and(|n| n <= 3072 * MIB)
        && read("memory.max").is_some_and(|n| n <= 5120 * MIB)
        && read("memory.swap.max").is_some_and(|n| n <= 256 * MIB)
        && read("memory.oom.group") == Some(1)
}

/// None means proceed here. Nested benchmarks (including CLI tests in the
/// warm-up) must stay inside the original budget rather than get a new one.
pub fn enter(args: &[String]) -> Result<Option<ExitCode>, Diagnostic> {
    if std::env::var_os(MARKER).is_some() {
        if !bounded() {
            return Err(Diagnostic::new(
                Code::BENCH_SCOPE,
                "benchmark memory limits not active; check cgroup v2 memory controls",
            ));
        }
        return Ok(None);
    }
    // Containers and non-systemd hosts have no systemd user scopes.
    if !Path::new("/run/systemd/system").exists() {
        return Ok(None);
    }
    let exe = std::env::current_exe().code(Code::BENCH_SCOPE)?;
    let child = Command::new("systemd-run")
        .args([
            "--user",
            "--scope",
            "--quiet",
            "-p",
            "MemoryHigh=3G",
            "-p",
            "MemoryMax=5G",
            "-p",
            "MemorySwapMax=256M",
            "-p",
            "CPUQuota=150%",
            "-p",
            "OOMPolicy=kill",
        ])
        .arg(exe)
        .args(args)
        .env(MARKER, "1")
        .stdin(Stdio::inherit())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| Diagnostic::new(Code::BENCH_SCOPE, format!("systemd-run: {e}")))?;
    // Preserve the CLI's single JSON line and the original diagnostic status.
    if let Some(status) = child.status.code()
        && !child.stdout.is_empty()
    {
        print!("{}", String::from_utf8_lossy(&child.stdout));
        return Ok(Some(ExitCode::from(status as u8)));
    }
    Err(Diagnostic::new(
        Code::BENCH_SCOPE,
        format!(
            "benchmark scope stopped without a report ({}); check systemd --user and the OOM journal",
            child.status
        ),
    ))
}
