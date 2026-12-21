use crate::{
    adapters,
    db::Database,
    models::{Environment, Model, RunMetrics, RunStatus, SchedulerEvent, TestSpec},
    paths, pricing,
};
use anyhow::{Context, Result};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
    process::Stdio,
    time::Instant,
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    sync::{broadcast, oneshot},
};

pub struct RunOutcome {
    pub status: RunStatus,
    pub duration_seconds: u64,
    pub metrics: RunMetrics,
    pub reopen_cmd: String,
    pub error: Option<String>,
}

pub async fn execute_fresh(
    db: &Database,
    run_id: &str,
    test: &TestSpec,
    env: Option<&Environment>,
    model: &Model,
    project_dir: &Path,
    log_path: &Path,
    session_title: &str,
    mut cancel_rx: oneshot::Receiver<()>,
    events: &broadcast::Sender<SchedulerEvent>,
) -> RunOutcome {
    let started = Instant::now();
    let reopen_cmd = adapters::native_reopen_command(model.tool, project_dir, None);

    if let Err(e) = fs::create_dir_all(project_dir) {
        return RunOutcome {
            status: RunStatus::Failed,
            duration_seconds: 0,
            metrics: RunMetrics::default(),
            reopen_cmd,
            error: Some(format!("failed to create project dir: {e:#}")),
        };
    }

    append_log(
        log_path,
        run_id,
        events,
        &format!("=== Automator run {run_id} ({}) ===\n", model.display_name),
    );

    let env_vars: BTreeMap<String, String> = env
        .map(|e| e.env_vars.clone())
        .unwrap_or_default();

    // 1. Environment setup steps (live streamed, non-interactive, cancellable)
    if let Some(environment) = env {
        for step in &environment.steps {
            if step.trim().is_empty() {
                continue;
            }
            append_log(log_path, run_id, events, &format!("$ {step}\n"));
            match run_shell_with_cancel(
                project_dir,
                step,
                &env_vars,
                log_path,
                run_id,
                &mut cancel_rx,
                events,
            )
            .await
            {
                Ok(ProcessExit::Exited(0)) => {}
                Ok(ProcessExit::Stopped) => {
                    return RunOutcome {
                        status: RunStatus::Stopped,
                        duration_seconds: started.elapsed().as_secs(),
                        metrics: RunMetrics::default(),
                        reopen_cmd,
                        error: None,
                    };
                }
                Ok(ProcessExit::Exited(code)) => {
                    return RunOutcome {
                        status: RunStatus::Failed,
                        duration_seconds: started.elapsed().as_secs(),
                        metrics: RunMetrics::default(),
                        reopen_cmd,
                        error: Some(format!("environment step failed ({code}): {step}")),
                    };
                }
                Err(e) => {
                    return RunOutcome {
                        status: RunStatus::Failed,
                        duration_seconds: started.elapsed().as_secs(),
                        metrics: RunMetrics::default(),
                        reopen_cmd,
                        error: Some(format!("environment step error: {e:#}")),
                    };
                }
            }
        }
    }

    // 2. Test pre steps (live streamed, non-interactive, cancellable)
    for step in &test.pre_steps {
        if step.trim().is_empty() {
            continue;
        }
        append_log(log_path, run_id, events, &format!("$ {step}\n"));
        match run_shell_with_cancel(
            project_dir,
            step,
            &env_vars,
            log_path,
            run_id,
            &mut cancel_rx,
            events,
        )
        .await
        {
            Ok(ProcessExit::Exited(0)) => {}
            Ok(ProcessExit::Stopped) => {
                return RunOutcome {
                    status: RunStatus::Stopped,
                    duration_seconds: started.elapsed().as_secs(),
                    metrics: RunMetrics::default(),
                    reopen_cmd,
                    error: None,
                };
            }
            Ok(ProcessExit::Exited(code)) => {
                return RunOutcome {
                    status: RunStatus::Failed,
                    duration_seconds: started.elapsed().as_secs(),
                    metrics: RunMetrics::default(),
                    reopen_cmd,
                    error: Some(format!("pre step failed ({code}): {step}")),
                };
            }
            Err(e) => {
                return RunOutcome {
                    status: RunStatus::Failed,
                    duration_seconds: started.elapsed().as_secs(),
                    metrics: RunMetrics::default(),
                    reopen_cmd,
                    error: Some(format!("pre step error: {e:#}")),
                };
            }
        }
    }

    // 3. Git baseline commit
    if let Err(e) = git_baseline(project_dir).await {
        append_log(
            log_path,
            run_id,
            events,
            &format!("[warn] git baseline failed: {e:#}\n"),
        );
    }

    // 4. Write prompt file outside project_dir and spawn agent
    let prompt_path = paths::run_prompt_path(run_id)
        .unwrap_or_else(|_| project_dir.join(".automator-prompt.md"));
    let _ = fs::write(&prompt_path, &test.prompt);

    let built = adapters::build_run_command(
        model,
        project_dir,
        &prompt_path,
        &test.prompt,
        session_title,
    );

    append_log(
        log_path,
        run_id,
        events,
        &format!("> {} {}\n", built.program, built.args.join(" ")),
    );

    let exec_result = run_process_with_cancel(
        &built.program,
        &built.args,
        built.stdin_null,
        project_dir,
        &env_vars,
        log_path,
        run_id,
        &mut cancel_rx,
        events,
    )
    .await;

    cleanup_playwright_sessions(project_dir).await;

    let mut metrics =
        adapters::collect_metrics(model.tool, project_dir, log_path, session_title, started, None)
            .await;
    let cached_pricing = db
        .lookup_pricing(&model.provider, &model.model_id)
        .ok()
        .flatten();
    pricing::apply_pricing(
        &mut metrics,
        model.manual_pricing.as_ref(),
        cached_pricing.as_ref(),
    );
    let reopen_cmd =
        adapters::native_reopen_command(model.tool, project_dir, metrics.session_id.as_deref());

    let (status, mut error) = match exec_result {
        Ok(ProcessExit::Exited(0)) => (RunStatus::Done, None),
        Ok(ProcessExit::Exited(code)) => (
            RunStatus::Failed,
            Some(format!("agent exited with status {code}")),
        ),
        Ok(ProcessExit::Stopped) => (RunStatus::Stopped, None),
        Err(e) => (
            RunStatus::Failed,
            Some(format!("failed to launch {}: {e:#}", built.program)),
        ),
    };

    // 5. Post steps (skipped if stopped)
    if status != RunStatus::Stopped {
        for step in &test.post_steps {
            if step.trim().is_empty() {
                continue;
            }
            append_log(log_path, run_id, events, &format!("$ {step}\n"));
            if let Ok(ProcessExit::Exited(code)) = run_shell_with_cancel(
                project_dir,
                step,
                &env_vars,
                log_path,
                run_id,
                &mut cancel_rx,
                events,
            )
            .await
            {
                if code != 0 {
                    let msg = format!("post step failed ({code}): {step}");
                    error = Some(match error {
                        Some(prev) => format!("{prev}; {msg}"),
                        None => msg,
                    });
                }
            }
        }
    }

    RunOutcome {
        status,
        duration_seconds: started.elapsed().as_secs(),
        metrics,
        reopen_cmd,
        error,
    }
}

