use std::{path::Path, process::Stdio, time::Duration};

use async_recursion::async_recursion;
use chrono::Utc;
use tauri::{AppHandle, Emitter, Runtime};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::{Child, Command},
    task::JoinHandle,
    time::{sleep, timeout},
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{
    error::{AppError, AppResult},
    manifest::{ActionDefinition, ActionKind, CommandMode, LoadedManifest, Manifest, SuccessRules},
    models::{
        Caller, ProjectRecord, RunChangedEvent, RunOutputEvent, RunRecord, RunStatus,
        ServiceChangedEvent, ServiceSummary,
    },
    path_security::{
        resolve_arguments, resolve_asserted_file, resolve_environment, resolve_open_target,
        resolve_program, resolve_working_directory, OpenTarget,
    },
    state::{AppState, ServiceRuntime},
};

mod output;
use output::{StdoutEvidence, Utf8Display};

// Abandoning execution must not detach collectors that keep writing to the run.
struct OutputTask(JoinHandle<AppResult<StdoutEvidence>>);
impl Drop for OutputTask {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[cfg(windows)]
mod job;

const RUN_CHANGED_EVENT: &str = "agent-hotkeys://run-changed";
const RUN_OUTPUT_EVENT: &str = "agent-hotkeys://run-output";
const SERVICE_CHANGED_EVENT: &str = "agent-hotkeys://service-changed";
const MAX_SEQUENCE_DEPTH: usize = 20;
const OUTPUT_DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug)]
struct ActionOutcome {
    status: RunStatus,
    exit_code: Option<i32>,
    message: String,
}

pub async fn launch_action<R: Runtime>(
    app: AppHandle<R>,
    state: AppState,
    project: ProjectRecord,
    loaded: LoadedManifest,
    action_id: String,
    caller: Caller,
) -> AppResult<RunRecord> {
    // Keep this invariant even if a future caller constructs LoadedManifest directly.
    crate::manifest::validate_manifest(&loaded.manifest)?;
    let action = loaded
        .manifest
        .actions
        .get(&action_id)
        .cloned()
        .ok_or_else(|| AppError::ActionNotFound {
            project_id: project.id.clone(),
            action_id: action_id.clone(),
        })?;

    let service_key = matches!(
        action.kind,
        ActionKind::Command {
            mode: CommandMode::Service,
            ..
        }
    )
    .then(|| format!("{}:{action_id}", project.id));

    if let Some(key) = &service_key {
        if state.runtime.services.read().await.contains_key(key) {
            return Err(AppError::DuplicateService(key.clone()));
        }
    }

    let run = RunRecord {
        id: format!("run_{}", Uuid::new_v4().simple()),
        parent_run_id: None,
        project_id: project.id.clone(),
        project_title: project.title.clone(),
        action_id: action_id.clone(),
        action_title: action.title.clone(),
        action_type: action.action_type(),
        caller,
        status: RunStatus::Queued,
        started_at: Utc::now(),
        ended_at: None,
        duration_ms: None,
        exit_code: None,
        pid: None,
        output: String::new(),
        output_truncated: false,
        message: Some("Queued by Agent Hotkeys.".to_owned()),
        manifest_hash: loaded.hash.clone(),
        service_key,
    };

    let token = CancellationToken::new();
    state
        .register_cancellation(run.id.clone(), token.clone())
        .await;
    if let Some(key) = &run.service_key {
        if let Err(error) = state
            .register_service(ServiceRuntime {
                summary: ServiceSummary {
                    key: key.clone(),
                    run_id: run.id.clone(),
                    project_id: project.id.clone(),
                    project_title: project.title.clone(),
                    action_id: action_id.clone(),
                    action_title: action.title.clone(),
                    pid: None,
                    started_at: run.started_at,
                },
                cancellation: token.clone(),
            })
            .await
        {
            state.remove_cancellation(&run.id).await;
            return Err(error);
        }
    }
    let saved = match state.upsert_run(run.clone()).await {
        Ok(saved) => saved,
        Err(error) => {
            if let Some(key) = &run.service_key {
                state.remove_service(key, &run.id).await;
            }
            state.remove_cancellation(&run.id).await;
            return Err(error);
        }
    };
    emit_run(&app, &saved);

    let task_app = app.clone();
    let task_state = state.clone();
    let task_run_id = saved.id.clone();
    tauri::async_runtime::spawn(async move {
        execute_top_level(
            task_app,
            task_state,
            project,
            loaded,
            action_id,
            task_run_id,
            token,
        )
        .await;
    });

    Ok(saved)
}

