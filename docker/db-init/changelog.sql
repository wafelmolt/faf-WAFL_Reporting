--liquibase formatted sql

-- One view per Parquet table of the mounted output folder (no data copied).
-- runAlways: views are recreated at every start; failOnError:false because a table
-- only exists once a game with that data was ingested (a view over no file cannot be created).

--changeset wafl:stub-games runAlways:true
-- empty typed placeholder so dashboards work before the first game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW games AS SELECT CAST(NULL AS VARCHAR) AS game_id, CAST(NULL AS UINTEGER) AS duration_game_s, CAST(NULL AS VARCHAR) AS player, CAST(NULL AS VARCHAR) AS host_pc, CAST(NULL AS VARCHAR) AS exclude_reason, CAST(NULL AS VARCHAR) AS group_label WHERE false;

--changeset wafl:view-games runAlways:true failOnError:false
CREATE OR REPLACE VIEW games AS SELECT * FROM read_parquet('/parquet/games/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-hosts runAlways:true
-- empty typed placeholder so dashboards work before the first game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW hosts AS SELECT CAST(NULL AS VARCHAR) AS host_pc, CAST(NULL AS VARCHAR) AS os, CAST(NULL AS VARCHAR) AS cpu, CAST(NULL AS UINTEGER) AS cores, CAST(NULL AS UBIGINT) AS ram_mb, CAST(NULL AS VARCHAR) AS gpu, CAST(NULL AS UINTEGER) AS ram_speed_mhz WHERE false;

--changeset wafl:view-hosts runAlways:true failOnError:false
CREATE OR REPLACE VIEW hosts AS SELECT * FROM read_parquet('/parquet/hosts/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-mem_samples runAlways:true
-- empty typed placeholder so dashboards work before the first game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW mem_samples AS SELECT CAST(NULL AS UINTEGER) AS t_s, CAST(NULL AS UINTEGER) AS rss_mb, CAST(NULL AS UINTEGER) AS addr32_mb, CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-mem_samples runAlways:true failOnError:false
CREATE OR REPLACE VIEW mem_samples AS SELECT * FROM read_parquet('/parquet/mem_samples/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-sim_speed runAlways:true
-- empty typed placeholder so dashboards work before the first game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW sim_speed AS SELECT CAST(NULL AS UINTEGER) AS t_session_s, CAST(NULL AS UINTEGER) AS t_game_s, CAST(NULL AS FLOAT) AS heap_mb, CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-sim_speed runAlways:true failOnError:false
CREATE OR REPLACE VIEW sim_speed AS SELECT * FROM read_parquet('/parquet/sim_speed/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-log_events runAlways:true
-- empty typed placeholder so dashboards work before the first game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW log_events AS SELECT CAST(NULL AS UINTEGER) AS game_minute, CAST(NULL AS VARCHAR) AS category, CAST(NULL AS UINTEGER) AS count, CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-log_events runAlways:true failOnError:false
CREATE OR REPLACE VIEW log_events AS SELECT * FROM read_parquet('/parquet/log_events/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_acu runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_acu AS SELECT * FROM read_parquet('/parquet/audit_acu/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_amelioration runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_amelioration AS SELECT * FROM read_parquet('/parquet/audit_amelioration/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_appel runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_appel AS SELECT * FROM read_parquet('/parquet/audit_appel/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_armee runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_armee AS SELECT * FROM read_parquet('/parquet/audit_armee/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_constat runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_constat AS SELECT * FROM read_parquet('/parquet/audit_constat/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_creux runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_creux AS SELECT * FROM read_parquet('/parquet/audit_creux/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_decision runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_decision AS SELECT * FROM read_parquet('/parquet/audit_decision/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_echantillon runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_echantillon AS SELECT * FROM read_parquet('/parquet/audit_echantillon/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_force runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_force AS SELECT * FROM read_parquet('/parquet/audit_force/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_levier runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_levier AS SELECT * FROM read_parquet('/parquet/audit_levier/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_llm runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_llm AS SELECT * FROM read_parquet('/parquet/audit_llm/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_menace runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_menace AS SELECT * FROM read_parquet('/parquet/audit_menace/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_mort runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_mort AS SELECT * FROM read_parquet('/parquet/audit_mort/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_ordre runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_ordre AS SELECT * FROM read_parquet('/parquet/audit_ordre/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_performance runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_performance AS SELECT * FROM read_parquet('/parquet/audit_performance/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_pont runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_pont AS SELECT * FROM read_parquet('/parquet/audit_pont/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_vu runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_vu AS SELECT * FROM read_parquet('/parquet/audit_vu/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-mem_by_game runAlways:true failOnError:false
CREATE OR REPLACE VIEW mem_by_game AS SELECT m.*, g.player, g.host_pc, g.exclude_reason IS NOT NULL AS excluded, coalesce(g.group_label, 'unlabeled') AS group_label
  FROM mem_samples m JOIN games g ON g.game_id = CAST(m.game_id AS VARCHAR);

--changeset wafl:view-mem_game_time runAlways:true failOnError:false
-- Memory samples re-based on GAME time. memlog t_s counts from the first fa-mem sample; it is assumed
-- to start with the game log's session clock (the engine starts at session 0). Game time 0 is
-- therefore at session time s0 = min(session - game) over the Session/Game lines (load screen length).
CREATE OR REPLACE VIEW mem_game_time AS
  SELECT m.*, (m.t_s - coalesce(s.s0, 0)) / 60.0 AS game_min
  FROM mem_by_game m
  LEFT JOIN (SELECT game_id, min(CAST(t_session_s AS BIGINT) - t_game_s) AS s0 FROM sim_speed GROUP BY game_id) s
    ON s.game_id = m.game_id;

--changeset wafl:view-mem_trend_fit runAlways:true failOnError:false
-- Logarithmic model addr32_mb = a + b * ln(game minute) over every non-excluded game, from minute 1.
-- ceiling_min = game minute at which the model reaches the practical 32-bit ceiling (3800 MB).
CREATE OR REPLACE VIEW mem_trend_fit AS
  SELECT count(DISTINCT game_id) AS games, count(*) AS samples,
         regr_intercept(addr32_mb, ln(game_min)) AS a, regr_slope(addr32_mb, ln(game_min)) AS b,
         regr_r2(addr32_mb, ln(game_min)) AS r2,
         CASE WHEN regr_slope(addr32_mb, ln(game_min)) > 0
              THEN exp((3800 - regr_intercept(addr32_mb, ln(game_min))) / regr_slope(addr32_mb, ln(game_min))) END AS ceiling_min
  FROM mem_game_time WHERE NOT excluded AND game_min >= 1;

--changeset wafl:view-mem_trend_fit_by_game runAlways:true failOnError:false
CREATE OR REPLACE VIEW mem_trend_fit_by_game AS
  SELECT game_id, count(*) AS samples, regr_intercept(addr32_mb, ln(game_min)) AS a,
         regr_slope(addr32_mb, ln(game_min)) AS b, regr_r2(addr32_mb, ln(game_min)) AS r2
  FROM mem_game_time WHERE NOT excluded AND game_min >= 1 GROUP BY game_id HAVING count(*) >= 5;

--changeset wafl:view-mem_trend_fit_by_group runAlways:true failOnError:false
-- Per cohort (meta.json group_label): log fit, plus the linear slope (MB/min) over game minutes >= 10
-- (the former wafl_regression.py figure) and the maximum.
CREATE OR REPLACE VIEW mem_trend_fit_by_group AS
  SELECT group_label, count(DISTINCT game_id) AS games,
         regr_intercept(addr32_mb, ln(game_min)) FILTER (WHERE game_min >= 1) AS a,
         regr_slope(addr32_mb, ln(game_min)) FILTER (WHERE game_min >= 1) AS b,
         regr_r2(addr32_mb, ln(game_min)) FILTER (WHERE game_min >= 1) AS r2,
         regr_slope(addr32_mb, game_min) FILTER (WHERE game_min >= 10) AS slope_mb_per_min,
         max(addr32_mb) AS max_addr32_mb
  FROM mem_game_time WHERE NOT excluded GROUP BY group_label;

--changeset wafl:view-mem_trend_curve runAlways:true failOnError:false
CREATE OR REPLACE VIEW mem_trend_curve AS
  SELECT CAST(g.minute AS DOUBLE) AS minute, f.a + f.b * ln(g.minute) AS addr32_mb
  FROM generate_series(1, 120) AS g(minute), mem_trend_fit f WHERE f.samples > 0;

--changeset wafl:view-ingest_log runAlways:true failOnError:false
-- The ingestion journal is the set of complete games (games/<id>.parquet is written last by the ingester).
CREATE OR REPLACE VIEW ingest_log AS SELECT game_id, duration_game_s FROM games;
