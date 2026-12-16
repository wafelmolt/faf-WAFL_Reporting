//! Memory sampling of the running game (`wafl-reporting fa-mem`): the same `fa-mem-<id>.log` lines as `scripts/fa-mem.sh`.
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

const GIB4: u64 = 1 << 32;

/// One reading of the game process, in MB.
pub struct Sample {
    pub rss_mb: u64,
    pub addr32_mb: u64,
}

/// The `ForgedAlliance.exe` process with the most resident memory (the launcher may start several), and the game id
/// found on its command line (`game_<id>.log`, `/gameid <id>` or `/uid <id>`).
pub struct Game {
    pub pid: u32,
    pub id: Option<String>,
    pub rss_mb: u64,
}

pub fn find_game(sys: &mut System) -> Option<Game> {
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_memory()
            .with_cmd(sysinfo::UpdateKind::OnlyIfNotSet),
    );
    let p = sys
        .processes()
        .values()
        .filter(|p| {
            // prefix: Linux truncates the process name to 15 characters ("ForgedAlliance.")
            p.name()
                .to_string_lossy()
                .to_ascii_lowercase()
                .starts_with("forgedalliance")
        })
        .max_by_key(|p| p.memory())?;
    let args: Vec<String> = p
        .cmd()
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    Some(Game {
        pid: p.pid().as_u32(),
        id: game_id(&args),
        rss_mb: p.memory() >> 20,
    })
}

pub fn game_id(args: &[String]) -> Option<String> {
    let num =
        |s: &str| (!s.is_empty() && s.chars().all(|c| c.is_ascii_digit())).then(|| s.to_string());
    for (i, a) in args.iter().enumerate() {
        if let Some(n) = a
            .rsplit(['/', '\\'])
            .next()
            .and_then(|f| f.strip_prefix("game_")?.strip_suffix(".log"))
        {
            if let Some(n) = num(n) {
                return Some(n);
            }
        }
        if (a == "/gameid" || a == "/uid")
            && let Some(n) = args.get(i + 1).and_then(|n| num(n))
        {
            return Some(n);
        }
    }
    None
}

/// 32-bit address space in use, in MB.
/// Linux (native or Wine): mappings below 4 GiB except `---p`, read from `/proc/<pid>/maps` (same as `fa-mem.sh`).
/// Windows: committed + reserved regions below 4 GiB (`VirtualQueryEx`); reserved-but-unusable space counts, like
/// `---p` mappings do not, so the two OS are comparable in slope, not strictly in value.
pub fn addr32_mb(pid: u32) -> Option<u64> {
    imp::addr32_bytes(pid).map(|b| b >> 20)
}

pub fn maps_addr32_bytes(maps: &str) -> u64 {
    maps.lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            let (s, e) = f.next()?.split_once('-')?;
            let perms = f.next()?;
            let (s, e) = (
                u64::from_str_radix(s, 16).ok()?,
                u64::from_str_radix(e, 16).ok()?,
            );
            (e <= GIB4 && perms != "---p").then_some(e - s)
        })
        .sum()
}

#[cfg(target_os = "linux")]
mod imp {
    pub fn addr32_bytes(pid: u32) -> Option<u64> {
        Some(super::maps_addr32_bytes(
            &std::fs::read_to_string(format!("/proc/{pid}/maps")).ok()?,
        ))
    }
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Memory::{MEM_FREE, MEMORY_BASIC_INFORMATION, VirtualQueryEx};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_INFORMATION};

    pub fn addr32_bytes(pid: u32) -> Option<u64> {
        // SAFETY: plain Win32 calls; the handle is closed before returning and `mbi` is only read after a successful query.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_INFORMATION, 0, pid);
            if h.is_null() {
                return None;
            }
            let (mut addr, mut used) = (0usize, 0u64);
            while (addr as u64) < super::GIB4 {
                let mut mbi: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
                if VirtualQueryEx(h, addr as _, &mut mbi, std::mem::size_of_val(&mbi)) == 0 {
                    break;
                }
                let size = mbi.RegionSize as u64;
                if mbi.State != MEM_FREE {
                    used += size.min(super::GIB4 - addr as u64);
                }
                addr = addr.saturating_add(mbi.RegionSize);
                if size == 0 {
                    break;
                }
            }
            CloseHandle(h);
            Some(used)
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod imp {
    pub fn addr32_bytes(_pid: u32) -> Option<u64> {
        None
    }
}

/// Samples the game once a minute into `<dir>/fa-mem-<game id>.log` (default `~/fa-mem`), until interrupted. One file per
/// game process; without an id on the command line the file is named by the start time.
pub fn run(dir: Option<std::path::PathBuf>) -> anyhow::Result<()> {
    use anyhow::Context;
    use std::io::Write;
    let dir = match dir {
        Some(d) => d,
        None => directories::BaseDirs::new()
            .context("no home directory")?
            .home_dir()
            .join("fa-mem"),
    };
    std::fs::create_dir_all(&dir)?;
    eprintln!("fa-mem: writing to {} (Ctrl+C to stop)", dir.display());
    let (mut sys, mut file, mut last) = (System::new(), None, 0);
    loop {
        match find_game(&mut sys) {
            Some(g) => {
                if g.pid != last {
                    last = g.pid;
                    let name = g.id.unwrap_or_else(|| format!("{}-{}", now_secs(), g.pid));
                    file = Some(dir.join(format!("fa-mem-{name}.log")));
                }
                if let (Some(f), Some(a)) = (&file, addr32_mb(g.pid)) {
                    let t = now_secs() % 86400;
                    let line = format!(
                        "{:02}:{:02}:{:02} rss={}Mo adresses32={a}Mo\n",
                        t / 3600,
                        t / 60 % 60,
                        t % 60,
                        g.rss_mb
                    );
                    let mut f = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(f)?;
                    f.write_all(line.as_bytes())?;
                }
            }
            None => last = 0,
        }
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}

/// Seconds since the epoch; the clock in the log is UTC (std has no local time, ingestion only uses offsets).
fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_from_command_line() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            game_id(&a(&["fa.exe", "/log", "C:\\x\\logs\\game_28273203.log"])).as_deref(),
            Some("28273203")
        );
        assert_eq!(
            game_id(&a(&["fa.exe", "/gameid", "42"])).as_deref(),
            Some("42")
        );
        assert_eq!(game_id(&a(&["fa.exe", "/uid", "x"])), None);
    }

    #[test]
    fn maps_sum_ignores_prot_none_and_high_addresses() {
        let m = "00400000-00500000 r-xp 0 0 0 a\n10000000-20000000 ---p 0 0 0\n7ff000000000-7ff000100000 rw-p 0 0 0\n";
        assert_eq!(maps_addr32_bytes(m), 0x100000);
    }
}