async fn execute_top_level<R: Runtime>(
    app: AppHandle<R>,
    state: AppState,
    project: ProjectRecord,
    loaded: LoadedManifest,
    action_id: String,
    run_id: String,
    token: CancellationToken,
) {
    let result = execute_action(
        &app,
        &state,
        &project,
        &loaded,
        &loaded.manifest,
        &action_id,
        &run_id,
        &token,
        0,
    )
    .await;

    let final_result = match result {
        Ok(outcome) => {
            state
                .update_run(&run_id, |run| {
                    run.finish(outcome.status, outcome.exit_code, Some(outcome.message));
                })
                .await
        }
        Err(error) => {
            let message = error.to_string();
            let _ =
                append_system_output(&app, &state, &run_id, &format!("\nERROR: {message}\n")).await;
            state
                .update_run(&run_id, |run| {
                    run.finish(RunStatus::Failed, run.exit_code, Some(message));
                })
                .await
        }
    };

    if let Ok(run) = final_result {
        emit_run(&app, &run);
    }
    // Release ownership even when writing the final journal entry fails.
    state
        .remove_service(&format!("{}:{action_id}", project.id), &run_id)
        .await;
    emit_services(&app, &state).await;

    state.remove_cancellation(&run_id).await;
}

#[allow(clippy::too_many_arguments)]
#[async_recursion]
async fn execute_action<R>(
    app: &AppHandle<R>,
    state: &AppState,
    project: &ProjectRecord,
    loaded: &LoadedManifest,
    manifest: &Manifest,
    action_id: &str,
    run_id: &str,
    token: &CancellationToken,
    depth: usize,
) -> AppResult<ActionOutcome>
where
    R: Runtime,
{
    if depth > MAX_SEQUENCE_DEPTH {
        return Err(AppError::Execution(
            "sequence nesting exceeded the safety limit".to_owned(),
        ));
    }
    if token.is_cancelled() {
        return Ok(ActionOutcome {
            status: RunStatus::Canceled,
            exit_code: None,
            message: "Canceled before execution.".to_owned(),
        });
    }

    let action = manifest
        .actions
        .get(action_id)
        .ok_or_else(|| AppError::ActionNotFound {
            project_id: project.id.clone(),
            action_id: action_id.to_owned(),
        })?;

    match &action.kind {
        ActionKind::Command { .. } => {
            execute_command(
                app, state, project, loaded, action_id, action, run_id, token,
            )
            .await
        }
        ActionKind::Open { target } => {
            execute_open(app, state, project, loaded, action_id, target, run_id).await
        }
        ActionKind::Sequence { steps } => {
            append_system_output(
                app,
                state,
                run_id,
                &format!("\nSEQUENCE {action_id}: {} step(s)\n", steps.len()),
            )
            .await?;

            for (index, step) in steps.iter().enumerate() {
                if token.is_cancelled() {
                    return Ok(ActionOutcome {
                        status: RunStatus::Canceled,
                        exit_code: None,
                        message: format!(
                            "Sequence canceled before step {} of {}.",
                            index + 1,
                            steps.len()
                        ),
                    });
                }

                let step_action =
                    manifest
                        .actions
                        .get(step)
                        .ok_or_else(|| AppError::ActionNotFound {
                            project_id: project.id.clone(),
                            action_id: step.clone(),
                        })?;
                append_system_output(
                    app,
                    state,
                    run_id,
                    &format!(
                        "\n[{}/{}] {} ({})\n",
                        index + 1,
                        steps.len(),
                        step_action.title,
                        step
                    ),
                )
                .await?;

                let outcome = execute_action(
                    app,
                    state,
                    project,
                    loaded,
                    manifest,
                    step,
                    run_id,
                    token,
                    depth + 1,
                )
                .await?;

                if outcome.status != RunStatus::Passed {
                    return Ok(ActionOutcome {
                        status: outcome.status,
                        exit_code: outcome.exit_code,
                        message: format!(
                            "Sequence '{action_id}' stopped at '{step}': {}",
                            outcome.message
                        ),
                    });
                }
            }

            Ok(ActionOutcome {
                status: RunStatus::Passed,
                exit_code: Some(0),
                message: format!("Sequence '{action_id}' completed successfully."),
            })
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn execute_command<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    project: &ProjectRecord,
    loaded: &LoadedManifest,
    action_id: &str,
    action: &ActionDefinition,
    run_id: &str,
    token: &CancellationToken,
) -> AppResult<ActionOutcome> {
    let ActionKind::Command {
        program,
        args,
        working_directory,
        mode,
        timeout_seconds,
        startup_grace_seconds,
        env,
        success,
    } = &action.kind
    else {
        return Err(AppError::Execution(
            "internal command dispatch mismatch".to_owned(),
        ));
    };

    let manifest_directory = loaded
        .path
        .parent()
        .unwrap_or_else(|| Path::new(&project.root));
    let working_directory =
        resolve_working_directory(working_directory, &project.root, manifest_directory)
            .map_err(safe_resolution_error)?;
    let program = resolve_program(program, &project.root, manifest_directory)
        .map_err(safe_resolution_error)?;
    let arguments = resolve_arguments(args, &project.root, manifest_directory)?;
    let environment = resolve_environment(env, &project.root, manifest_directory)?;
    let patterns = success
        .as_ref()
        .map(|rules| rules.stdout_contains.as_slice())
        .unwrap_or(&[]);
    let stdout_evidence = StdoutEvidence::new(patterns)?;

    // Execution receives the real values; application-generated logs never echo them.
    append_system_output(
        app,
        state,
        run_id,
        &format!("EXECUTE {action_id} (arguments omitted)\n"),
    )
    .await?;

    let mut command = Command::new(&program);
    command
        .args(&arguments)
        .current_dir(&working_directory)
        .envs(environment)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(windows)]
    let process_job = job::ProcessJob::prepare(&mut command)?;

    let mut child = command.spawn().map_err(|error| {
        AppError::Execution(format!(
            "could not start approved action '{action_id}': {error}"
        ))
    })?;
    #[cfg(windows)]
    process_job.assign_and_resume(&child)?;
    let pid = child.id();

    let result = async {
        let running = state
            .update_run(run_id, |run| {
                run.status = RunStatus::Running;
                run.pid = pid;
                run.message = Some(format!("Running '{action_id}'."));
            })
            .await?;
        emit_run(app, &running);

        let stdout_task = child.stdout.take().map(|stdout| {
            spawn_output_pump(
                stdout,
                "stdout",
                app.clone(),
                state.clone(),
                run_id.to_owned(),
                stdout_evidence,
            )
        });
        let stderr_task = child.stderr.take().map(|stderr| {
            spawn_output_pump(
                stderr,
                "stderr",
                app.clone(),
                state.clone(),
                run_id.to_owned(),
                StdoutEvidence::default(),
            )
        });

        if *mode == CommandMode::Service {
            let key = format!("{}:{action_id}", project.id);
            state.set_service_pid(&key, run_id, pid).await?;
            emit_services(app, state).await;

            let grace = Duration::from_secs(startup_grace_seconds.unwrap_or(1));
            tokio::select! {
                result = child.wait() => {
                    let status = result?;
                    let stdout = join_output_tasks(stdout_task, stderr_task).await?;
                    return evaluate_process_completion(
                        project, loaded, &stdout, status.code(), success.as_ref(),
                        format!("Service '{action_id}' exited during startup."),
                    );
                }
                _ = token.cancelled() => {
                    #[cfg(windows)]
                    process_job.terminate_and_wait().await?;
                    terminate_process_tree(&mut child).await;
                    let _ = join_output_tasks(stdout_task, stderr_task).await;
                    return Ok(ActionOutcome {
                        status: RunStatus::Canceled,
                        exit_code: None,
                        message: format!("Service '{action_id}' was canceled during startup."),
                    });
                }
                _ = sleep(grace) => {}
            }

            let service_running = state
                .update_run(run_id, |run| {
                    run.status = RunStatus::ServiceRunning;
                    run.message = Some(format!("Managed service '{action_id}' is running."));
                })
                .await?;
            emit_run(app, &service_running);
            append_system_output(app, state, run_id, "SERVICE READY\n").await?;

            tokio::select! {
                result = child.wait() => {
                    let status = result?;
                    let stdout = join_output_tasks(stdout_task, stderr_task).await?;
                    evaluate_process_completion(
                        project, loaded, &stdout, status.code(), success.as_ref(),
                        format!("Service '{action_id}' exited."),
                    )
                }
                _ = token.cancelled() => {
                    #[cfg(windows)]
                    process_job.terminate_and_wait().await?;
                    terminate_process_tree(&mut child).await;
                    let _ = join_output_tasks(stdout_task, stderr_task).await;
                    Ok(ActionOutcome {
                        status: RunStatus::Canceled,
                        exit_code: None,
                        message: format!("Service '{action_id}' was stopped."),
                    })
                }
            }
        } else {
            let deadline = Duration::from_secs(timeout_seconds.unwrap_or(300));
            tokio::select! {
                result = child.wait() => {
                    let status = result?;
                    let stdout = join_output_tasks(stdout_task, stderr_task).await?;
                    evaluate_process_completion(
                        project, loaded, &stdout, status.code(), success.as_ref(),
                        format!("Action '{action_id}' finished."),
                    )
                }
                _ = token.cancelled() => {
                    #[cfg(windows)]
                    process_job.terminate_and_wait().await?;
                    terminate_process_tree(&mut child).await;
                    let _ = join_output_tasks(stdout_task, stderr_task).await;
                    Ok(ActionOutcome {
                        status: RunStatus::Canceled,
                        exit_code: None,
                        message: format!("Action '{action_id}' was canceled."),
                    })
                }
                _ = sleep(deadline) => {
                    #[cfg(windows)]
                    process_job.terminate_and_wait().await?;
                    terminate_process_tree(&mut child).await;
                    let _ = join_output_tasks(stdout_task, stderr_task).await;
                    Ok(ActionOutcome {
                        status: RunStatus::TimedOut,
                        exit_code: None,
                        message: format!(
                            "Action '{action_id}' exceeded its {} second timeout.",
                            deadline.as_secs()
                        ),
                    })
                }
            }
        }
    }
    .await;
    #[cfg(windows)]
    process_job.terminate_and_wait().await?;
    result
}

async fn execute_open<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    project: &ProjectRecord,
    loaded: &LoadedManifest,
    action_id: &str,
    target: &str,
    run_id: &str,
) -> AppResult<ActionOutcome> {
    let manifest_directory = loaded
        .path
        .parent()
        .unwrap_or_else(|| Path::new(&project.root));
    let target = resolve_open_target(target, &project.root, manifest_directory)
        .map_err(safe_resolution_error)?;
    append_system_output(app, state, run_id, &format!("OPEN {action_id}\n")).await?;

    let open_result = tokio::task::spawn_blocking(move || match target {
        OpenTarget::Url(value) => opener::open(value),
        OpenTarget::Path(value) => opener::open(value),
    })
    .await
    .map_err(|_| AppError::Execution("open task failed".to_owned()))?;

    open_result.map_err(|_| {
        AppError::Execution(format!("could not open approved target for '{action_id}'"))
    })?;

    Ok(ActionOutcome {
        status: RunStatus::Passed,
        exit_code: Some(0),
        message: format!("Open action '{action_id}' completed."),
    })
}

