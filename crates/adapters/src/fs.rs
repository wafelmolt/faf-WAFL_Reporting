use anyhow::Result;
use std::path::PathBuf;
use std::time::SystemTime;
use wafl_core::GameSource;

pub struct FsSource(pub PathBuf);

impl GameSource for FsSource {
    fn game_ids(&self) -> Result<Vec<String>> {
        let mut v: Vec<String> = std::fs::read_dir(&self.0)?
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        v.sort();
        Ok(v)
    }

    fn read(&self, game_id: &str, file: &str) -> Result<Option<String>> {
        // game_id comes from a directory listing or the CLI: refuse path separators.
        anyhow::ensure!(
            !game_id.contains(['/', '\\']) && !file.contains(['/', '\\']),
            "bad name"
        );
        match std::fs::read(self.0.join(game_id).join(file)) {
            Ok(b) => Ok(Some(String::from_utf8_lossy(&b).into_owned())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn idle_secs(&self, game_id: &str) -> Result<Option<u64>> {
        idle(std::fs::read_dir(self.0.join(game_id))?.filter_map(|e| Some(e.ok()?.path())))
    }
}

/// Seconds since the most recent modification among `paths`.
pub(crate) fn idle(paths: impl Iterator<Item = PathBuf>) -> Result<Option<u64>> {
    let newest = paths
        .filter_map(|p| std::fs::metadata(p).ok()?.modified().ok())
        .max();
    Ok(newest.map(|t| {
        SystemTime::now()
            .duration_since(t)
            .map_or(0, |d| d.as_secs())
    }))
}

/// Raw folders instead of one folder per game: `game_<id>.log`, `fa-mem-<id>.log` and `audit-<id>.xml`
/// each live in their own (read-only) directory; `hw.json` is one file for the whole machine.
pub struct LayoutSource {
    pub game_logs: PathBuf,
    pub memlogs: Option<PathBuf>,
    pub audits: Option<PathBuf>,
    pub hw_json: Option<PathBuf>,
    /// The general bridge journal (`bridge.log`, many games: the audit plugin cuts the right section); the per-game
    /// `bridge_<id>.log` files are read from the same folder.
    pub bridge_log: Option<PathBuf>,
}

impl LayoutSource {
    fn path(&self, id: &str, file: &str) -> Option<PathBuf> {
        match file {
            wafl_core::MEMLOG => self
                .memlogs
                .as_ref()
                .map(|d| d.join(format!("fa-mem-{id}.log"))),
            wafl_core::HW => self.hw_json.clone(),
            wafl_core::BRIDGE => self.bridge_log.clone(),
            // per-game bridge journal, next to `bridge.log`
            f if f.starts_with("bridge_") => self.bridge_log.as_ref().map(|b| b.with_file_name(f)),
            f if f.starts_with("game_") => Some(self.game_logs.join(f)),
            f if f.starts_with("audit-") => self.audits.as_ref().map(|d| d.join(f)),
            _ => None, // meta.json: not available in this layout
        }
    }
}

impl GameSource for LayoutSource {
    fn game_ids(&self) -> Result<Vec<String>> {
        let mut v: Vec<String> = std::fs::read_dir(&self.game_logs)?
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter_map(|n| {
                n.strip_prefix("game_")?
                    .strip_suffix(".log")
                    .map(str::to_owned)
            })
            .filter(|i| i.chars().all(|c| c.is_ascii_digit()))
            .collect();
        v.sort();
        Ok(v)
    }

    fn read(&self, game_id: &str, file: &str) -> Result<Option<String>> {
        anyhow::ensure!(
            game_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-'),
            "bad game id"
        );
        let Some(p) = self.path(game_id, file) else {
            return Ok(None);
        };
        match std::fs::read(&p) {
            Ok(b) => Ok(Some(String::from_utf8_lossy(&b).into_owned())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(anyhow::Error::new(e).context(format!("read {}", p.display()))),
        }
    }

    /// Only the game log counts: the memlog and audit of a finished game may be written after it.
    fn idle_secs(&self, id: &str) -> Result<Option<u64>> {
        idle(std::iter::once(
            self.game_logs.join(format!("game_{id}.log")),
        ))
    }
}

/// Wraps a source so that games without a `meta.json` in the (often read-only) input get one in a writable `meta_dir`
/// (`<meta_dir>/<id>.json`). Priority: the source's own `meta.json`, then `<meta_dir>/<id>.json`. A file that exists is
/// never overwritten (hand-written ones stay), `exclude_reason` is never generated, `player` comes from the config.
pub struct MetaSource<S> {
    pub inner: S,
    pub meta_dir: PathBuf,
    pub player: Option<String>,
}

impl<S> MetaSource<S> {
    fn file(&self, id: &str) -> Result<PathBuf> {
        anyhow::ensure!(
            id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
            "bad game id"
        );
        Ok(self.meta_dir.join(format!("{id}.json")))
    }
}

impl<S: GameSource> GameSource for MetaSource<S> {
    fn game_ids(&self) -> Result<Vec<String>> {
        self.inner.game_ids()
    }

    fn read(&self, game_id: &str, file: &str) -> Result<Option<String>> {
        if file == wafl_core::META {
            if let Some(t) = self.inner.read(game_id, file)? {
                return Ok(Some(t));
            }
            return match std::fs::read(self.file(game_id)?) {
                Ok(b) => Ok(Some(String::from_utf8_lossy(&b).into_owned())),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e.into()),
            };
        }
        self.inner.read(game_id, file)
    }

    fn idle_secs(&self, game_id: &str) -> Result<Option<u64>> {
        self.inner.idle_secs(game_id)
    }

    fn complete_meta(&self, game_id: &str, mut meta: wafl_core::Meta) -> Result<wafl_core::Meta> {
        meta.player = meta.player.or_else(|| self.player.clone());
        let p = self.file(game_id)?;
        std::fs::create_dir_all(&self.meta_dir)?;
        // create_new: a file written meanwhile (by hand) wins
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&p)
        {
            Ok(mut f) => {
                use std::io::Write;
                f.write_all(serde_json::to_string_pretty(&meta)?.as_bytes())?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                return Err(anyhow::Error::new(e).context(format!("write {}", p.display())));
            }
        }
        Ok(meta)
    }
}
