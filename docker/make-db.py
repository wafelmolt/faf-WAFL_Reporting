#!/usr/bin/env python3
"""Build wafl.duckdb: one view per Parquet table of the output folder (no data copied).
Usage: make-db.py OUT_DIR [DB_PATH]   (needs `pip install duckdb`)
Views hold absolute paths: compose mounts OUT_DIR at the same path inside the container.
"""
import pathlib
import sys

import duckdb

out = pathlib.Path(sys.argv[1]).resolve()
db = pathlib.Path(sys.argv[2] if len(sys.argv) > 2 else "wafl.duckdb")
con = duckdb.connect(str(db))
for t in sorted(p for p in out.iterdir() if p.is_dir()):
    pattern = f"{t}/*/*.parquet" if next(t.glob("*/*.parquet"), None) else f"{t}/*.parquet"
    con.execute(f"CREATE OR REPLACE VIEW \"{t.name}\" AS SELECT * FROM "
                f"read_parquet('{pattern}', hive_partitioning=true, union_by_name=true)")
    print("view", t.name)
# memory per game with its dimensions
con.execute("""CREATE OR REPLACE VIEW mem_by_game AS
  SELECT m.*, g.player, g.host_pc, g.exclude_reason IS NOT NULL AS excluded
  FROM mem_samples m JOIN games g ON g.game_id = CAST(m.game_id AS VARCHAR)""")
