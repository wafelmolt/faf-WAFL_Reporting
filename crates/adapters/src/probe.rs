use sysinfo::System;
use wafl_core::{Host, HostProbe};

pub struct SysProbe;

impl HostProbe for SysProbe {
    fn probe(&self) -> Host {
        let mut s = System::new();
        s.refresh_cpu_list(sysinfo::CpuRefreshKind::nothing());
        s.refresh_memory();
        Host {
            host_pc: System::host_name().unwrap_or_else(|| "unknown".into()),
            os: format!(
                "{} {}",
                System::name().unwrap_or_default(),
                System::os_version().unwrap_or_default()
            ),
            cpu: s
                .cpus()
                .first()
                .map(|c| c.brand().trim().to_string())
                .unwrap_or_default(),
            cores: s.cpus().len() as u32,
            ram_mb: s.total_memory() / 1024 / 1024,
            gpu: gpu(),
            ram_speed_mhz: ram_speed(),
        }
    }
}

/// shortcut: Linux only (PCI ids from sysfs, no names), Windows reports "unknown"; upgrade with WMI/DXGI when needed.
fn gpu() -> String {
    let Ok(dir) = std::fs::read_dir("/sys/class/drm") else {
        return "unknown".into();
    };
    let mut v: Vec<String> = dir
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .matches(|c: char| c == '-')
                .count()
                == 0
        })
        .filter_map(|e| std::fs::read_to_string(e.path().join("device/uevent")).ok())
        .filter_map(|u| {
            let f = |k: &str| u.lines().find_map(|l| l.strip_prefix(k)).map(str::to_owned);
            Some(format!("{} {}", f("DRIVER=")?, f("PCI_ID=")?))
        })
        .collect();
    v.sort();
    v.dedup();
    if v.is_empty() {
        "unknown".into()
    } else {
        v.join("; ")
    }
}

/// Best effort: Windows via CIM, Linux via `dmidecode` (needs root). `None` otherwise.
fn ram_speed() -> Option<u32> {
    let (prog, args): (&str, &[&str]) = if cfg!(windows) {
        (
            "powershell",
            &[
                "-NoProfile",
                "-Command",
                "(Get-CimInstance Win32_PhysicalMemory | Select-Object -First 1).ConfiguredClockSpeed",
            ],
        )
    } else {
        ("dmidecode", &["-t", "memory"])
    };
    let out = std::process::Command::new(prog).args(args).output().ok()?;
    let t = String::from_utf8_lossy(&out.stdout);
    if cfg!(windows) {
        return t.trim().parse().ok();
    }
    t.lines()
        .filter_map(|l| {
            l.trim()
                .strip_prefix("Configured Memory Speed:")
                .or_else(|| l.trim().strip_prefix("Configured Clock Speed:"))
        })
        .find_map(|v| v.split_whitespace().next()?.parse().ok())
}