fn evaluate_process_completion(
    project: &ProjectRecord,
    loaded: &LoadedManifest,
    stdout: &StdoutEvidence,
    exit_code: Option<i32>,
    rules: Option<&SuccessRules>,
    success_message: String,
) -> AppResult<ActionOutcome> {
    let rules = rules.cloned().unwrap_or_default();
    let code = exit_code.unwrap_or(-1);
    if !rules.exit_codes.contains(&code) {
        return Ok(ActionOutcome {
            status: RunStatus::Failed,
            exit_code,
            message: format!(
                "Process exited with code {code}; expected one of {:?}.",
                rules.exit_codes
            ),
        });
    }

    let manifest_directory = loaded
        .path
        .parent()
        .unwrap_or_else(|| Path::new(&project.root));
    for expected in &rules.files_exist {
        let path = resolve_asserted_file(expected, &project.root, manifest_directory)
            .map_err(safe_resolution_error)?;
        if !path.exists() {
            return Ok(ActionOutcome {
                status: RunStatus::Failed,
                exit_code,
                message: "Process exited successfully but a required file is missing.".to_owned(),
            });
        }
    }

    if let Some(index) = stdout.first_missing() {
        return Ok(ActionOutcome {
            status: RunStatus::Failed,
            exit_code,
            message: format!("Process exited successfully but stdout assertion {} was not observed for this action.", index + 1),
        });
    }

    Ok(ActionOutcome {
        status: RunStatus::Passed,
        exit_code,
        message: success_message,
    })
}

