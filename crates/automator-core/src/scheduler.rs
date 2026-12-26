use crate::{
    adapters,
    db::Database,
    models::{Run, RunStatus, SchedulerEvent},
    paths, pricing, runner,
};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime},
};
use tokio::sync::{broadcast, oneshot};
use uuid::Uuid;

struct ActiveJob {
    cancel_tx: Option<oneshot::Sender<()>>,
}

#[derive(Clone)]
pub struct Scheduler {
    db: Database,
    active: Arc<Mutex<HashMap<String, ActiveJob>>>,
    shutting_down: Arc<AtomicBool>,
    events: broadcast::Sender<SchedulerEvent>,
}

impl Scheduler {
    pub fn new(db: Database) -> Self {
        let (events, _) = broadcast::channel(256);
        Self {
            db,
            active: Arc::new(Mutex::new(HashMap::new())),
            shutting_down: Arc::new(AtomicBool::new(false)),
            events,
        }
    }

    /// Marks any stale `running` runs as `interrupted` and attempts to recover
    /// their native session IDs and partial metrics from on-disk tool storage.
    pub fn recover_interrupted_runs(&self) -> Result<usize> {
        let count = self.db.recover_interrupted_runs()?;
        if let Ok(runs) = self.db.list_runs() {
            for run in runs {
                if run.status.needs_attention()
                    && run.native_session_id.is_none()
                    && !run.project_dir.is_empty()
                {
                    let _ = self.discover_and_save_session(&run);
                }
            }
        }
        Ok(count)
    }

    fn discover_and_save_session(&self, run: &Run) -> Option<String> {
        if run.project_dir.is_empty() {
            return None;
        }
        let project_dir = Path::new(&run.project_dir);
        let log_path = Path::new(&run.log_path);
        let model = self.db.get_model(&run.model_id).ok().flatten();
        let session_title = model
            .as_ref()
            .map(|m| format!("{}:{}", run.test_slug_resolved, m.slug))
            .unwrap_or_else(|| run.test_slug_resolved.clone());
        let since = run
            .started_at
            .as_deref()
            .or(Some(run.created_at.as_str()))
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| SystemTime::from(dt.with_timezone(&Utc)))
            .and_then(|t| t.checked_sub(Duration::from_secs(5)))
            .unwrap_or(SystemTime::UNIX_EPOCH);

        let mut metrics = adapters::discover_metrics(
            run.tool,
            project_dir,
            log_path,
            &session_title,
            since,
            run.native_session_id.as_deref(),
        );
        let sid = metrics.session_id.clone()?;

