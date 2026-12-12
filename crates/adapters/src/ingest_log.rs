use anyhow::Result;
use std::path::PathBuf;
use wafl_core::{Game, IngestLog};

/// `ingest_log` table of a DuckDB file owned by the ingester alone (DuckDB allows a single writer,
/// so it is not the file Grafana reads). Opened per call to release the lock between passes.
pub struct DuckLog(pub PathBuf);

impl DuckLog {
    fn open(&self) -> Result<duckdb::Connection> {
        let c = duckdb::Connection::open(&self.0)?;
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS ingest_log (game_id VARCHAR PRIMARY KEY, \
             ingested_at TIMESTAMP DEFAULT current_timestamp, duration_game_s UINTEGER)",
        )?;
        Ok(c)
    }
}

impl IngestLog for DuckLog {
    fn is_done(&self, id: &str) -> Result<bool> {
        let n: i64 = self.open()?.query_row("SELECT count(*) FROM ingest_log WHERE game_id = ?", [id], |r| r.get(0))?;
        Ok(n > 0)
    }

    fn mark(&self, g: &Game) -> Result<()> {
        self.open()?.execute(
            "INSERT OR REPLACE INTO ingest_log (game_id, duration_game_s) VALUES (?, ?)",
            duckdb::params![g.game_id, g.duration_game_s],
        )?;
        Ok(())
    }
}
