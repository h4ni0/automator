mod log_format;
mod state;
mod theme;
mod views;

use automator_core::{
    db::Database,
    models::SchedulerEvent,
    paths,
    scheduler::Scheduler,
};
use rune::{App, AppSpec};
use state::AppState;
use std::sync::Arc;

fn main() -> anyhow::Result<()> {
    let is_snap = std::env::args().any(|a| a == "--snap" || a == "--scene");
    let db_path = paths::default_db_path()?;
    let db = Database::open(&db_path)?;

    let rt = Arc::new(tokio::runtime::Runtime::new()?);
    let scheduler = Scheduler::new(db.clone());
    if !is_snap {
        let _ = scheduler.recover_interrupted_runs();
    }

    let mut spec = AppSpec::new("Automator", (1280.0, 800.0), || unreachable!(), views::root_view);
    spec.on_key = Some(views::handle_global_key);
    spec.scenes = &[
        ("default", |_| {}),
        ("test-editor", |s: &mut AppState| {
            let first = s.tests.first().map(|t| t.id.clone());
            s.open_test_editor(first.as_deref());
        }),
        ("run-details", |s: &mut AppState| {
            let run_id = s
                .done_runs()
                .first()
                .map(|r| r.id.clone())
                .or_else(|| s.runs.first().map(|r| r.id.clone()));
            if let Some(run_id) = run_id {
                s.active_modal = state::ActiveModal::RunDetails {
                    run_id,
                    confirm_delete: false,
                };
            }
        }),
        ("settings", |s: &mut AppState| {
            s.open_settings(state::SettingsTab::Models);
        }),
        ("shortcuts", |s: &mut AppState| {
            s.active_modal = state::ActiveModal::Shortcuts;
        }),
    ];
    let app = App::new(spec);
    let handle = app.handle();

    // Bridge scheduler events + 1s live timer into Rune UI
    let mut rx = scheduler.subscribe();
    let event_handle = handle.clone();
    rt.spawn(async move {
        loop {
            match rx.recv().await {
                Ok(SchedulerEvent::RunsChanged) => {
                    event_handle.update(|s, _tx| s.reload_all());
                }
                Ok(SchedulerEvent::LogAppended { run_id, chunk }) => {
                    event_handle.update(move |s, _tx| {
                        let entry = s.live_logs.entry(run_id).or_default();
                        entry.push_str(&chunk);
                        if entry.len() > 200_000 {
                            let trim = entry.len() - 150_000;
                            entry.drain(..trim);
                        }
                    });
                }
                Ok(SchedulerEvent::Error(msg)) => {
                    event_handle.update(move |s, _tx| s.set_toast(msg));
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    event_handle.update(|s, _tx| s.reload_all());
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    // Periodic 1s tick only refreshes UI when runs are active (zero redraws when idle)
    let timer_handle = handle.clone();
    rt.spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(1));
        loop {
            interval.tick().await;
            timer_handle.update_if(|s, _tx| {
                if s.running_runs().is_empty() {
                    false
                } else {
                    s.tick_epoch = s.tick_epoch.wrapping_add(1);
                    true
                }
            });
        }
    });

    let init_handle = handle.clone();
    let ready_handle = handle.clone();
    let ready_sched = scheduler.clone();
    let ready_rt = rt.clone();
    let init_db = db.clone();
    let init_sched = scheduler.clone();
    let init_rt = rt.clone();

    app.init(move || AppState::new(init_db, init_sched, init_rt, Some(init_handle)))
        .on_ready(move |_| {
            ready_handle.update(|_s, tx| {
                tx.set_font_families(theme::FONT_SANS, theme::FONT_MONO);
                tx.instant();
            });
            if !is_snap {
                let _guard = ready_rt.enter();
                ready_sched.dispatch();
            }
        })
        .run();

    rt.block_on(scheduler.shutdown(std::time::Duration::from_secs(2)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use automator_core::models::{Model, Run, RunStatus, TestSpec, Tool};
    use chrono::Utc;
    use rune::{Env, Key, KeyEvent, Mods, Runtime};
    use std::collections::BTreeMap;

    fn sample_state() -> AppState {
        let db = Database::open_in_memory().unwrap();
        let m1 = db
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
        let m2 = db
            .upsert_model(Model {
                id: String::new(),
                slug: "gemini-neon".into(),
                display_name: "Gemini Neon".into(),
                tool: Tool::Agy,
                provider: "google".into(),
                model_id: "gemini-4-neon".into(),
                args: BTreeMap::new(),
                manual_pricing: None,
                created_at: String::new(),
                updated_at: String::new(),
            })
            .unwrap();

        let mut settings = db.get_settings().unwrap();
        settings.active_model_ids = vec![m1.id.clone(), m2.id.clone()];
        db.save_settings(&settings).unwrap();

        let t1 = db
            .upsert_test(TestSpec {
                id: String::new(),
                slug: "web-5-designs".into(),
                display_name: "اختبار الويب (5 تصاميم)".into(),
                environment_id: Some("env-empty".into()),
                prompt: "Build 5 designs".into(),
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
                slug: "web-arabic".into(),
                display_name: "اختبار الويب (عربي)".into(),
                environment_id: Some("env-empty".into()),
                prompt: "Build an Arabic site".into(),
                pre_steps: vec![],
                post_steps: vec![],
                sort_order: 1,
                created_at: String::new(),
                updated_at: String::new(),
            })
            .unwrap();

        let now = Utc::now().to_rfc3339();
        for (id, status, test, model) in [
            ("r-run", RunStatus::Running, &t1, &m1),
            ("r-q", RunStatus::Queued, &t2, &m1),
            ("r-done", RunStatus::Done, &t2, &m2),
            ("r-stop", RunStatus::Stopped, &t1, &m2),
        ] {
            db.insert_run(&Run {
                id: id.into(),
                test_id: test.id.clone(),
                test_display_name: test.display_name.clone(),
                model_id: model.id.clone(),
                model_display_name: model.display_name.clone(),
                tool: model.tool,
                test_slug_resolved: test.slug.clone(),
                project_dir: format!("/tmp/benchmarks/{}/{}", model.slug, test.slug),
                log_path: String::new(),
                status,
                queue_order: 1,
                created_at: now.clone(),
                started_at: Some(now.clone()),
                finished_at: (status != RunStatus::Running && status != RunStatus::Queued)
                    .then(|| now.clone()),
                duration_seconds: Some(95),
                error: None,
                native_session_id: Some("ses_123".into()),
                native_reopen_cmd: None,
                tool_version: None,
                input_tokens: Some(12000),
                cache_read_tokens: Some(40000),
                cache_write_tokens: None,
                output_tokens: Some(3200),
                reasoning_tokens: Some(1500),
                total_tokens: Some(56700),
                cost_usd: Some(0.42),
            })
            .unwrap();
        }

        let rt = Arc::new(tokio::runtime::Runtime::new().unwrap());
        let sched = Scheduler::new(db.clone());
        AppState::new(db, sched, rt, None)
    }

    #[test]
    fn headless_rtl_dashboard_renders_all_columns_and_modals() {
        let mut rt = Runtime::new(
            sample_state(),
            views::root_view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.on_key = Some(views::handle_global_key);
        rt.update(|_, tx| tx.set_font_families(theme::FONT_SANS, theme::FONT_MONO));
        rt.frame(0.0);

        // Verify all 3 columns and sections exist
        assert!(rt.find("col-tests").is_some());
        assert!(rt.find("col-active").is_some());
        assert!(rt.find("col-results").is_some());
        assert!(rt.find("section-queued").is_some());
        assert!(rt.find("section-attention").is_some());

        // Verify RTL ordering: right column (tests) has greater X than left column (results)
        let (tests_x, _) = rt.find("col-tests").unwrap();
        let (results_x, _) = rt.find("col-results").unwrap();
        assert!(
            tests_x > results_x,
            "expected RTL layout (tests_x={tests_x} > results_x={results_x})"
        );

        // Open Shortcuts modal with `?` and dismiss with `Esc`
        rt.key(KeyEvent {
            key: Key::Text("?".into()),
            mods: Mods::default(),
        });
        rt.frame(0.0);
        assert!(rt.find("modal-shortcuts").is_some());

        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(0.0);
        assert!(rt.find("modal-shortcuts").is_none());

        // Open Settings modal with `,`
        rt.key(KeyEvent {
            key: Key::Text(",".into()),
            mods: Mods::default(),
        });
        rt.frame(0.0);
        assert!(rt.find("modal-settings").is_some());

        // Zoom in with Ctrl+'+' and zoom out with Ctrl+'-'
        rt.key(KeyEvent {
            key: Key::Command('+'),
            mods: Mods {
                ctrl: true,
                ..Mods::default()
            },
        });
        rt.frame(0.0);
        assert!((rt.state.settings.ui_zoom - 1.1).abs() < 0.01);

        rt.key(KeyEvent {
            key: Key::Command('-'),
            mods: Mods {
                ctrl: true,
                ..Mods::default()
            },
        });
        rt.frame(0.0);
        assert!((rt.state.settings.ui_zoom - 1.0).abs() < 0.01);

        // Removing a model hides its finished/queued/attention runs, while keeping running runs visible
        let m2_id = rt
            .state
            .models
            .iter()
            .find(|m| m.slug == "gemini-neon")
            .unwrap()
            .id
            .clone();
        assert_eq!(rt.state.done_runs().len(), 1);
        assert_eq!(rt.state.attention_runs().len(), 1);
        rt.update(move |s, _| s.toggle_active_model(&m2_id));
        assert_eq!(rt.state.done_runs().len(), 0);
        assert_eq!(rt.state.attention_runs().len(), 0);
        assert_eq!(rt.state.running_runs().len(), 1);
    }
}