        if let Some(m) = model.as_ref() {
            let cached_pricing = self
                .db
                .lookup_pricing(&m.provider, &m.model_id)
                .ok()
                .flatten();
            pricing::apply_pricing(
                &mut metrics,
                m.manual_pricing.as_ref(),
                cached_pricing.as_ref(),
            );
        }
        let reopen_cmd = adapters::native_reopen_command(run.tool, project_dir, Some(&sid));
        let _ = self
            .db
            .backfill_run_metrics(&run.id, &metrics, Some(&reopen_cmd));
        Some(sid)
    }

    pub fn db(&self) -> &Database {
        &self.db
    }

    pub fn subscribe(&self) -> broadcast::Receiver<SchedulerEvent> {
        self.events.subscribe()
    }

    /// Enqueues `(test, model)` runs at the back of `التالي` (strict FIFO) and dispatches
    /// immediately if concurrency slots are available.
    pub fn enqueue_test(&self, test_id: &str, model_ids: &[String]) -> Result<Vec<String>> {
        let test = self
            .db
            .get_test(test_id)?
            .with_context(|| format!("test not found: {test_id}"))?;
        let mut created = Vec::new();
        for model_id in model_ids {
            let Some(model) = self.db.get_model(model_id)? else {
                continue;
            };
            let run_id = format!("run-{}", Uuid::new_v4());
            let queue_order = self.db.next_queue_order()?;
            let run = Run {
                id: run_id.clone(),
                test_id: test.id.clone(),
                test_display_name: test.display_name.clone(),
                model_id: model.id.clone(),
                model_display_name: model.display_name.clone(),
                tool: model.tool,
                test_slug_resolved: test.slug.clone(),
                project_dir: String::new(),
                log_path: String::new(),
                status: RunStatus::Queued,
                queue_order,
                created_at: Utc::now().to_rfc3339(),
                started_at: None,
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
            self.db.insert_run(&run)?;
            created.push(run_id);
        }
        let _ = self.events.send(SchedulerEvent::RunsChanged);
        self.dispatch();
        Ok(created)
    }

    /// Dispatches eligible queued runs up to the global `max_concurrency` cap.
    pub fn dispatch(&self) {
        if self.shutting_down.load(Ordering::SeqCst) {
            return;
        }
        let Ok(settings) = self.db.get_settings() else {
            return;
        };
        let max_conc = settings.max_concurrency.max(1);
        let Ok(runs) = self.db.list_runs() else {
            return;
        };
        let queued: Vec<Run> = runs
            .into_iter()
            .filter(|r| r.status == RunStatus::Queued)
            .collect();

        let mut to_spawn = Vec::new();
        {
            let mut active = self.active.lock().unwrap();

            for run in queued {
                if active.len() >= max_conc {
                    break;
                }
                if active.contains_key(&run.id) {
                    continue;
                }
                let (cancel_tx, cancel_rx) = oneshot::channel();
                active.insert(
                    run.id.clone(),
                    ActiveJob {
                        cancel_tx: Some(cancel_tx),
                    },
                );
                to_spawn.push((run, cancel_rx));
            }
        }

        let root = paths::expand_path(&settings.benchmarks_root);
        for (run, cancel_rx) in to_spawn {
            let sched = self.clone();
            let root = root.clone();
            tokio::spawn(async move {
                sched.run_fresh_job(run, root, cancel_rx).await;
            });
        }
    }

    async fn run_fresh_job(
        &self,
        run: Run,
        root: PathBuf,
        cancel_rx: oneshot::Receiver<()>,
    ) {
        let test = match self.db.get_test(&run.test_id) {
            Ok(Some(t)) => t,
            _ => {
                self.finish_and_release(
                    &run.id,
                    RunStatus::Failed,
                    0,
                    &Default::default(),
                    None,
                    Some("test not found"),
                );
                return;
            }
        };
        let model = match self.db.get_model(&run.model_id) {
            Ok(Some(m)) => m,
            _ => {
                self.finish_and_release(
                    &run.id,
                    RunStatus::Failed,
                    0,
                    &Default::default(),
                    None,
                    Some("model not found"),
                );
                return;
            }
        };
        let env = test
            .environment_id
            .as_deref()
            .and_then(|eid| self.db.get_environment(eid).ok().flatten());

        let (resolved_slug, project_dir) =
            match paths::reserve_benchmark_dir(&root, &model.slug, &test.slug) {
                Ok(v) => v,
                Err(e) => {
                    self.finish_and_release(
                        &run.id,
                        RunStatus::Failed,
                        0,
                        &Default::default(),
                        None,
                        Some(&format!("path error: {e:#}")),
                    );
                    return;
                }
            };
        let log_path = paths::run_log_path(&run.id)
            .unwrap_or_else(|_| project_dir.join(".automator-run.log"));
        let _ = self.db.mark_run_running(
            &run.id,
            &resolved_slug,
            &project_dir.display().to_string(),
            &log_path.display().to_string(),
        );
        let _ = self.events.send(SchedulerEvent::RunsChanged);

        let session_title = format!("{}:{}", resolved_slug, model.slug);
        let outcome = runner::execute_fresh(
            &self.db,
            &run.id,
            &test,
            env.as_ref(),
            &model,
            &project_dir,
            &log_path,
            &session_title,
            cancel_rx,
            &self.events,
        )
        .await;

        self.finish_and_release(
            &run.id,
            outcome.status,
            outcome.duration_seconds,
            &outcome.metrics,
            Some(&outcome.reopen_cmd),
            outcome.error.as_deref(),
        );
    }

    pub fn stop_run(&self, run_id: &str) -> Result<()> {
        let mut active = self.active.lock().unwrap();
        if let Some(job) = active.get_mut(run_id) {
            if let Some(tx) = job.cancel_tx.take() {
                let _ = tx.send(());
            }
        }
        Ok(())
    }

    pub fn stop_all(&self) {
        let mut active = self.active.lock().unwrap();
        for job in active.values_mut() {
            if let Some(tx) = job.cancel_tx.take() {
                let _ = tx.send(());
            }
        }
    }

    /// Stops all active runs without dispatching further queued runs, and waits up to
    /// `timeout` for child processes to terminate and persist their session IDs.
    pub async fn shutdown(&self, timeout: Duration) {
        self.shutting_down.store(true, Ordering::SeqCst);
        self.stop_all();
        let deadline = tokio::time::Instant::now() + timeout;
        while tokio::time::Instant::now() < deadline {
            if self.active.lock().unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    /// Continues a stopped/failed/interrupted run in its existing project directory.
    pub fn continue_run(&self, run_id: &str) -> Result<()> {
        let run = self
            .db
            .get_run(run_id)?
            .with_context(|| format!("run not found: {run_id}"))?;
        if !run.status.needs_attention() {
            anyhow::bail!("run is not in a resumable state");
        }
        let session_id = run
            .native_session_id
            .clone()
            .filter(|s| !s.is_empty())
            .or_else(|| self.discover_and_save_session(&run))
            .with_context(|| "لا يوجد معرّف جلسة محفوظ لهذا التشغيل — جرّب إعادة المحاولة")?;

        let settings = self.db.get_settings()?;
        let max_conc = settings.max_concurrency.max(1);

        let cancel_rx = {
            let mut active = self.active.lock().unwrap();
            if active.contains_key(&run.id) {
                anyhow::bail!("هذا الاختبار قيد التشغيل حالياً");
            }
            if active.len() >= max_conc {
                anyhow::bail!("تم بلوغ الحد الأقصى للتشغيل المتزامن");
            }
            let (cancel_tx, cancel_rx) = oneshot::channel();
            active.insert(
                run.id.clone(),
                ActiveJob {
                    cancel_tx: Some(cancel_tx),
                },
            );
            cancel_rx
        };

        let _ = self.db.mark_run_running(
            &run.id,
            &run.test_slug_resolved,
            &run.project_dir,
            &run.log_path,
        );
        let _ = self.events.send(SchedulerEvent::RunsChanged);

        let sched = self.clone();
        tokio::spawn(async move {
            let model = match sched.db.get_model(&run.model_id) {
                Ok(Some(m)) => m,
                _ => {
                    sched.finish_and_release(
                        &run.id,
                        RunStatus::Failed,
                        0,
                        &Default::default(),
                        None,
                        Some("model not found"),
                    );
                    return;
                }
            };
            let project_dir = PathBuf::from(&run.project_dir);
            let log_path = PathBuf::from(&run.log_path);
            let session_title = format!("{}:{}", run.test_slug_resolved, model.slug);
            let env = sched
                .db
                .get_test(&run.test_id)
                .ok()
                .flatten()
                .and_then(|t| t.environment_id)
                .and_then(|eid| sched.db.get_environment(&eid).ok().flatten());

            let outcome = runner::execute_continue(
                &sched.db,
                &run.id,
                env.as_ref(),
                &model,
                &project_dir,
                &log_path,
                &session_title,
                &session_id,
                cancel_rx,
                &sched.events,
            )
            .await;

            sched.finish_and_release(
                &run.id,
                outcome.status,
                outcome.duration_seconds,
                &outcome.metrics,
                Some(&outcome.reopen_cmd),
                outcome.error.as_deref(),
            );
        });
        Ok(())
    }

    pub fn retry_run(&self, run_id: &str) -> Result<Vec<String>> {
        let run = self
            .db
            .get_run(run_id)?
            .with_context(|| format!("run not found: {run_id}"))?;
        self.enqueue_test(&run.test_id, &[run.model_id])
    }

    pub fn remove_queued(&self, run_id: &str) -> Result<()> {
        if let Some(run) = self.db.get_run(run_id)? {
            if run.status == RunStatus::Queued {
                self.db.delete_run(run_id)?;
                let _ = self.events.send(SchedulerEvent::RunsChanged);
            }
        }
        Ok(())
    }

    pub fn delete_run(&self, run_id: &str, delete_files: bool) -> Result<()> {
        let Some(run) = self.db.get_run(run_id)? else {
            return Ok(());
        };
        if run.status == RunStatus::Running {
            anyhow::bail!("لا يمكن حذف اختبار قيد التشغيل — أوقفه أولاً");
        }
        if delete_files && !run.project_dir.is_empty() {
            let p = PathBuf::from(&run.project_dir);
            if p.exists() {
                let _ = fs::remove_dir_all(&p);
            }
        }
        self.db.delete_run(run_id)?;
        let _ = self.events.send(SchedulerEvent::RunsChanged);
        Ok(())
    }

    fn finish_and_release(
        &self,
        run_id: &str,
        status: RunStatus,
        duration_seconds: u64,
        metrics: &crate::models::RunMetrics,
        reopen_cmd: Option<&str>,
        error: Option<&str>,
    ) {
        let _ = self.db.finish_run(
            run_id,
            status,
            duration_seconds,
            metrics,
            reopen_cmd,
            error,
        );
        {
            let mut active = self.active.lock().unwrap();
            active.remove(run_id);
        }
        let _ = self.events.send(SchedulerEvent::RunsChanged);
        self.dispatch();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Model, TestSpec, Tool};
    use std::collections::BTreeMap;

    #[test]
    fn queued_runs_preserve_strict_fifo_order() {
        let db = Database::open_in_memory().unwrap();
        let m = db
            .upsert_model(Model {
                id: String::new(),
                slug: "m1".into(),
                display_name: "Model 1".into(),
                tool: Tool::Claude,
                provider: "anthropic".into(),
                model_id: "claude".into(),
                args: BTreeMap::new(),
                manual_pricing: None,
                created_at: String::new(),
                updated_at: String::new(),
            })
            .unwrap();
        let t1 = db
            .upsert_test(TestSpec {
                id: String::new(),
                slug: "t1".into(),
                display_name: "Test 1".into(),
                environment_id: None,
                prompt: "hi".into(),
                pre_steps: vec![],
                post_steps: vec![],
                sort_order: 0,
                created_at: String::new(),
                updated_at: String::new(),
            })
            .unwrap();
        let t2 = db
            .upsert_test(TestSpec {
                id: String::new(),
                slug: "t2".into(),
                display_name: "Test 2".into(),
                environment_id: None,
                prompt: "hi2".into(),
                pre_steps: vec![],
                post_steps: vec![],
                sort_order: 1,
                created_at: String::new(),
                updated_at: String::new(),
            })
            .unwrap();

        for (rid, test) in [("r1", &t1), ("r2", &t2), ("r3", &t1)] {
            let queue_order = db.next_queue_order().unwrap();
            db.insert_run(&Run {
                id: rid.into(),
                test_id: test.id.clone(),
                test_display_name: test.display_name.clone(),
                model_id: m.id.clone(),
                model_display_name: m.display_name.clone(),
                tool: m.tool,
                test_slug_resolved: test.slug.clone(),
                project_dir: String::new(),
                log_path: String::new(),
                status: RunStatus::Queued,
                queue_order,
                created_at: Utc::now().to_rfc3339(),
                started_at: None,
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
            })
            .unwrap();
        }

        let listed: Vec<String> = db.list_runs().unwrap().into_iter().map(|r| r.id).collect();
        assert_eq!(listed, vec!["r1", "r2", "r3"]);
    }

    #[test]
    fn recover_interrupted_runs_backfills_session_id_from_disk() {
        let tmp = tempfile::tempdir().unwrap();
        let project_dir = tmp.path().join("proj");
        fs::create_dir_all(&project_dir).unwrap();
        let log_path = tmp.path().join("run.log");
        fs::write(
            &log_path,
            r#"{"event":"step_update","step_update":{"conversation_id":"conv-recovered-123","step_index":1,"state":"DONE","usage":{"input_tokens":100,"output_tokens":50}}}"#,
        )
        .unwrap();

        let db = Database::open_in_memory().unwrap();
        let m = db
            .upsert_model(Model {
                id: String::new(),
                slug: "g1".into(),
                display_name: "Gemini".into(),
                tool: Tool::Agy,
                provider: "google".into(),
                model_id: "gemini".into(),
                args: BTreeMap::new(),
                manual_pricing: None,
                created_at: String::new(),
                updated_at: String::new(),
            })
            .unwrap();
        let t = db
            .upsert_test(TestSpec {
                id: String::new(),
                slug: "t1".into(),
                display_name: "T1".into(),
                environment_id: None,
                prompt: "hi".into(),
                pre_steps: vec![],
                post_steps: vec![],
                sort_order: 0,
                created_at: String::new(),
                updated_at: String::new(),
            })
            .unwrap();
        let now = Utc::now().to_rfc3339();
        db.insert_run(&Run {
            id: "run-crash".into(),
            test_id: t.id,
            test_display_name: t.display_name,
            model_id: m.id,
            model_display_name: m.display_name,
            tool: Tool::Agy,
            test_slug_resolved: "t1".into(),
            project_dir: project_dir.display().to_string(),
            log_path: log_path.display().to_string(),
            status: RunStatus::Running,
            queue_order: 0,
            created_at: now.clone(),
            started_at: Some(now),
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
        })
        .unwrap();

        let sched = Scheduler::new(db.clone());
        assert_eq!(sched.recover_interrupted_runs().unwrap(), 1);
        let recovered = db.get_run("run-crash").unwrap().unwrap();
        assert_eq!(recovered.status, RunStatus::Interrupted);
        assert_eq!(
            recovered.native_session_id.as_deref(),
            Some("conv-recovered-123")
        );
        assert!(
            recovered
                .native_reopen_cmd
                .as_deref()
                .unwrap_or("")
                .contains("conv-recovered-123")
        );
        assert_eq!(recovered.input_tokens, Some(100));
        assert_eq!(recovered.output_tokens, Some(50));
    }
}
