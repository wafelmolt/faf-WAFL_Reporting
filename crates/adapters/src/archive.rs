use anyhow::{Context, Result};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use std::io::{Read, Write};
use std::path::PathBuf;
use wafl_core::{BRIDGE, GameSource, HW, META, Meta};

/// Keeps a gzip copy of every raw document of a game read through it (`<dir>/<id>/<file>.gz`) and falls back to that
/// copy when the original is gone (FAF purges its logs). Copies are written before the game's Parquet journal file, never
/// overwritten, and `bridge.log` is archived as the slice that covers the game. `hw.json` is read from the archive
/// first: it describes the machine the game was played on, not the one that re-ingests it.
/// Games that only exist in the archive are listed and count as finished, so `watch` re-ingests them when their
/// `games/<id>.parquet` is deleted.
pub struct ArchiveSource<S> {
    pub inner: S,
    pub dir: PathBuf,
}

impl<S> ArchiveSource<S> {
    fn path(&self, id: &str, file: &str) -> Result<PathBuf> {
        let ok = |s: &str| {
            s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        };
        anyhow::ensure!(ok(id) && ok(file) && !file.starts_with('.'), "bad name");
        Ok(self.dir.join(id).join(format!("{file}.gz")))
    }

    fn from_archive(&self, id: &str, file: &str) -> Result<Option<String>> {
        match std::fs::File::open(self.path(id, file)?) {
            Ok(f) => {
                let mut b = Vec::new();
                GzDecoder::new(f).read_to_end(&mut b)?;
                Ok(Some(String::from_utf8_lossy(&b).into_owned()))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn archive(&self, id: &str, file: &str, text: &str) -> Result<()> {
        let p = self.path(id, file)?;
        std::fs::create_dir_all(p.parent().unwrap())?;
        // write aside then rename: a crash never leaves a truncated copy that would pass for the real one
        let tmp = p.with_extension("gz.part");
        let mut z = GzEncoder::new(std::fs::File::create(&tmp)?, Compression::default());
        z.write_all(text.as_bytes())?;
        z.finish()?;
        if p.exists() {
            std::fs::remove_file(&tmp)?;
        } else {
            std::fs::rename(&tmp, &p)?;
        }
        Ok(())
    }

    /// Deletes the archive of the oldest games (ids sort by age), keeping `keep` of them; 0 keeps everything.
    pub fn prune(&self, keep: usize) -> Result<()> {
        if keep == 0 {
            return Ok(());
        }
        let mut ids = self.archived_ids()?;
        ids.sort();
        for id in ids.iter().take(ids.len().saturating_sub(keep)) {
            std::fs::remove_dir_all(self.dir.join(id))?;
        }
        Ok(())
    }

    fn archived_ids(&self) -> Result<Vec<String>> {
        match std::fs::read_dir(&self.dir) {
            Ok(d) => Ok(d
                .filter_map(|e| e.ok()?.file_name().into_string().ok())
                .filter(|n| n.chars().all(|c| c.is_ascii_digit()))
                .collect()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(e.into()),
        }
    }
}

/// The part of the general bridge journal that belongs to game `id`: the launch header (the `=== ... lancement du pont`
/// line and what follows up to the first game marker) then the section from `[pont] === partie : .../game_<id>.log ===`
/// to the next game marker. `None` when the journal has no marker for that game.
/// shortcut: markers and header are matched on the French wording of the bridge, update with it.
pub fn bridge_slice(journal: &str, id: &str) -> Option<String> {
    const MARK: &str = "[pont] === partie :";
    let lines: Vec<&str> = journal.lines().collect();
    let want = format!("game_{id}.log");
    let m = lines
        .iter()
        .position(|l| l.starts_with(MARK) && l.contains(&want))?;
    let launch = lines[..m]
        .iter()
        .rposition(|l| l.starts_with("=== ") && l.contains("lancement du pont"));
    let mut out = String::new();
    if let Some(l) = launch {
        let end = lines[l..]
            .iter()
            .position(|x| x.starts_with(MARK))
            .map_or(m, |p| l + p);
        out += &lines[l..end].join("\n");
        out.push('\n');
    }
    let end = lines[m + 1..]
        .iter()
        .position(|l| l.starts_with(MARK))
        .map_or(lines.len(), |p| m + 1 + p);
    out += &lines[m..end].join("\n");
    out.push('\n');
    Some(out)
}

impl<S: GameSource> GameSource for ArchiveSource<S> {
    fn game_ids(&self) -> Result<Vec<String>> {
        let mut v = self.inner.game_ids()?;
        v.extend(self.archived_ids()?);
        v.sort();
        v.dedup();
        Ok(v)
    }

    fn read(&self, game_id: &str, file: &str) -> Result<Option<String>> {
        if file == META {
            return self.inner.read(game_id, file);
        }
        if file == HW {
            if let Some(t) = self.from_archive(game_id, file)? {
                return Ok(Some(t));
            }
        }
        let Some(t) = self.inner.read(game_id, file)? else {
            if file == BRIDGE {
                return self.from_archive(game_id, "bridge-slice.log");
            }
            if let Some(t) = self.from_archive(game_id, file)? {
                return Ok(Some(t));
            }
            // no per-game journal (bridge run as a service): its lines are the game's slice of the general bridge.log
            if file == format!("bridge_{game_id}.log") {
                return Ok(self
                    .read(game_id, BRIDGE)?
                    .and_then(|t| bridge_slice(&t, game_id)));
            }
            return Ok(None);
        };
        let (name, body) = if file == BRIDGE {
            match bridge_slice(&t, game_id) {
                Some(s) => ("bridge-slice.log", s),
                None => return Ok(Some(t)),
            }
        } else {
            (file, String::new())
        };
        let body = if body.is_empty() { &t } else { &body };
        self.archive(game_id, name, body)
            .with_context(|| format!("archive {game_id}/{name}"))?;
        Ok(Some(t))
    }

    fn idle_secs(&self, game_id: &str) -> Result<Option<u64>> {
        Ok(match self.inner.idle_secs(game_id)? {
            Some(s) => Some(s),
            // original gone: the archive was complete when it was written
            None => self.dir.join(game_id).is_dir().then_some(u64::MAX),
        })
    }

    fn complete_meta(&self, game_id: &str, meta: Meta) -> Result<Meta> {
        self.inner.complete_meta(game_id, meta)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Mem(std::cell::RefCell<std::collections::HashMap<String, String>>);
    impl GameSource for Mem {
        fn game_ids(&self) -> Result<Vec<String>> {
            Ok(vec!["7".into()])
        }
        fn read(&self, _: &str, f: &str) -> Result<Option<String>> {
            Ok(self.0.borrow().get(f).cloned())
        }
        fn idle_secs(&self, _: &str) -> Result<Option<u64>> {
            Ok(self.0.borrow().contains_key("game_7.log").then_some(500))
        }
    }

    const J: &str = "=== t : lancement du pont (x) ===\nhead\n[pont] === partie : /l/game_6.log ===\nsix\n[pont] === partie : /l/game_7.log ===\nseven\nmore\n[pont] === partie : /l/game_8.log ===\neight\n";

    #[test]
    fn slice_keeps_header_and_own_section() {
        let s = bridge_slice(J, "7").unwrap();
        assert_eq!(
            s,
            "=== t : lancement du pont (x) ===\nhead\n[pont] === partie : /l/game_7.log ===\nseven\nmore\n"
        );
        assert!(bridge_slice(J, "9").is_none());
    }

    #[test]
    fn archived_copy_replaces_a_purged_original() {
        let dir = std::env::temp_dir().join(format!("wafl-arch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut m = std::collections::HashMap::new();
        m.insert("game_7.log".to_string(), "log text".to_string());
        m.insert(BRIDGE.to_string(), J.to_string());
        let a = ArchiveSource {
            inner: Mem(m.into()),
            dir: dir.clone(),
        };
        assert_eq!(
            a.read("7", "game_7.log").unwrap().as_deref(),
            Some("log text")
        );
        assert!(a.read("7", BRIDGE).unwrap().unwrap().contains("eight"));
        // the original disappears: log and bridge slice come from the archive
        let gone = ArchiveSource {
            inner: Mem(Default::default()),
            dir: dir.clone(),
        };
        assert_eq!(
            gone.read("7", "game_7.log").unwrap().as_deref(),
            Some("log text")
        );
        let b = gone.read("7", BRIDGE).unwrap().unwrap();
        assert!(b.contains("seven") && !b.contains("eight"));
        // no per-game journal: its lines come from the slice, also once the original is gone
        let per = a.read("7", "bridge_7.log").unwrap().unwrap();
        assert!(per.contains("seven") && !per.contains("eight"));
        let per = gone.read("7", "bridge_7.log").unwrap().unwrap();
        assert!(per.contains("seven") && !per.contains("eight"));
        assert_eq!(gone.idle_secs("7").unwrap(), Some(u64::MAX));
        assert_eq!(gone.game_ids().unwrap(), vec!["7"]);
        gone.prune(1).unwrap();
        assert!(dir.join("7").is_dir());
        std::fs::create_dir_all(dir.join("8")).unwrap();
        gone.prune(1).unwrap();
        assert!(!dir.join("7").exists() && dir.join("8").is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
