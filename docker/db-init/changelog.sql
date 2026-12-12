--liquibase formatted sql

-- One view per Parquet table of the mounted output folder (no data copied).
-- runAlways: views are recreated at every start; failOnError:false because a table
-- only exists once a game with that data was ingested (a view over no file cannot be created).

--changeset wafl:stub-games runAlways:true
-- empty typed placeholder so dashboards work before the first game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW games AS SELECT CAST(NULL AS VARCHAR) AS game_id, CAST(NULL AS UINTEGER) AS duration_game_s, CAST(NULL AS VARCHAR) AS player, CAST(NULL AS VARCHAR) AS host_pc, CAST(NULL AS VARCHAR) AS exclude_reason WHERE false;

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
CREATE OR REPLACE VIEW mem_by_game AS SELECT m.*, g.player, g.host_pc, g.exclude_reason IS NOT NULL AS excluded
  FROM mem_samples m JOIN games g ON g.game_id = CAST(m.game_id AS VARCHAR);

--changeset wafl:view-ingest_log runAlways:true failOnError:false
-- The ingestion journal is the set of complete games (games/<id>.parquet is written last by the ingester).
CREATE OR REPLACE VIEW ingest_log AS SELECT game_id, duration_game_s FROM games;
