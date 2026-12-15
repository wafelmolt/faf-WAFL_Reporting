--liquibase formatted sql

-- One view per Parquet table of the mounted output folder (no data copied).
-- runAlways: views are recreated at every start; failOnError:false because a table
-- only exists once a game with that data was ingested (a view over no file cannot be created).

--changeset wafl:stub-games runAlways:true
-- empty typed placeholder so dashboards work before the first game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW games AS SELECT CAST(NULL AS VARCHAR) AS game_id, CAST(NULL AS UINTEGER) AS duration_game_s, CAST(NULL AS VARCHAR) AS player, CAST(NULL AS VARCHAR) AS host_pc, CAST(NULL AS VARCHAR) AS exclude_reason, CAST(NULL AS VARCHAR) AS group_label, CAST(NULL AS UBIGINT) AS log_bytes WHERE false;

--changeset wafl:stub-games_ingested runAlways:true
-- empty typed placeholder: with no games/*.parquet yet, `games` (journal + fallback) must still be created
CREATE OR REPLACE VIEW games_ingested AS SELECT CAST(NULL AS VARCHAR) AS game_id, CAST(NULL AS UINTEGER) AS duration_game_s, CAST(NULL AS VARCHAR) AS player, CAST(NULL AS VARCHAR) AS host_pc, CAST(NULL AS VARCHAR) AS exclude_reason, CAST(NULL AS VARCHAR) AS group_label, CAST(NULL AS UBIGINT) AS log_bytes WHERE false;

--changeset wafl:view-games_ingested runAlways:true failOnError:false
-- the journal: one games/<id>.parquet per fully ingested game (written last by the ingester)
CREATE OR REPLACE VIEW games_ingested AS SELECT * FROM read_parquet('/parquet/games/*.parquet', hive_partitioning=true, union_by_name=true);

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

--changeset wafl:stub-sim_speed_minute runAlways:true
-- empty typed placeholder so dashboards work before the first game
CREATE OR REPLACE VIEW sim_speed_minute AS SELECT CAST(NULL AS VARCHAR) AS game_id, CAST(NULL AS INTEGER) AS game_min, CAST(NULL AS DOUBLE) AS speed, CAST(NULL AS BIGINT) AS real_s, CAST(NULL AS DOUBLE) AS heap_mb WHERE false;

--changeset wafl:view-sim_speed_minute runAlways:true failOnError:false
-- Sim speed per GAME minute (game seconds advanced / real seconds elapsed, summed over the ~10 s samples of the minute,
-- so a pause counts as speed 0) and the Lua heap at the end of that minute. Per-sample speed is too coarse: samples are whole seconds.
CREATE OR REPLACE VIEW sim_speed_minute AS
WITH d AS (
  SELECT game_id, t_game_s, heap_mb,
    CAST(t_game_s AS BIGINT) - lag(CAST(t_game_s AS BIGINT)) OVER w AS dg,
    CAST(t_session_s AS BIGINT) - lag(CAST(t_session_s AS BIGINT)) OVER w AS ds
  FROM sim_speed WINDOW w AS (PARTITION BY game_id ORDER BY t_session_s)
)
SELECT CAST(game_id AS VARCHAR) AS game_id, CAST(t_game_s / 60 AS INTEGER) AS game_min,
  CAST(sum(dg) AS DOUBLE) / NULLIF(sum(ds), 0) AS speed, CAST(sum(ds) AS BIGINT) AS real_s, CAST(max(heap_mb) AS DOUBLE) AS heap_mb
FROM d WHERE ds > 0 GROUP BY ALL;

--changeset wafl:stub-llmc_log runAlways:true
-- empty typed placeholder so dashboards work before the first game
CREATE OR REPLACE VIEW llmc_log AS SELECT CAST(NULL AS BIGINT) AS game_s, CAST(NULL AS BIGINT) AS t_s, CAST(NULL AS VARCHAR) AS kind, CAST(NULL AS BIGINT) AS army, CAST(NULL AS BIGINT) AS value, CAST(NULL AS BIGINT) AS previous, CAST(NULL AS VARCHAR) AS text, CAST(NULL AS VARCHAR) AS detail, CAST(NULL AS BIGINT) AS line, CAST(NULL AS VARCHAR) AS raw, CAST(NULL AS VARCHAR) AS game_id WHERE false;

--changeset wafl:view-llmc_log runAlways:true failOnError:false
-- `[WAFL LLM]` lines of the game log (POI markers, ACU labels, imposed phases). Casts: a column that is null in every
-- game of a file is stored as text, so the types are fixed here. game_s = game time of the previous Session line,
-- t_s = time written in the line (POI markers).
CREATE OR REPLACE VIEW llmc_log AS SELECT CAST(game_s AS BIGINT) AS game_s, CAST(t_s AS BIGINT) AS t_s, CAST(kind AS VARCHAR) AS kind,
  CAST(army AS BIGINT) AS army, CAST(value AS BIGINT) AS value, CAST(previous AS BIGINT) AS previous, CAST(text AS VARCHAR) AS text,
  CAST(detail AS VARCHAR) AS detail, CAST(line AS BIGINT) AS line, CAST(raw AS VARCHAR) AS raw,
  CAST(game_id AS VARCHAR) AS game_id
FROM read_parquet('/parquet/llmc_log/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-lua_errors runAlways:true
-- empty typed placeholder so dashboards work before the first game
CREATE OR REPLACE VIEW lua_errors AS SELECT CAST(NULL AS BIGINT) AS game_minute, CAST(NULL AS VARCHAR) AS level, CAST(NULL AS VARCHAR) AS signature, CAST(NULL AS BIGINT) AS count, CAST(NULL AS VARCHAR) AS game_id WHERE false;

--changeset wafl:view-lua_errors runAlways:true failOnError:false
-- `warning:` / `error:` headlines of the game log counted per game minute, numbers and addresses normalised
-- (stack frames and `Invalid args to yield`, already in log_events, are left out). Casts: see llmc_log.
CREATE OR REPLACE VIEW lua_errors AS SELECT CAST(game_minute AS BIGINT) AS game_minute, CAST(level AS VARCHAR) AS level,
  CAST(signature AS VARCHAR) AS signature, CAST(count AS BIGINT) AS count, CAST(game_id AS VARCHAR) AS game_id
FROM read_parquet('/parquet/lua_errors/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-log_lines runAlways:true
CREATE OR REPLACE VIEW log_lines AS SELECT CAST(NULL AS VARCHAR) AS source, CAST(NULL AS BIGINT) AS line, CAST(NULL AS BIGINT) AS game_s, CAST(NULL AS VARCHAR) AS level, CAST(NULL AS BIGINT) AS repeat, CAST(NULL AS VARCHAR) AS text, CAST(NULL AS VARCHAR) AS game_id WHERE false;

--changeset wafl:view-log_lines runAlways:true failOnError:false
-- The whole game log for text search (always filter by game_id and use LIMIT). Consecutive lines equal after number/address
-- normalisation are folded into one row (`repeat`), text cut at 500 chars, 150000 rows per game at most.
CREATE OR REPLACE VIEW log_lines AS SELECT CAST(source AS VARCHAR) AS source, CAST(line AS BIGINT) AS line, CAST(game_s AS BIGINT) AS game_s,
  CAST(level AS VARCHAR) AS level, CAST("repeat" AS BIGINT) AS repeat, CAST(text AS VARCHAR) AS text, CAST(game_id AS VARCHAR) AS game_id
FROM read_parquet('/parquet/log_lines/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_acu runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_acu AS SELECT * FROM read_parquet('/parquet/audit_acu/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_amelioration runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_amelioration AS SELECT * FROM read_parquet('/parquet/audit_amelioration/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-audit_appel runAlways:true
-- empty typed placeholder so dashboards work before the first audited game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW audit_appel AS SELECT CAST(NULL AS BIGINT) AS n, CAST(NULL AS BIGINT) AS p_appels, CAST(NULL AS DOUBLE) AS p_cout, CAST(NULL AS BIGINT) AS p_premier_texte_median, CAST(NULL AS BIGINT) AS p_promesses_retirees, CAST(NULL AS BIGINT) AS p_ras, CAST(NULL AS BIGINT) AS p_refus429, CAST(NULL AS VARCHAR) AS type, CAST(NULL AS BIGINT) AS jetons_entree_median, CAST(NULL AS BIGINT) AS jetons_prompt_median, CAST(NULL AS VARCHAR) AS p_fournisseur, CAST(NULL AS BIGINT) AS premier_texte_max, CAST(NULL AS BIGINT) AS premier_texte_median, CAST(NULL AS BOOLEAN) AS reflexion, CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-audit_appel runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_appel AS SELECT * FROM read_parquet('/parquet/audit_appel/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_armee runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_armee AS SELECT * FROM read_parquet('/parquet/audit_armee/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-audit_constat runAlways:true
-- empty typed placeholder so dashboards work before the first audited game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW audit_constat AS SELECT CAST(NULL AS VARCHAR) AS code, CAST(NULL AS VARCHAR) AS gravite, CAST(NULL AS BIGINT) AS t, CAST(NULL AS VARCHAR) AS text, CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-audit_constat runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_constat AS SELECT * FROM read_parquet('/parquet/audit_constat/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-audit_creux runAlways:true
-- empty typed placeholder so dashboards work before the first audited game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW audit_creux AS SELECT CAST(NULL AS BIGINT) AS debut, CAST(NULL AS BIGINT) AS duree, CAST(NULL AS BIGINT) AS fin, CAST(NULL AS BIGINT) AS ia, CAST(NULL AS BIGINT) AS pertes_adversaire, CAST(NULL AS BIGINT) AS pertes_nous, CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-audit_creux runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_creux AS SELECT * FROM read_parquet('/parquet/audit_creux/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-audit_decision runAlways:true
-- empty typed placeholder so dashboards work before the first audited game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW audit_decision AS SELECT CAST(NULL AS BIGINT) AS ia, CAST(NULL AS BIGINT) AS t, CAST(NULL AS VARCHAR) AS type, CAST(NULL AS VARCHAR) AS valeur, CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-audit_decision runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_decision AS SELECT * FROM read_parquet('/parquet/audit_decision/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_echantillon runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_echantillon AS SELECT * FROM read_parquet('/parquet/audit_echantillon/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-audit_force runAlways:true
-- empty typed placeholder so dashboards work before the first audited game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW audit_force AS SELECT CAST(NULL AS VARCHAR) AS categorie, CAST(NULL AS BIGINT) AS ennemis_reels, CAST(NULL AS BIGINT) AS ennemis_reels_apres3min, CAST(NULL AS BIGINT) AS ennemis_vus, CAST(NULL AS BIGINT) AS nous, CAST(NULL AS BIGINT) AS nous_apres3min, CAST(NULL AS BIGINT) AS p_ia, CAST(NULL AS BIGINT) AS p_t, CAST(NULL AS VARCHAR) AS p_type, CAST(NULL AS VARCHAR) AS p_valeur, CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-audit_force runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_force AS SELECT * FROM read_parquet('/parquet/audit_force/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-audit_levier runAlways:true
-- empty typed placeholder so dashboards work before the first audited game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW audit_levier AS SELECT CAST(NULL AS VARCHAR) AS arg, CAST(NULL AS VARCHAR) AS cible, CAST(NULL AS BIGINT) AS ia, CAST(NULL AS BOOLEAN) AS ok, CAST(NULL AS BIGINT) AS p_marqueurs, CAST(NULL AS VARCHAR) AS raison, CAST(NULL AS BIGINT) AS t, CAST(NULL AS VARCHAR) AS type, CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-audit_levier runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_levier AS SELECT * FROM read_parquet('/parquet/audit_levier/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-audit_llm runAlways:true
-- empty typed placeholder so dashboards work before the first audited game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW audit_llm AS SELECT CAST(NULL AS BIGINT) AS appels, CAST(NULL AS DOUBLE) AS cout, CAST(NULL AS BIGINT) AS premier_texte_median, CAST(NULL AS BIGINT) AS promesses_retirees, CAST(NULL AS BIGINT) AS ras, CAST(NULL AS BIGINT) AS refus429, CAST(NULL AS VARCHAR) AS fournisseur, CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-audit_llm runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_llm AS SELECT * FROM read_parquet('/parquet/audit_llm/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_menace runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_menace AS SELECT * FROM read_parquet('/parquet/audit_menace/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-audit_mort runAlways:true
-- empty typed placeholder so dashboards work before the first audited game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW audit_mort AS SELECT CAST(NULL AS BIGINT) AS ameliorations, CAST(NULL AS BIGINT) AS bilan, CAST(NULL AS VARCHAR) AS blueprint, CAST(NULL AS BIGINT) AS cout_ameliorations, CAST(NULL AS BOOLEAN) AS critique, CAST(NULL AS VARCHAR) AS detection, CAST(NULL AS BIGINT) AS detruite_fenetre, CAST(NULL AS BIGINT) AS ennemis_proches, CAST(NULL AS BIGINT) AS explosion, CAST(NULL AS BIGINT) AS ia, CAST(NULL AS BOOLEAN) AS legacy, CAST(NULL AS BIGINT) AS masse_ennemis_proches, CAST(NULL AS VARCHAR) AS nom, CAST(NULL AS BOOLEAN) AS poussee, CAST(NULL AS BIGINT) AS pv_pourcent, CAST(NULL AS BIGINT) AS rythme_normal, CAST(NULL AS BIGINT) AS s, CAST(NULL AS BIGINT) AS t, CAST(NULL AS BIGINT) AS valeur_perte, CAST(NULL AS VARCHAR) AS zone, CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-audit_mort runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_mort AS SELECT * FROM read_parquet('/parquet/audit_mort/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-audit_ordre runAlways:true
-- empty typed placeholder so dashboards work before the first audited game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW audit_ordre AS SELECT CAST(NULL AS BIGINT) AS ennemis120s, CAST(NULL AS BIGINT) AS ennemis60s, CAST(NULL AS BIGINT) AS ennemis_avant, CAST(NULL AS BIGINT) AS ia, CAST(NULL AS BIGINT) AS t, CAST(NULL AS VARCHAR) AS type, CAST(NULL AS VARCHAR) AS zone, CAST(NULL AS BOOLEAN) AS faible, CAST(NULL AS BIGINT) AS pertes_adversaire, CAST(NULL AS BIGINT) AS pertes_adversaire_avant, CAST(NULL AS BIGINT) AS pertes_nous, CAST(NULL AS BIGINT) AS pertes_nous_avant, CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-audit_ordre runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_ordre AS SELECT * FROM read_parquet('/parquet/audit_ordre/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-audit_performance runAlways:true
-- empty typed placeholder so dashboards work before the first audited game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW audit_performance AS SELECT CAST(NULL AS BIGINT) AS duree, CAST(NULL AS VARCHAR) AS fin, CAST(NULL AS BIGINT) AS heap_final, CAST(NULL AS BIGINT) AS heap_max, CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-audit_performance runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_performance AS SELECT * FROM read_parquet('/parquet/audit_performance/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-audit_pont runAlways:true
-- empty typed placeholder so dashboards work before the first audited game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW audit_pont AS SELECT CAST(NULL AS BIGINT) AS appliques, CAST(NULL AS BIGINT) AS erreurs_lua, CAST(NULL AS DOUBLE) AS latence_moyenne, CAST(NULL AS BIGINT) AS lots, CAST(NULL AS BIGINT) AS refuses, CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-audit_pont runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_pont AS SELECT * FROM read_parquet('/parquet/audit_pont/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-audit_trace runAlways:true
-- empty typed placeholder so dashboards work before the first audited game; replaced just below once Parquet files exist
-- one row per 2 s sample before an ACU death; t = game seconds; p_t = tick of the death (join key with audit_mort.t)
CREATE OR REPLACE VIEW audit_trace AS SELECT CAST(NULL AS VARCHAR) AS appelants, CAST(NULL AS VARCHAR) AS ordre, CAST(NULL AS BIGINT) AS pv_pourcent, CAST(NULL AS BIGINT) AS t, CAST(NULL AS BIGINT) AS p_ia, CAST(NULL AS BIGINT) AS p_t, CAST(NULL AS VARCHAR) AS p_nom, CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-audit_trace runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_trace AS SELECT * FROM read_parquet('/parquet/audit_trace/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-audit_vu runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_vu AS SELECT * FROM read_parquet('/parquet/audit_vu/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-audit_repli runAlways:true
-- empty typed placeholder so dashboards work before the first audited game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW audit_repli AS SELECT CAST(NULL AS VARCHAR) AS nature, CAST(NULL AS VARCHAR) AS evt, CAST(NULL AS VARCHAR) AS nom, CAST(NULL AS VARCHAR) AS groupe, CAST(NULL AS BIGINT) AS ia, CAST(NULL AS BIGINT) AS s, CAST(NULL AS DOUBLE) AS r, CAST(NULL AS DOUBLE) AS seuil, CAST(NULL AS DOUBLE) AS sortie, CAST(NULL AS VARCHAR) AS via, CAST(NULL AS VARCHAR) AS raison, CAST(NULL AS BIGINT) AS part, CAST(NULL AS BIGINT) AS n, CAST(NULL AS DOUBLE) AS est, CAST(NULL AS BIGINT) AS seq, CAST(NULL AS VARCHAR) AS uid, CAST(NULL AS VARCHAR) AS succ, CAST(NULL AS VARCHAR) AS "from", CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-audit_repli runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_repli AS SELECT * FROM read_parquet('/parquet/audit_repli/*/*.parquet', hive_partitioning=true, union_by_name=true) UNION ALL BY NAME SELECT CAST(NULL AS VARCHAR) AS uid, CAST(NULL AS VARCHAR) AS succ, CAST(NULL AS VARCHAR) AS "from" WHERE false;