fn spawn_output_pump<R, T: Runtime>(
    mut reader: R,
    stream: &'static str,
    app: AppHandle<T>,
    state: AppState,
    run_id: String,
    mut evidence: StdoutEvidence,
) -> OutputTask
where
    R: AsyncRead + Unpin + Send + 'static,
{
    OutputTask(tokio::spawn(async move {
        let mut buffer = [0u8; 8192];
        let mut display = Utf8Display::default();
        loop {
            let count = reader.read(&mut buffer).await.map_err(|_| {
                AppError::Execution(format!("could not read the action's {stream} stream"))
            })?;
            if count == 0 {
                emit_output_chunk(&app, &state, &run_id, stream, display.finish()).await?;
                return Ok(evidence);
            }
            evidence.observe(&buffer[..count]);
            emit_output_chunk(
                &app,
                &state,
                &run_id,
                stream,
                display.push(&buffer[..count]),
            )
            .await?;
        }
    }))
}

async fn emit_output_chunk<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    run_id: &str,
    stream: &str,
    chunk: String,
) -> AppResult<()> {
    if chunk.is_empty() {
        return Ok(());
    }
    let run = state.append_output(run_id, &chunk).await?;
    let _ = app.emit(
        RUN_OUTPUT_EVENT,
        RunOutputEvent {
            run_id: run_id.to_owned(),
            stream: stream.to_owned(),
            chunk,
            timestamp: Utc::now(),
        },
    );
    emit_run(app, &run);
    Ok(())
}

