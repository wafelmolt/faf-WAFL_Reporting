use anyhow::Result;
use std::path::PathBuf;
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
        anyhow::ensure!(!game_id.contains(['/', '\\']) && !file.contains(['/', '\\']), "bad name");
        match std::fs::read(self.0.join(game_id).join(file)) {
            Ok(b) => Ok(Some(String::from_utf8_lossy(&b).into_owned())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}