--changeset wafl:stub-audit_repli_bilan runAlways:true
-- empty typed placeholder so dashboards work before the first audited game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW audit_repli_bilan AS SELECT CAST(NULL AS VARCHAR) AS nature, CAST(NULL AS BIGINT) AS entrees, CAST(NULL AS BIGINT) AS sortis, CAST(NULL AS BIGINT) AS ordres, CAST(NULL AS BIGINT) AS via_l_l_m, CAST(NULL AS BIGINT) AS sans_l_l_m, CAST(NULL AS BIGINT) AS fins, CAST(NULL AS BIGINT) AS fin_force, CAST(NULL AS BIGINT) AS fin_menace, CAST(NULL AS BIGINT) AS fin_bilan, CAST(NULL AS BIGINT) AS fin_plafond, CAST(NULL AS BIGINT) AS fin_disparu, CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-audit_repli_bilan runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_repli_bilan AS SELECT * FROM read_parquet('/parquet/audit_repli_bilan/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:stub-audit_repli_sim runAlways:true
-- empty typed placeholder so dashboards work before the first audited game; replaced just below once Parquet files exist
CREATE OR REPLACE VIEW audit_repli_sim AS SELECT CAST(NULL AS BIGINT) AS t, CAST(NULL AS BIGINT) AS ia, CAST(NULL AS BOOLEAN) AS ok, CAST(NULL AS VARCHAR) AS raison, CAST(NULL AS BIGINT) AS pertes_nous, CAST(NULL AS BIGINT) AS pertes_adversaire, CAST(NULL AS BIGINT) AS pertes_nous_avant, CAST(NULL AS BIGINT) AS pertes_adversaire_avant, CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-audit_repli_sim runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_repli_sim AS SELECT * FROM read_parquet('/parquet/audit_repli_sim/*/*.parquet', hive_partitioning=true, union_by_name=true);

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
-- (the former wafl_regression.py figure) and the maximum. FILTER does not stop the argument of ln() from being
-- evaluated on game_min <= 0 (loading phase), hence the CASE.
CREATE OR REPLACE VIEW mem_trend_fit_by_group AS
  SELECT group_label, count(DISTINCT game_id) AS games,
         regr_intercept(addr32_mb, ln(CASE WHEN game_min >= 1 THEN game_min END)) FILTER (WHERE game_min >= 1) AS a,
         regr_slope(addr32_mb, ln(CASE WHEN game_min >= 1 THEN game_min END)) FILTER (WHERE game_min >= 1) AS b,
         regr_r2(addr32_mb, ln(CASE WHEN game_min >= 1 THEN game_min END)) FILTER (WHERE game_min >= 1) AS r2,
         regr_slope(addr32_mb, game_min) FILTER (WHERE game_min >= 10) AS slope_mb_per_min,
         max(addr32_mb) AS max_addr32_mb
  FROM mem_game_time WHERE NOT excluded GROUP BY group_label;

--changeset wafl:view-mem_report_by_game runAlways:true failOnError:false
-- One row per non-excluded game (port of memlog_regression.py / wafl_regression.py tables), on GAME minutes:
-- linear slope from minute 10, slope over the last 10 minutes, log fit with R², fit at 45/90/120 min and the
-- minute the linear fit reaches the 3800 MB ceiling.
CREATE OR REPLACE VIEW mem_report_by_game AS
  WITH d AS (SELECT game_id, group_label, max(game_min) AS duration_min, max(addr32_mb) AS max_addr32_mb FROM mem_game_time WHERE NOT excluded GROUP BY game_id, group_label),
  lin AS (SELECT m.game_id, regr_slope(addr32_mb, game_min) AS slope, regr_intercept(addr32_mb, game_min) AS icpt, regr_r2(addr32_mb, game_min) AS r2
          FROM mem_game_time m WHERE NOT excluded AND game_min >= 10 GROUP BY m.game_id HAVING count(*) >= 4),
  tail AS (SELECT m.game_id, regr_slope(addr32_mb, game_min) AS slope FROM mem_game_time m JOIN d USING (game_id)
           WHERE NOT excluded AND game_min >= greatest(10, d.duration_min - 10) GROUP BY m.game_id HAVING count(*) >= 4),
  lg AS (SELECT m.game_id, regr_intercept(addr32_mb, ln(game_min)) AS a, regr_slope(addr32_mb, ln(game_min)) AS b, regr_r2(addr32_mb, ln(game_min)) AS r2
         FROM mem_game_time m WHERE NOT excluded AND game_min >= 10 GROUP BY m.game_id HAVING count(*) >= 8)
  SELECT d.game_id, d.group_label, d.duration_min, d.max_addr32_mb,
         lin.slope AS slope_mb_per_min, lin.r2 AS r2_lin, tail.slope AS tail_slope_mb_per_min,
         lg.r2 AS r2_ln, lg.a + lg.b * ln(45) AS ln_fit_45, lg.a + lg.b * ln(90) AS ln_fit_90, lg.a + lg.b * ln(120) AS ln_fit_120,
         CASE WHEN lin.slope > 0 THEN (3800 - lin.icpt) / lin.slope END AS ceiling_min
  FROM d LEFT JOIN lin USING (game_id) LEFT JOIN tail USING (game_id) LEFT JOIN lg USING (game_id);

--changeset wafl:view-mem_trend_curve runAlways:true failOnError:false
CREATE OR REPLACE VIEW mem_trend_curve AS
  SELECT CAST(g.minute AS DOUBLE) AS minute, f.a + f.b * ln(g.minute) AS addr32_mb
  FROM generate_series(1, 120) AS g(minute), mem_trend_fit f WHERE f.samples > 0;

--changeset wafl:view-games runAlways:true failOnError:false
-- (defined after sim_speed, mem_samples and audit_performance, which it reads)
-- games = journal + a fallback row for every game that still has series (sim_speed, mem_samples, audit_performance) but
-- lost its games/<id>.parquet (deleted to re-ingest while the game log was gone). Fallback rows: duration from the
-- series, player / host_pc / group_label / log_bytes unknown (NULL). Dashboards joining games therefore keep those games.
CREATE OR REPLACE VIEW games AS
SELECT * FROM games_ingested
UNION ALL BY NAME
SELECT CAST(s.game_id AS VARCHAR) AS game_id, CAST(s.duration_game_s AS UINTEGER) AS duration_game_s
FROM (
  -- sim_speed first, then audit_performance; mem_samples last (it starts with fa-mem, lobby and loading included)
  SELECT game_id, arg_min(d, rank) AS duration_game_s FROM (
    SELECT game_id, max(t_game_s) AS d, 1 AS rank FROM sim_speed GROUP BY game_id
    UNION ALL SELECT game_id, max(duree), 2 FROM audit_performance GROUP BY game_id
    UNION ALL SELECT game_id, max(t_s), 3 FROM mem_samples GROUP BY game_id
  ) GROUP BY game_id
) s
WHERE CAST(s.game_id AS VARCHAR) NOT IN (SELECT game_id FROM games_ingested);

--changeset wafl:view-ingest_log runAlways:true failOnError:false
-- The ingestion journal is the set of complete games (games/<id>.parquet is written last by the ingester).
CREATE OR REPLACE VIEW ingest_log AS SELECT game_id, duration_game_s FROM games_ingested;

--changeset wafl:stub-audit_cout_appel runAlways:true
-- one row per finished LLM call (bridge `[appel]` line): army nick, model label, call type, game second, billed tokens, API-reported cost (NULL if unknown)
CREATE OR REPLACE VIEW audit_cout_appel AS SELECT CAST(NULL AS VARCHAR) AS ia, CAST(NULL AS VARCHAR) AS modele, CAST(NULL AS VARCHAR) AS type, CAST(NULL AS BIGINT) AS t, CAST(NULL AS BIGINT) AS entree, CAST(NULL AS BIGINT) AS sortie, CAST(NULL AS DOUBLE) AS cout, CAST(NULL AS BIGINT) AS game_id WHERE false;

--changeset wafl:view-audit_cout_appel runAlways:true failOnError:false
CREATE OR REPLACE VIEW audit_cout_appel AS SELECT * FROM read_parquet('/parquet/audit_cout_appel/*/*.parquet', hive_partitioning=true, union_by_name=true);

--changeset wafl:view-llm_strategic_score runAlways:true failOnError:false
-- v1 strategic score per LLM army and game (0-100): 35 accepted levers, 30 retreats followed by fewer losses, 20 ACU survival, 15 losses exchange after orders; small samples shrunk toward the pool mean (m = 10). See README.
CREATE OR REPLACE VIEW llm_strategic_score AS
WITH arm AS (
  SELECT a.game_id, a.i AS ia, a.nom, a.modele, TRY_CAST(g.duration_game_s AS DOUBLE) AS dur
  FROM audit_armee a JOIN games g ON CAST(a.game_id AS VARCHAR) = g.game_id
  WHERE a.llm AND a.modele IS NOT NULL AND g.exclude_reason IS NULL
), lev AS (
  SELECT game_id, ia, count(*) AS n_lev, count(*) FILTER (WHERE ok) AS ok_lev FROM audit_levier GROUP BY 1, 2
), rep AS (
  SELECT game_id, ia, count(*) FILTER (WHERE ok) AS n_rep,
         count(*) FILTER (WHERE ok AND pertes_nous < pertes_nous_avant) AS good_rep
  FROM audit_repli_sim GROUP BY 1, 2
), mort AS (
  SELECT game_id, ia, min(t) AS t_mort FROM audit_mort WHERE blueprint ILIKE '%l0001' GROUP BY 1, 2
), ordr AS (
  SELECT game_id, ia, count(*) AS n_ord, sum(pertes_adversaire) AS pa, sum(pertes_nous) AS pn FROM audit_ordre GROUP BY 1, 2
), cst AS (
  SELECT game_id, ia AS nom, count(*) AS appels, sum(cout) AS cout FROM audit_cout_appel GROUP BY 1, 2
), raw AS (
  SELECT arm.game_id, arm.ia, arm.nom, arm.modele,
         coalesce(lev.n_lev, 0) AS n_lev, coalesce(lev.ok_lev, 0) AS ok_lev,
         coalesce(rep.n_rep, 0) AS n_rep, coalesce(rep.good_rep, 0) AS good_rep,
         CASE WHEN mort.t_mort IS NULL THEN 1.0 WHEN arm.dur > 0 THEN least(1.0, mort.t_mort / 10.0 / arm.dur) END AS c_a,
         coalesce(ordr.n_ord, 0) AS n_ord,
         CASE WHEN coalesce(ordr.pa, 0) + coalesce(ordr.pn, 0) > 0 THEN ordr.pa::DOUBLE / (ordr.pa + ordr.pn) END AS c_p,
         cst.appels, cst.cout
  FROM arm LEFT JOIN lev USING (game_id, ia) LEFT JOIN rep USING (game_id, ia)
       LEFT JOIN mort USING (game_id, ia) LEFT JOIN ordr USING (game_id, ia)
       LEFT JOIN cst ON cst.game_id = arm.game_id AND cst.nom = arm.nom
), pool AS (
  SELECT sum(ok_lev)::DOUBLE / nullif(sum(n_lev), 0) AS mu_l,
         sum(good_rep)::DOUBLE / nullif(sum(n_rep), 0) AS mu_r,
         avg(c_a) AS mu_a
  FROM raw
), sc AS (
  SELECT raw.*,
    (ok_lev + 10 * pool.mu_l) / (n_lev + 10) AS l,
    (good_rep + 10 * pool.mu_r) / (n_rep + 10) AS r,
    coalesce(c_a, pool.mu_a) AS a,
    (n_ord * coalesce(c_p, 0.5) + 10 * 0.5) / (n_ord + 10) AS p
  FROM raw, pool
)
SELECT game_id, ia, nom, modele, n_lev, n_rep, n_ord,
       round(100 * (0.35 * l + 0.30 * r + 0.20 * a + 0.15 * p), 1) AS score,
       round(l, 3) AS c_leviers, round(r, 3) AS c_replis, round(a, 3) AS c_acu, round(p, 3) AS c_pertes,
       appels, round(cout, 4) AS cout,
       round(cout / nullif(100 * (0.35 * l + 0.30 * r + 0.20 * a + 0.15 * p), 0), 6) AS cout_par_point
FROM sc;