async fn append_system_output<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    run_id: &str,
    chunk: &str,
) -> AppResult<()> {
    emit_output_chunk(app, state, run_id, "system", chunk.to_owned()).await
}

async fn join_output_task(task: Option<OutputTask>) -> AppResult<StdoutEvidence> {
    let mut task = task.ok_or_else(|| AppError::Execution("missing piped output stream".into()))?;
    match timeout(OUTPUT_DRAIN_TIMEOUT, &mut task.0).await {
        Ok(result) => result.map_err(|_| AppError::Execution("output collector failed".into()))?,
        Err(_) => {
            task.0.abort();
            let _ = (&mut task.0).await;
            Err(AppError::Execution(
                "output did not close within the post-exit drain deadline".into(),
            ))
        }
    }
}

async fn join_output_tasks(
    stdout_task: Option<OutputTask>,
    stderr_task: Option<OutputTask>,
) -> AppResult<StdoutEvidence> {
    let (stdout, stderr) =
        tokio::join!(join_output_task(stdout_task), join_output_task(stderr_task));
    stderr?;
    stdout
}

async fn terminate_process_tree(child: &mut Child) {
    let pid = child.id();

    #[cfg(windows)]
    if let Some(pid) = pid {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }

    let _ = child.start_kill();
    let _ = child.wait().await;
}

fn emit_run<R: Runtime>(app: &AppHandle<R>, run: &RunRecord) {
    let _ = app.emit(RUN_CHANGED_EVENT, RunChangedEvent { run: run.clone() });
}