pub async fn execute_continue(
    db: &Database,
    run_id: &str,
    env: Option<&Environment>,
    model: &Model,
    project_dir: &Path,
    log_path: &Path,
    session_title: &str,
    session_id: &str,
    mut cancel_rx: oneshot::Receiver<()>,
    events: &broadcast::Sender<SchedulerEvent>,
) -> RunOutcome {
    let started = Instant::now();
    let reopen_cmd = adapters::native_reopen_command(model.tool, project_dir, Some(session_id));
    let env_vars: BTreeMap<String, String> = env
        .map(|e| e.env_vars.clone())
        .unwrap_or_default();

    let built = match adapters::build_continue_command(model, project_dir, session_id) {
        Ok(cmd) => cmd,
        Err(e) => {
            return RunOutcome {
                status: RunStatus::Failed,
                duration_seconds: 0,
                metrics: RunMetrics {
                    session_id: Some(session_id.to_string()),
                    ..Default::default()
                },
                reopen_cmd,
                error: Some(format!("{e:#}")),
            };
        }
    };

    append_log(
        log_path,
        run_id,
        events,
        &format!(
            "\n=== Continue session {session_id} ===\n> {} {}\n",
            built.program,
            built.args.join(" ")
        ),
    );

    let exec_result = run_process_with_cancel(
        &built.program,
        &built.args,
        built.stdin_null,
        project_dir,
        &env_vars,
        log_path,
        run_id,
        &mut cancel_rx,
        events,
    )
    .await;

    cleanup_playwright_sessions(project_dir).await;

    let mut metrics = adapters::collect_metrics(
        model.tool,
        project_dir,
        log_path,
        session_title,
        started,
        Some(session_id),
    )
    .await;
    let cached_pricing = db
        .lookup_pricing(&model.provider, &model.model_id)
        .ok()
        .flatten();
    pricing::apply_pricing(
        &mut metrics,
        model.manual_pricing.as_ref(),
        cached_pricing.as_ref(),
    );
    let reopen_cmd =
        adapters::native_reopen_command(model.tool, project_dir, metrics.session_id.as_deref());

    let (status, error) = match exec_result {
        Ok(ProcessExit::Exited(0)) => (RunStatus::Done, None),
        Ok(ProcessExit::Exited(code)) => (
            RunStatus::Failed,
            Some(format!("continue exited with status {code}")),
        ),
        Ok(ProcessExit::Stopped) => (RunStatus::Stopped, None),
        Err(e) => (
            RunStatus::Failed,
            Some(format!("failed to launch {}: {e:#}", built.program)),
        ),
    };

    RunOutcome {
        status,
        duration_seconds: started.elapsed().as_secs(),
        metrics,
        reopen_cmd,
        error,
    }
}

