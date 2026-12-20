use automator_core::{
    db::Database,
    models::{Model, RunStatus, TestSpec, Tool},
    pricing,
    scheduler::Scheduler,
};
use serde_json::json;
use std::{collections::BTreeMap, path::Path, time::Duration};

async fn wait_for_terminal(db: &Database, run_id: &str, timeout_secs: u64) -> automator_core::models::Run {
    let deadline = std::time::Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        let run = db.get_run(run_id).unwrap().expect("run exists");
        if run.status.is_terminal() {
            return run;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for run {run_id} (last status: {:?})",
            run.status
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

#[tokio::test]
#[ignore]
async fn live_models_dev_sync() {
    let db = Database::open_in_memory().unwrap();
    let count = pricing::sync_models_dev(&db).await.expect("models.dev sync");
    println!("Synced {count} models from models.dev");
    assert!(count > 100, "expected >100 models, got {count}");

    let settings = db.get_settings().unwrap();
    assert!(settings.pricing_last_synced_at.is_some());

    let search = db.search_pricing_cache("claude", 5).unwrap();
    println!("Sample claude matches: {:?}", search.iter().map(|e| (&e.provider, &e.model_id, e.pricing.input_per_million)).collect::<Vec<_>>());
    assert!(!search.is_empty());
}

#[tokio::test]
#[ignore]
async fn live_claude_opus_full_lifecycle() {
    let tmp = tempfile::tempdir().unwrap();
    let db = Database::open(tmp.path().join("test.db")).unwrap();
    let count = pricing::sync_models_dev(&db).await.unwrap_or(0);
    println!("Pricing cache count: {count}");

    let mut settings = db.get_settings().unwrap();
    settings.benchmarks_root = tmp.path().join("benchmarks").display().to_string();
    settings.max_concurrency = 2;
    db.save_settings(&settings).unwrap();

    let mut args = BTreeMap::new();
    args.insert("effort".into(), json!("low"));
    args.insert("dangerously_skip_permissions".into(), json!(true));

    let model = db
        .upsert_model(Model {
            id: String::new(),
            slug: "opus-5.5".into(),
            display_name: "Opus 5.5".into(),
            tool: Tool::Claude,
            provider: "anthropic".into(),
            model_id: "claude-opus-5-5".into(),
            args,
            manual_pricing: Some(automator_core::models::ModelPricing {
                input_per_million: 5.0,
                output_per_million: 25.0,
                cache_read_per_million: 0.5,
                cache_write_per_million: 6.25,
            }),
            created_at: String::new(),
            updated_at: String::new(),
        })
        .unwrap();

    let test = db
        .upsert_test(TestSpec {
            id: String::new(),
            slug: "smoke-test".into(),
            display_name: "اختبار دخان".into(),
            environment_id: Some("env-empty".into()),
            prompt: "Create a file named hello.txt containing exactly 'automator-v2-ok' and nothing else. Reply 'done'.".into(),
            pre_steps: vec![],
            post_steps: vec![],
            sort_order: 0,
            created_at: String::new(),
            updated_at: String::new(),
        })
        .unwrap();

    let sched = Scheduler::new(db.clone());

    // 1. First live run + verify model-first path, git baseline, file output, session_id & metrics
    let ids = sched.enqueue_test(&test.id, &[model.id.clone()], true).unwrap();
    let r1 = wait_for_terminal(&db, &ids[0], 180).await;
    println!("Claude run 1: status={:?} dur={:?}s session={:?} in={:?} out={:?} cache_r={:?} cost={:?} err={:?}",
        r1.status, r1.duration_seconds, r1.native_session_id, r1.input_tokens, r1.output_tokens, r1.cache_read_tokens, r1.cost_usd, r1.error);
    assert_eq!(r1.status, RunStatus::Done, "run 1 failed: {:?}", r1.error);
    assert_eq!(r1.test_slug_resolved, "smoke-test");
    assert!(Path::new(&r1.project_dir).ends_with("opus-5.5/smoke-test"));
    assert!(Path::new(&r1.project_dir).join(".git").exists());
    assert!(Path::new(&r1.project_dir).join("hello.txt").exists());
    assert!(r1.native_session_id.is_some(), "expected Claude session_id");
    assert!(r1.total_tokens.unwrap_or(0) > 0, "expected parsed Claude tokens");
    assert!(r1.cost_usd.unwrap_or(0.0) > 0.0, "expected computed USD cost");

    // 2. Second run verifies test-id auto-suffixing without touching model folder
    let ids2 = sched.enqueue_test(&test.id, &[model.id.clone()], true).unwrap();
    let r2 = wait_for_terminal(&db, &ids2[0], 180).await;
    println!("Claude run 2: status={:?} dir={}", r2.status, r2.project_dir);
    assert_eq!(r2.status, RunStatus::Done, "run 2 failed: {:?}", r2.error);
    assert_eq!(r2.test_slug_resolved, "smoke-test-v2");
    assert!(Path::new(&r2.project_dir).ends_with("opus-5.5/smoke-test-v2"));

    // 3. Continue an existing session (simulating a stopped run resumed via تحتاج متابعة)
    db.finish_run(
        &r1.id,
        RunStatus::Stopped,
        0,
        &Default::default(),
        r1.native_reopen_cmd.as_deref(),
        None,
    )
    .unwrap();
    sched.continue_run(&r1.id).unwrap();
    let r1_resumed = wait_for_terminal(&db, &r1.id, 180).await;
    println!(
        "Claude resumed: status={:?} session={:?} tokens={:?} cost={:?}",
        r1_resumed.status, r1_resumed.native_session_id, r1_resumed.total_tokens, r1_resumed.cost_usd
    );
    assert_eq!(r1_resumed.status, RunStatus::Done);
    assert_eq!(r1_resumed.native_session_id, r1.native_session_id);
}