pub async fn emit_services<R: Runtime>(app: &AppHandle<R>, state: &AppState) {
    let services = state.services().await;
    let _ = app.emit(SERVICE_CHANGED_EVENT, ServiceChangedEvent { services });
}

#[cfg(all(test, windows))]
mod tests {
    use std::{fs, time::Instant};

    use super::*;

    #[tokio::test]
    async fn cancellation_terminates_child_and_grandchild_processes() {
        let root = tempfile::tempdir().expect("root");
        let child_script = root.path().join("child.ps1");
        let parent_script = root.path().join("parent.ps1");
        let child_pid_path = root.path().join("child.pid");
        let grandchild_pid_path = root.path().join("grandchild.pid");

        fs::write(
            &child_script,
            r#"param([string]$GrandchildPidPath)
$grandchild = Start-Process -FilePath powershell.exe -WindowStyle Hidden -ArgumentList @('-NoProfile', '-NonInteractive', '-Command', 'Start-Sleep -Seconds 120') -PassThru
Set-Content -LiteralPath $GrandchildPidPath -Value $grandchild.Id -NoNewline
Wait-Process -Id $grandchild.Id
"#,
        )
        .expect("child script");
        fs::write(
            &parent_script,
            r#"param([string]$ChildScript, [string]$ChildPidPath, [string]$GrandchildPidPath)
$child = Start-Process -FilePath powershell.exe -WindowStyle Hidden -ArgumentList @('-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', $ChildScript, $GrandchildPidPath) -PassThru
Set-Content -LiteralPath $ChildPidPath -Value $child.Id -NoNewline
Wait-Process -Id $child.Id
"#,
        )
        .expect("parent script");

        let mut command = Command::new("powershell.exe");
        command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&parent_script)
            .arg(&child_script)
            .arg(&child_pid_path)
            .arg(&grandchild_pid_path)
            .stdin(Stdio::null())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .kill_on_drop(true);
        let guard = job::ProcessJob::prepare(&mut command).expect("ownership");
        let mut parent = command.spawn().expect("parent process");
        guard.assign_and_resume(&parent).expect("resume");

        let deadline = Instant::now() + Duration::from_secs(10);
        let ready = loop {
            let read_pid = |path: &Path| fs::read_to_string(path).ok()?.trim().parse::<u32>().ok();
            if let (Some(child), Some(grandchild)) =
                (read_pid(&child_pid_path), read_pid(&grandchild_pid_path))
            {
                break Some((child, grandchild));
            }
            if Instant::now() >= deadline {
                break None;
            }
            sleep(Duration::from_millis(50)).await;
        };
        let were_running = if let Some((child, grandchild)) = ready {
            process_exists(child).await && process_exists(grandchild).await
        } else {
            false
        };

        terminate_process_tree(&mut parent).await;
        sleep(Duration::from_millis(500)).await;
        let survived = if let Some((child, grandchild)) = ready {
            process_exists(child).await || process_exists(grandchild).await
        } else {
            false
        };
        // Cleanup precedes every readiness/liveness assertion; the job is also a panic guard.
        guard.terminate_and_wait().await.expect("cleanup");
        assert!(
            ready.is_some(),
            "child/grandchild did not publish valid PIDs"
        );
        assert!(were_running, "child and grandchild must be running");
        assert!(!survived, "process-tree cancellation left a descendant");
    }

    pub(super) async fn process_exists(pid: u32) -> bool {
        let output = Command::new("tasklist.exe")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .output()
            .await
            .expect("tasklist");
        assert!(output.status.success(), "process census command failed");
        let expected = pid.to_string();
        String::from_utf8_lossy(&output.stdout).lines().any(|line| {
            line.split(',')
                .nth(1)
                .is_some_and(|field| field.trim().trim_matches('"') == expected)
        })
    }
}

#[cfg(all(test, windows))]
mod regression;

fn safe_resolution_error(error: AppError) -> AppError {
    match error {
        AppError::ExecutableUnavailable(_) => AppError::Configuration(
            "configured executable is unavailable (expanded value omitted)".into(),
        ),
        AppError::PathOutsideProject(_) => AppError::Configuration(
            "configured path is outside the registered project root (expanded value omitted)"
                .into(),
        ),
        other => other,
    }
}