enum ProcessExit {
    Exited(i32),
    Stopped,
}

async fn run_shell_with_cancel(
    dir: &Path,
    script: &str,
    env_vars: &BTreeMap<String, String>,
    log_path: &Path,
    run_id: &str,
    cancel_rx: &mut oneshot::Receiver<()>,
    events: &broadcast::Sender<SchedulerEvent>,
) -> Result<ProcessExit> {
    let mut cmd = Command::new("sh");
    cmd.arg("-lc")
        .arg(script)
        .current_dir(dir)
        .env("CI", "1")
        .env("NPM_CONFIG_YES", "true")
        .envs(env_vars)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    spawn_and_stream(cmd, log_path, run_id, cancel_rx, events)
        .await
        .with_context(|| format!("spawn shell: {script}"))
}

async fn run_process_with_cancel(
    program: &str,
    args: &[String],
    stdin_null: bool,
    project_dir: &Path,
    env_vars: &BTreeMap<String, String>,
    log_path: &Path,
    run_id: &str,
    cancel_rx: &mut oneshot::Receiver<()>,
    events: &broadcast::Sender<SchedulerEvent>,
) -> Result<ProcessExit> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(project_dir)
        .envs(env_vars)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin_null {
        cmd.stdin(Stdio::null());
    }
    spawn_and_stream(cmd, log_path, run_id, cancel_rx, events)
        .await
        .with_context(|| format!("spawn {program}"))
}

async fn spawn_and_stream(
    mut cmd: Command,
    log_path: &Path,
    run_id: &str,
    cancel_rx: &mut oneshot::Receiver<()>,
    events: &broadcast::Sender<SchedulerEvent>,
) -> Result<ProcessExit> {
    cmd.kill_on_drop(true);
    let mut child = cmd.spawn()?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let log_out = log_path.to_path_buf();
    let run_out = run_id.to_string();
    let ev_out = events.clone();
    let out_task = tokio::spawn(async move {
        if let Some(pipe) = stdout {
            let mut reader = BufReader::new(pipe).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                append_log(&log_out, &run_out, &ev_out, &format!("{line}\n"));
            }
        }
    });

    let log_err = log_path.to_path_buf();
    let run_err = run_id.to_string();
    let ev_err = events.clone();
    let err_task = tokio::spawn(async move {
        if let Some(pipe) = stderr {
            let mut reader = BufReader::new(pipe).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                append_log(&log_err, &run_err, &ev_err, &format!("{line}\n"));
            }
        }
    });

    let result = tokio::select! {
        status = child.wait() => {
            let status = status?;
            Ok(ProcessExit::Exited(status.code().unwrap_or(1)))
        }
        _ = cancel_rx => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            append_log(log_path, run_id, events, "\n[stopped by user]\n");
            Ok(ProcessExit::Stopped)
        }
    };

    let _ = out_task.await;
    let _ = err_task.await;
    result
}

async fn git_baseline(dir: &Path) -> Result<()> {
    for args in [
        vec!["init"],
        vec!["add", "-A"],
        vec![
            "-c",
            "user.email=automator@example.invalid",
            "-c",
            "user.name=Automator",
            "commit",
            "--allow-empty",
            "-m",
            "Automator baseline",
        ],
    ] {
        let status = Command::new("git")
            .args(&args)
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await?;
        if !status.success() {
            anyhow::bail!("git {:?} failed", args);
        }
    }
    Ok(())
}

async fn cleanup_playwright_sessions(project_dir: &Path) {
    #[derive(serde::Deserialize)]
    struct PwList {
        #[serde(default)]
        browsers: Vec<PwBrowser>,
    }
    #[derive(serde::Deserialize)]
    struct PwBrowser {
        name: String,
        workspace: String,
    }
    let Ok(output) = Command::new("playwright-cli")
        .args(["list", "--json"])
        .current_dir(project_dir)
        .output()
        .await
    else {
        return;
    };
    if !output.status.success() {
        return;
    }
    let Ok(list) = serde_json::from_slice::<PwList>(&output.stdout) else {
        return;
    };
    let canonical = fs::canonicalize(project_dir).ok();
    for b in list.browsers {
        let wp = Path::new(&b.workspace);
        let matches = wp == project_dir
            || wp
                .canonicalize()
                .ok()
                .zip(canonical.as_ref())
                .is_some_and(|(a, b)| a == *b);
        if matches {
            let _ = Command::new("playwright-cli")
                .arg(format!("-s={}", b.name))
                .arg("close")
                .current_dir(project_dir)
                .status()
                .await;
        }
    }
}

fn append_log(
    log_path: &Path,
    run_id: &str,
    events: &broadcast::Sender<SchedulerEvent>,
    chunk: &str,
) {
    if let Some(parent) = log_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path) {
        let _ = f.write_all(chunk.as_bytes());
    }
    let _ = events.send(SchedulerEvent::LogAppended {
        run_id: run_id.to_string(),
        chunk: chunk.to_string(),
    });
}
