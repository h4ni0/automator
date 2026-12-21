use crate::models::{
    Environment, Model, ModelPricing, Preset, PricingCacheEntry, Run, RunMetrics, RunStatus,
    Settings, TestSpec, Tool,
};
use anyhow::{Context, Result};
use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use uuid::Uuid;

#[derive(Clone)]
pub struct Database {
    path: PathBuf,
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(&path)
            .with_context(|| format!("failed to open sqlite db at {}", path.display()))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "busy_timeout", 5000_i64)?;

        let db = Self {
            path,
            conn: Arc::new(Mutex::new(conn)),
        };
        db.migrate()?;
        db.seed_defaults()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let db = Self {
            path: PathBuf::from(":memory:"),
            conn: Arc::new(Mutex::new(conn)),
        };
        db.migrate()?;
        db.seed_defaults()?;
        Ok(db)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn migrate(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS environments (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                steps_json TEXT NOT NULL DEFAULT '[]',
                env_vars_json TEXT NOT NULL DEFAULT '{}',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS models (
                id TEXT PRIMARY KEY,
                slug TEXT NOT NULL UNIQUE,
                display_name TEXT NOT NULL,
                tool TEXT NOT NULL,
                provider TEXT NOT NULL,
                model_id TEXT NOT NULL,
                args_json TEXT NOT NULL DEFAULT '{}',
                manual_pricing_json TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS presets (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                model_ids_json TEXT NOT NULL DEFAULT '[]',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS tests (
                id TEXT PRIMARY KEY,
                slug TEXT NOT NULL UNIQUE,
                display_name TEXT NOT NULL,
                environment_id TEXT REFERENCES environments(id) ON DELETE SET NULL,
                prompt TEXT NOT NULL DEFAULT '',
                pre_steps_json TEXT NOT NULL DEFAULT '[]',
                post_steps_json TEXT NOT NULL DEFAULT '[]',
                sort_order INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS runs (
                id TEXT PRIMARY KEY,
                test_id TEXT NOT NULL,
                test_display_name TEXT NOT NULL,
                model_id TEXT NOT NULL,
                model_display_name TEXT NOT NULL,
                tool TEXT NOT NULL,
                test_slug_resolved TEXT NOT NULL,
                project_dir TEXT NOT NULL,
                log_path TEXT NOT NULL,
                status TEXT NOT NULL,
                queue_order INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                started_at TEXT,
                finished_at TEXT,
                duration_seconds INTEGER,
                error TEXT,
                native_session_id TEXT,
                native_reopen_cmd TEXT,
                tool_version TEXT,
                input_tokens INTEGER,
                cache_read_tokens INTEGER,
                cache_write_tokens INTEGER,
                output_tokens INTEGER,
                reasoning_tokens INTEGER,
                total_tokens INTEGER,
                cost_usd REAL
            );

            CREATE INDEX IF NOT EXISTS idx_runs_status_order ON runs(status, queue_order);
            CREATE INDEX IF NOT EXISTS idx_runs_model ON runs(model_id);
            CREATE INDEX IF NOT EXISTS idx_runs_test ON runs(test_id);

            CREATE TABLE IF NOT EXISTS pricing_cache (
                provider TEXT NOT NULL,
                model_id TEXT NOT NULL,
                display_name TEXT NOT NULL DEFAULT '',
                input_per_million REAL NOT NULL,
                output_per_million REAL NOT NULL,
                cache_read_per_million REAL NOT NULL,
                cache_write_per_million REAL NOT NULL,
                fetched_at TEXT NOT NULL,
                PRIMARY KEY (provider, model_id)
            );
            "#,
        )?;
        // Additive schema migration for existing v2 DBs missing `env_vars_json`
        let _ = conn.execute(
            "ALTER TABLE environments ADD COLUMN env_vars_json TEXT NOT NULL DEFAULT '{}'",
            [],
        );
        Ok(())
    }

    fn seed_defaults(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let env_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM environments", [], |row| row.get(0))?;
        if env_count == 0 {
            let now = Utc::now().to_rfc3339();
            conn.execute(
                "INSERT INTO environments (id, name, steps_json, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params!["env-empty", "مجلد فارغ", "[]", now, now],
            )?;
        }
        Ok(())
    }

    /// Marks any runs stuck in `running` from a previous session as `interrupted`.
    pub fn recover_interrupted_runs(&self) -> Result<usize> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        let count = conn.execute(
            "UPDATE runs SET status = 'interrupted', finished_at = COALESCE(finished_at, ?1), error = COALESCE(error, 'انقطع التشغيل قبل اكتماله') WHERE status = 'running'",
            params![now],
        )?;
        Ok(count)
    }

    // ---------- Settings ----------

    pub fn get_settings(&self) -> Result<Settings> {
        let conn = self.conn.lock().unwrap();
        let mut settings = Settings::default();
        let mut stmt = conn.prepare("SELECT key, value FROM settings")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (k, v) = row?;
            match k.as_str() {
                "benchmarks_root" => settings.benchmarks_root = v,
                "max_concurrency" => {
                    if let Ok(n) = v.parse::<usize>() {
                        settings.max_concurrency = n.max(1);
                    }
                }
                "terminal_cmd" => settings.terminal_cmd = v,
                "active_model_ids" => {
                    if let Ok(ids) = serde_json::from_str::<Vec<String>>(&v) {
                        settings.active_model_ids = ids;
                    }
                }
                "pricing_last_synced_at" => {
                    settings.pricing_last_synced_at = if v.is_empty() { None } else { Some(v) };
                }
                "ui_zoom" => {
                    if let Ok(z) = v.parse::<f32>() {
                        if z.is_finite() {
                            settings.ui_zoom = z.clamp(0.7, 1.8);
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(settings)
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let pairs: Vec<(&str, String)> = vec![
            ("benchmarks_root", settings.benchmarks_root.clone()),
            (
                "max_concurrency",
                settings.max_concurrency.max(1).to_string(),
            ),
            ("terminal_cmd", settings.terminal_cmd.clone()),
            (
                "active_model_ids",
                serde_json::to_string(&settings.active_model_ids)?,
            ),
            (
                "pricing_last_synced_at",
                settings.pricing_last_synced_at.clone().unwrap_or_default(),
            ),
            (
                "ui_zoom",
                format!("{:.2}", settings.ui_zoom.clamp(0.7, 1.8)),
            ),
        ];
        for (k, v) in pairs {
            conn.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![k, v],
            )?;
        }
        Ok(())
    }

    // ---------- Environments ----------

    pub fn list_environments(&self) -> Result<Vec<Environment>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, name, steps_json, env_vars_json, created_at, updated_at FROM environments ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let steps_json: String = row.get(2)?;
            let vars_json: String = row.get(3)?;
            Ok(Environment {
                id: row.get(0)?,
                name: row.get(1)?,
                steps: serde_json::from_str(&steps_json).unwrap_or_default(),
                env_vars: serde_json::from_str(&vars_json).unwrap_or_default(),
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn get_environment(&self, id: &str) -> Result<Option<Environment>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT id, name, steps_json, env_vars_json, created_at, updated_at FROM environments WHERE id = ?1",
            params![id],
            |row| {
                let steps_json: String = row.get(2)?;
                let vars_json: String = row.get(3)?;
                Ok(Environment {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    steps: serde_json::from_str(&steps_json).unwrap_or_default(),
                    env_vars: serde_json::from_str(&vars_json).unwrap_or_default(),
                    created_at: row.get(4)?,
                    updated_at: row.get(5)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn upsert_environment(&self, mut env: Environment) -> Result<Environment> {
        let now = Utc::now().to_rfc3339();
        if env.id.is_empty() {
            env.id = format!("env-{}", Uuid::new_v4());
            env.created_at = now.clone();
        }
        env.updated_at = now;
        let steps_json = serde_json::to_string(&env.steps)?;
        let vars_json = serde_json::to_string(&env.env_vars)?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            r#"
            INSERT INTO environments (id, name, steps_json, env_vars_json, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                steps_json = excluded.steps_json,
                env_vars_json = excluded.env_vars_json,
                updated_at = excluded.updated_at
            "#,
            params![env.id, env.name, steps_json, vars_json, env.created_at, env.updated_at],
        )?;
        Ok(env)
    }

    pub fn delete_environment(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM environments WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---------- Models ----------

    pub fn list_models(&self) -> Result<Vec<Model>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, slug, display_name, tool, provider, model_id, args_json, manual_pricing_json, created_at, updated_at FROM models ORDER BY display_name ASC",
        )?;
        let rows = stmt.query_map([], row_to_model)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn get_model(&self, id: &str) -> Result<Option<Model>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT id, slug, display_name, tool, provider, model_id, args_json, manual_pricing_json, created_at, updated_at FROM models WHERE id = ?1",
            params![id],
            row_to_model,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn upsert_model(&self, mut model: Model) -> Result<Model> {
        if let Some(p) = &model.manual_pricing {
            p.validate()?;
        }
        let now = Utc::now().to_rfc3339();
        if model.id.is_empty() {
            model.id = format!("mdl-{}", Uuid::new_v4());
            model.created_at = now.clone();
        }
        model.updated_at = now;
        let args_json = serde_json::to_string(&model.args)?;
        let pricing_json = model
            .manual_pricing
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            r#"
            INSERT INTO models (id, slug, display_name, tool, provider, model_id, args_json, manual_pricing_json, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            ON CONFLICT(id) DO UPDATE SET
                slug = excluded.slug,
                display_name = excluded.display_name,
                tool = excluded.tool,
                provider = excluded.provider,
                model_id = excluded.model_id,
                args_json = excluded.args_json,
                manual_pricing_json = excluded.manual_pricing_json,
                updated_at = excluded.updated_at
            "#,
            params![
                model.id,
                model.slug,
                model.display_name,
                model.tool.as_str(),
                model.provider,
                model.model_id,
                args_json,
                pricing_json,
                model.created_at,
                model.updated_at,
            ],
        )?;
        Ok(model)
    }

    pub fn delete_model(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM models WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---------- Presets ----------

    pub fn list_presets(&self) -> Result<Vec<Preset>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, name, model_ids_json, created_at, updated_at FROM presets ORDER BY name ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let ids_json: String = row.get(2)?;
            Ok(Preset {
                id: row.get(0)?,
                name: row.get(1)?,
                model_ids: serde_json::from_str(&ids_json).unwrap_or_default(),
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn upsert_preset(&self, mut preset: Preset) -> Result<Preset> {
        let now = Utc::now().to_rfc3339();
        if preset.id.is_empty() {
            preset.id = format!("prs-{}", Uuid::new_v4());
            preset.created_at = now.clone();
        }
        preset.updated_at = now;
        let ids_json = serde_json::to_string(&preset.model_ids)?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            r#"
            INSERT INTO presets (id, name, model_ids_json, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                model_ids_json = excluded.model_ids_json,
                updated_at = excluded.updated_at
            "#,
            params![
                preset.id,
                preset.name,
                ids_json,
                preset.created_at,
                preset.updated_at
            ],
        )?;
        Ok(preset)
    }

    pub fn delete_preset(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM presets WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---------- Tests ----------

    pub fn list_tests(&self) -> Result<Vec<TestSpec>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, slug, display_name, environment_id, prompt, pre_steps_json, post_steps_json, sort_order, created_at, updated_at FROM tests ORDER BY sort_order ASC, created_at ASC",
        )?;
        let rows = stmt.query_map([], row_to_test)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn get_test(&self, id: &str) -> Result<Option<TestSpec>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT id, slug, display_name, environment_id, prompt, pre_steps_json, post_steps_json, sort_order, created_at, updated_at FROM tests WHERE id = ?1",
            params![id],
            row_to_test,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn upsert_test(&self, mut test: TestSpec) -> Result<TestSpec> {
        let now = Utc::now().to_rfc3339();
        if test.id.is_empty() {
            test.id = format!("tst-{}", Uuid::new_v4());
            test.created_at = now.clone();
        }
        test.updated_at = now;
        let pre_json = serde_json::to_string(&test.pre_steps)?;
        let post_json = serde_json::to_string(&test.post_steps)?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            r#"
            INSERT INTO tests (id, slug, display_name, environment_id, prompt, pre_steps_json, post_steps_json, sort_order, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            ON CONFLICT(id) DO UPDATE SET
                slug = excluded.slug,
                display_name = excluded.display_name,
                environment_id = excluded.environment_id,
                prompt = excluded.prompt,
                pre_steps_json = excluded.pre_steps_json,
                post_steps_json = excluded.post_steps_json,
                sort_order = excluded.sort_order,
                updated_at = excluded.updated_at
            "#,
            params![
                test.id,
                test.slug,
                test.display_name,
                test.environment_id,
                test.prompt,
                pre_json,
                post_json,
                test.sort_order,
                test.created_at,
                test.updated_at,
            ],
        )?;
        Ok(test)
    }

    pub fn delete_test(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM tests WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---------- Runs ----------

    pub fn next_queue_order(&self, front: bool) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        if front {
            let min: Option<i64> = conn.query_row(
                "SELECT MIN(queue_order) FROM runs WHERE status = 'queued'",
                [],
                |row| row.get(0),
            )?;
            Ok(min.map(|m| m - 1).unwrap_or(0))
        } else {
            let max: Option<i64> = conn.query_row(
                "SELECT MAX(queue_order) FROM runs WHERE status = 'queued'",
                [],
                |row| row.get(0),
            )?;
            Ok(max.map(|m| m + 1).unwrap_or(1))
        }
    }

    pub fn insert_run(&self, run: &Run) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            r#"
            INSERT INTO runs (
                id, test_id, test_display_name, model_id, model_display_name, tool,
                test_slug_resolved, project_dir, log_path, status, queue_order,
                created_at, started_at, finished_at, duration_seconds, error,
                native_session_id, native_reopen_cmd, tool_version,
                input_tokens, cache_read_tokens, cache_write_tokens, output_tokens,
                reasoning_tokens, total_tokens, cost_usd
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6,
                ?7, ?8, ?9, ?10, ?11,
                ?12, ?13, ?14, ?15, ?16,
                ?17, ?18, ?19,
                ?20, ?21, ?22, ?23,
                ?24, ?25, ?26
            )
            "#,
            params![
                run.id,
                run.test_id,
                run.test_display_name,
                run.model_id,
                run.model_display_name,
                run.tool.as_str(),
                run.test_slug_resolved,
                run.project_dir,
                run.log_path,
                run.status.as_str(),
                run.queue_order,
                run.created_at,
                run.started_at,
                run.finished_at,
                run.duration_seconds.map(|v| v as i64),
                run.error,
                run.native_session_id,
                run.native_reopen_cmd,
                run.tool_version,
                run.input_tokens.map(|v| v as i64),
                run.cache_read_tokens.map(|v| v as i64),
                run.cache_write_tokens.map(|v| v as i64),
                run.output_tokens.map(|v| v as i64),
                run.reasoning_tokens.map(|v| v as i64),
                run.total_tokens.map(|v| v as i64),
                run.cost_usd,
            ],
        )?;
        Ok(())
    }

    pub fn list_runs(&self) -> Result<Vec<Run>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            r#"
            SELECT
                id, test_id, test_display_name, model_id, model_display_name, tool,
                test_slug_resolved, project_dir, log_path, status, queue_order,
                created_at, started_at, finished_at, duration_seconds, error,
                native_session_id, native_reopen_cmd, tool_version,
                input_tokens, cache_read_tokens, cache_write_tokens, output_tokens,
                reasoning_tokens, total_tokens, cost_usd
            FROM runs
            ORDER BY
                CASE status
                    WHEN 'running' THEN 0
                    WHEN 'queued' THEN 1
                    ELSE 2
                END ASC,
                CASE WHEN status = 'queued' THEN queue_order ELSE 0 END ASC,
                COALESCE(finished_at, started_at, created_at) DESC
            "#,
        )?;
        let rows = stmt.query_map([], row_to_run)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn get_run(&self, id: &str) -> Result<Option<Run>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            r#"
            SELECT
                id, test_id, test_display_name, model_id, model_display_name, tool,
                test_slug_resolved, project_dir, log_path, status, queue_order,
                created_at, started_at, finished_at, duration_seconds, error,
                native_session_id, native_reopen_cmd, tool_version,
                input_tokens, cache_read_tokens, cache_write_tokens, output_tokens,
                reasoning_tokens, total_tokens, cost_usd
            FROM runs WHERE id = ?1
            "#,
            params![id],
            row_to_run,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn mark_run_running(
        &self,
        id: &str,
        test_slug_resolved: &str,
        project_dir: &str,
        log_path: &str,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            r#"
            UPDATE runs
            SET status = 'running',
                test_slug_resolved = ?2,
                project_dir = ?3,
                log_path = ?4,
                started_at = COALESCE(started_at, ?5),
                finished_at = NULL,
                error = NULL
            WHERE id = ?1
            "#,
            params![id, test_slug_resolved, project_dir, log_path, now],
        )?;
        Ok(())
    }

    pub fn finish_run(
        &self,
        id: &str,
        status: RunStatus,
        duration_seconds: u64,
        metrics: &RunMetrics,
        reopen_cmd: Option<&str>,
        error: Option<&str>,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            r#"
            UPDATE runs
            SET status = ?2,
                finished_at = ?3,
                duration_seconds = COALESCE(duration_seconds, 0) + ?4,
                error = ?5,
                native_session_id = COALESCE(?6, native_session_id),
                native_reopen_cmd = COALESCE(?7, native_reopen_cmd),
                tool_version = COALESCE(?8, tool_version),
                input_tokens = COALESCE(?9, input_tokens),
                cache_read_tokens = COALESCE(?10, cache_read_tokens),
                cache_write_tokens = COALESCE(?11, cache_write_tokens),
                output_tokens = COALESCE(?12, output_tokens),
                reasoning_tokens = COALESCE(?13, reasoning_tokens),
                total_tokens = COALESCE(?14, total_tokens),
                cost_usd = COALESCE(?15, cost_usd)
            WHERE id = ?1
            "#,
            params![
                id,
                status.as_str(),
                now,
                duration_seconds as i64,
                error,
                metrics.session_id,
                reopen_cmd,
                metrics.tool_version,
                metrics.input_tokens.map(|v| v as i64),
                metrics.cache_read_tokens.map(|v| v as i64),
                metrics.cache_write_tokens.map(|v| v as i64),
                metrics.output_tokens.map(|v| v as i64),
                metrics.reasoning_tokens.map(|v| v as i64),
                metrics.total_tokens.map(|v| v as i64),
                metrics.cost_usd,
            ],
        )?;
        Ok(())
    }

    pub fn backfill_run_metrics(
        &self,
        id: &str,
        metrics: &RunMetrics,
        reopen_cmd: Option<&str>,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            r#"
            UPDATE runs
            SET native_session_id = COALESCE(?2, native_session_id),
                native_reopen_cmd = COALESCE(?3, native_reopen_cmd),
                tool_version = COALESCE(?4, tool_version),
                input_tokens = COALESCE(?5, input_tokens),
                cache_read_tokens = COALESCE(?6, cache_read_tokens),
                cache_write_tokens = COALESCE(?7, cache_write_tokens),
                output_tokens = COALESCE(?8, output_tokens),
                reasoning_tokens = COALESCE(?9, reasoning_tokens),
                total_tokens = COALESCE(?10, total_tokens),
                cost_usd = COALESCE(?11, cost_usd)
            WHERE id = ?1
            "#,
            params![
                id,
                metrics.session_id,
                reopen_cmd,
                metrics.tool_version,
                metrics.input_tokens.map(|v| v as i64),
                metrics.cache_read_tokens.map(|v| v as i64),
                metrics.cache_write_tokens.map(|v| v as i64),
                metrics.output_tokens.map(|v| v as i64),
                metrics.reasoning_tokens.map(|v| v as i64),
                metrics.total_tokens.map(|v| v as i64),
                metrics.cost_usd,
            ],
        )?;
        Ok(())
    }

    pub fn delete_run(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM runs WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---------- Pricing Cache ----------

    pub fn replace_pricing_cache(&self, entries: &[PricingCacheEntry]) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM pricing_cache", [])?;
        {
            let mut stmt = tx.prepare(
                r#"
                INSERT INTO pricing_cache (
                    provider, model_id, display_name,
                    input_per_million, output_per_million,
                    cache_read_per_million, cache_write_per_million,
                    fetched_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                "#,
            )?;
            for e in entries {
                stmt.execute(params![
                    e.provider,
                    e.model_id,
                    e.display_name,
                    e.pricing.input_per_million,
                    e.pricing.output_per_million,
                    e.pricing.cache_read_per_million,
                    e.pricing.cache_write_per_million,
                    e.fetched_at,
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn lookup_pricing(&self, provider: &str, model_id: &str) -> Result<Option<ModelPricing>> {
        let conn = self.conn.lock().unwrap();
        // Exact match first
        let exact = conn
            .query_row(
                "SELECT input_per_million, output_per_million, cache_read_per_million, cache_write_per_million FROM pricing_cache WHERE lower(provider) = lower(?1) AND lower(model_id) = lower(?2)",
                params![provider, model_id],
                |row| {
                    Ok(ModelPricing {
                        input_per_million: row.get(0)?,
                        output_per_million: row.get(1)?,
                        cache_read_per_million: row.get(2)?,
                        cache_write_per_million: row.get(3)?,
                    })
                },
            )
            .optional()?;
        if exact.is_some() {
            return Ok(exact);
        }
        // Fallback: match by model_id across providers (e.g. openrouter/anthropic/claude-...)
        let suffix = model_id.rsplit('/').next().unwrap_or(model_id);
        conn.query_row(
            "SELECT input_per_million, output_per_million, cache_read_per_million, cache_write_per_million FROM pricing_cache WHERE lower(model_id) = lower(?1) OR lower(model_id) = lower(?2) LIMIT 1",
            params![model_id, suffix],
            |row| {
                Ok(ModelPricing {
                    input_per_million: row.get(0)?,
                    output_per_million: row.get(1)?,
                    cache_read_per_million: row.get(2)?,
                    cache_write_per_million: row.get(3)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn search_pricing_cache(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<PricingCacheEntry>> {
        let conn = self.conn.lock().unwrap();
        let pattern = format!("%{}%", query.trim().to_ascii_lowercase());
        let mut stmt = conn.prepare(
            r#"
            SELECT provider, model_id, display_name,
                   input_per_million, output_per_million,
                   cache_read_per_million, cache_write_per_million, fetched_at
            FROM pricing_cache
            WHERE lower(provider) LIKE ?1 OR lower(model_id) LIKE ?1 OR lower(display_name) LIKE ?1
            ORDER BY provider ASC, model_id ASC
            LIMIT ?2
            "#,
        )?;
        let rows = stmt.query_map(params![pattern, limit as i64], |row| {
            Ok(PricingCacheEntry {
                provider: row.get(0)?,
                model_id: row.get(1)?,
                display_name: row.get(2)?,
                pricing: ModelPricing {
                    input_per_million: row.get(3)?,
                    output_per_million: row.get(4)?,
                    cache_read_per_million: row.get(5)?,
                    cache_write_per_million: row.get(6)?,
                },
                fetched_at: row.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn pricing_cache_count(&self) -> Result<usize> {
        let conn = self.conn.lock().unwrap();
        let count: i64 =
            conn.query_row("SELECT COUNT(*) FROM pricing_cache", [], |row| row.get(0))?;
        Ok(count as usize)
    }
}

fn row_to_model(row: &rusqlite::Row<'_>) -> rusqlite::Result<Model> {
    let tool_str: String = row.get(3)?;
    let args_json: String = row.get(6)?;
    let pricing_json: Option<String> = row.get(7)?;
    Ok(Model {
        id: row.get(0)?,
        slug: row.get(1)?,
        display_name: row.get(2)?,
        tool: Tool::parse(&tool_str).unwrap_or(Tool::Opencode),
        provider: row.get(4)?,
        model_id: row.get(5)?,
        args: serde_json::from_str(&args_json).unwrap_or_default(),
        manual_pricing: pricing_json.and_then(|s| serde_json::from_str(&s).ok()),
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

fn row_to_test(row: &rusqlite::Row<'_>) -> rusqlite::Result<TestSpec> {
    let pre_json: String = row.get(5)?;
    let post_json: String = row.get(6)?;
    Ok(TestSpec {
        id: row.get(0)?,
        slug: row.get(1)?,
        display_name: row.get(2)?,
        environment_id: row.get(3)?,
        prompt: row.get(4)?,
        pre_steps: serde_json::from_str(&pre_json).unwrap_or_default(),
        post_steps: serde_json::from_str(&post_json).unwrap_or_default(),
        sort_order: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

fn row_to_run(row: &rusqlite::Row<'_>) -> rusqlite::Result<Run> {
    let tool_str: String = row.get(5)?;
    let status_str: String = row.get(9)?;
    Ok(Run {
        id: row.get(0)?,
        test_id: row.get(1)?,
        test_display_name: row.get(2)?,
        model_id: row.get(3)?,
        model_display_name: row.get(4)?,
        tool: Tool::parse(&tool_str).unwrap_or(Tool::Opencode),
        test_slug_resolved: row.get(6)?,
        project_dir: row.get(7)?,
        log_path: row.get(8)?,
        status: RunStatus::parse(&status_str).unwrap_or(RunStatus::Failed),
        queue_order: row.get(10)?,
        created_at: row.get(11)?,
        started_at: row.get(12)?,
        finished_at: row.get(13)?,
        duration_seconds: row.get::<_, Option<i64>>(14)?.map(|v| v.max(0) as u64),
        error: row.get(15)?,
        native_session_id: row.get(16)?,
        native_reopen_cmd: row.get(17)?,
        tool_version: row.get(18)?,
        input_tokens: row.get::<_, Option<i64>>(19)?.map(|v| v.max(0) as u64),
        cache_read_tokens: row.get::<_, Option<i64>>(20)?.map(|v| v.max(0) as u64),
        cache_write_tokens: row.get::<_, Option<i64>>(21)?.map(|v| v.max(0) as u64),
        output_tokens: row.get::<_, Option<i64>>(22)?.map(|v| v.max(0) as u64),
        reasoning_tokens: row.get::<_, Option<i64>>(23)?.map(|v| v.max(0) as u64),
        total_tokens: row.get::<_, Option<i64>>(24)?.map(|v| v.max(0) as u64),
        cost_usd: row.get(25)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn crud_and_interrupted_recovery() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(db.list_environments().unwrap().len(), 1);

        let model = db
            .upsert_model(Model {
                id: String::new(),
                slug: "opus-5-5".into(),
                display_name: "Opus 5.5".into(),
                tool: Tool::Claude,
                provider: "anthropic".into(),
                model_id: "claude-opus-5-5".into(),
                args: BTreeMap::new(),
                manual_pricing: None,
                created_at: String::new(),
                updated_at: String::new(),
            })
            .unwrap();

        let test = db
            .upsert_test(TestSpec {
                id: String::new(),
                slug: "web-arabic".into(),
                display_name: "اختبار الويب (عربي)".into(),
                environment_id: Some("env-empty".into()),
                prompt: "Build a site".into(),
                pre_steps: vec![],
                post_steps: vec![],
                sort_order: 0,
                created_at: String::new(),
                updated_at: String::new(),
            })
            .unwrap();

        let run = Run {
            id: "run-1".into(),
            test_id: test.id.clone(),
            test_display_name: test.display_name.clone(),
            model_id: model.id.clone(),
            model_display_name: model.display_name.clone(),
            tool: model.tool,
            test_slug_resolved: "web-arabic".into(),
            project_dir: "/tmp/opus-5-5/web-arabic".into(),
            log_path: "/tmp/opus-5-5/web-arabic/.automator-run.log".into(),
            status: RunStatus::Running,
            queue_order: 1,
            created_at: Utc::now().to_rfc3339(),
            started_at: Some(Utc::now().to_rfc3339()),
            finished_at: None,
            duration_seconds: None,
            error: None,
            native_session_id: None,
            native_reopen_cmd: None,
            tool_version: None,
            input_tokens: None,
            cache_read_tokens: None,
            cache_write_tokens: None,
            output_tokens: None,
            reasoning_tokens: None,
            total_tokens: None,
            cost_usd: None,
        };
        db.insert_run(&run).unwrap();
        let recovered = db.recover_interrupted_runs().unwrap();
        assert_eq!(recovered, 1);

        let updated = db.get_run("run-1").unwrap().unwrap();
        assert_eq!(updated.status, RunStatus::Interrupted);
        assert!(updated.status.needs_attention());
    }
}
