//! Real Windows subprocess regressions using a mock Tauri event bus, never browser simulation.
use super::*;
use crate::{
    commands::run_action_inner,
    manifest::{canonical_manifest_yaml, load_manifest, ManifestProject, MANIFEST_FILE_NAME},
    models::RunRequest,
};
use std::{
    collections::BTreeMap,
    fs,
    sync::{Arc, Mutex},
    time::Instant,
};
use tauri::{
    test::{mock_app, MockRuntime},
    Listener,
};

struct Fixture {
    app: tauri::App<MockRuntime>,
    state: AppState,
    root: tempfile::TempDir,
    events: Arc<Mutex<Vec<String>>>,
}
impl Fixture {
    async fn new(actions: BTreeMap<String, ActionDefinition>) -> Self {
        let root = tempfile::tempdir().expect("fixture");
        let state = AppState::load(root.path().join("state")).expect("state");
        let path = root.path().join(MANIFEST_FILE_NAME);
        let manifest = Manifest {
            version: 1,
            project: ManifestProject {
                id: "regression".into(),
                title: "Regression".into(),
            },
            actions,
        };
        fs::write(&path, canonical_manifest_yaml(&manifest).expect("YAML")).expect("manifest");
        let loaded = load_manifest(&path).expect("valid fixture");
        let project = ProjectRecord {
            id: "regression".into(),
            title: "Regression".into(),
            root: root.path().canonicalize().expect("canonical"),
            manifest_path: path,
            approved_hash: Some(loaded.hash),
            pinned: true,
            created_at: Utc::now(),
            last_opened_at: None,
        };
        {
            let mut saved = state.persisted.write().await;
            saved.projects.push(project);
            saved.selected_project_id = Some("regression".into());
            saved.settings.output_limit_bytes = 32 * 1024;
        }
        let app = mock_app();
        let events = Arc::new(Mutex::new(Vec::new()));
        for name in [RUN_CHANGED_EVENT, RUN_OUTPUT_EVENT] {
            let events = events.clone();
            app.listen(name, move |event| {
                events
                    .lock()
                    .expect("events")
                    .push(event.payload().to_owned());
            });
        }
        Self {
            app,
            state,
            root,
            events,
        }
    }
    fn script(&self, name: &str, contents: &str) {
        fs::write(self.root.path().join(name), contents).expect("script");
    }
    async fn request(&self, id: &str) -> RunRequest {
        let project = self.state.project("regression").await.expect("project");
        RunRequest {
            project_id: project.id,
            action_id: id.into(),
            caller: Caller::Human,
            confirmed: true,
            expected_manifest_hash: project.approved_hash,
        }
    }
    async fn start(&self, id: &str) -> AppResult<RunRecord> {
        run_action_inner(self.app.handle(), &self.state, self.request(id).await).await
    }
    async fn finished(&self, run: RunRecord) -> RunRecord {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let current = self.state.run(&run.id).await.expect("run");
            if !current.status.is_active()
                && !self
                    .state
                    .runtime
                    .cancellations
                    .read()
                    .await
                    .contains_key(&run.id)
            {
                return current;
            }
            if Instant::now() > deadline {
                let _ = self.state.cancel_run(&run.id).await;
                panic!("run did not finish: {:?}", current.status);
            }
            sleep(Duration::from_millis(20)).await;
        }
    }
    async fn run(&self, id: &str) -> RunRecord {
        self.finished(self.start(id).await.expect("start")).await
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        // Use runtime ownership, never a potentially recycled PID from a file.
        // Executor tasks use Tauri's separate runtime and can finish while teardown waits.
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            if let Ok(tokens) = self.state.runtime.cancellations.try_read() {
                if tokens.is_empty() {
                    return;
                }
                for token in tokens.values() {
                    token.cancel();
                }
            }
            if Instant::now() >= deadline {
                assert!(
                    std::thread::panicking(),
                    "fixture process cleanup timed out"
                );
                eprintln!("FAIL: fixture cleanup timed out during panic");
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn command(script: &str, markers: &[&str]) -> ActionDefinition {
    ActionDefinition {
        title: "Test command".into(),
        description: None,
        aliases: vec![],
        tags: vec![],
        shortcut: None,
        agent_safe: true,
        confirmation_required: false,
        kind: ActionKind::Command {
            program: "powershell.exe".into(),
            args: vec![
                "-NoProfile".into(),
                "-NonInteractive".into(),
                "-ExecutionPolicy".into(),
                "Bypass".into(),
                "-File".into(),
                script.into(),
            ],
            working_directory: ".".into(),
            mode: CommandMode::Once,
            timeout_seconds: Some(10),
            startup_grace_seconds: None,
            env: BTreeMap::new(),
            success: Some(SuccessRules {
                stdout_contains: markers.iter().map(|s| (*s).into()).collect(),
                ..SuccessRules::default()
            }),
        },
    }
}
fn sequence(steps: &[&str]) -> ActionDefinition {
    ActionDefinition {
        kind: ActionKind::Sequence {
            steps: steps.iter().map(|s| (*s).into()).collect(),
        },
        ..command("unused.ps1", &[])
    }
}
#[tokio::test]
async fn stdout_rules_use_only_the_current_child_stdout() {
    let mut arg = command("argument.ps1", &["ARGUMENT_ONLY_MARKER"]);
    if let ActionKind::Command { args, .. } = &mut arg.kind {
        args.push("ARGUMENT_ONLY_MARKER".into());
    }
    let fixture = Fixture::new(BTreeMap::from([
        ("argument".into(), arg),
        (
            "stderr".into(),
            command("stderr.ps1", &["STDERR_ONLY_MARKER"]),
        ),
        (
            "first".into(),
            command("first.ps1", &["PREVIOUS_STEP_MARKER"]),
        ),
        (
            "second".into(),
            command("empty.ps1", &["PREVIOUS_STEP_MARKER"]),
        ),
        ("combined".into(), sequence(&["first", "second"])),
        ("system".into(), command("empty.ps1", &["EXECUTE system"])),
    ]))
    .await;
    fixture.script(
        "argument.ps1",
        "param([string]$Marker)\nif ($Marker -ne 'ARGUMENT_ONLY_MARKER') { exit 9 }\n",
    );
    fixture.script("stderr.ps1", "[Console]::Error.Write('STDERR_ONLY_MARKER')");
    fixture.script("first.ps1", "[Console]::Write('PREVIOUS_STEP_MARKER')");
    fixture.script("empty.ps1", "exit 0");
    for id in ["argument", "stderr", "combined", "system"] {
        let run = fixture.run(id).await;
        assert_eq!(run.status, RunStatus::Failed, "{id}: {:?}", run.message);
        assert!(run.message.unwrap().contains("stdout assertion"), "{id}");
    }
    assert_eq!(fixture.run("first").await.status, RunStatus::Passed);
}
#[tokio::test]
async fn split_unicode_large_newline_free_and_repeated_stdout_is_bounded() {
    let fixture = Fixture::new(BTreeMap::from([
        ("split".into(), command("split.ps1", &["\u{2713}passed"])),
        (
            "large".into(),
            command("large.ps1", &["BEFORE_RETENTION", "AFTER_RETENTION"]),
        ),
        (
            "repeated".into(),
            command("repeated.ps1", &["repeatrepeatrepeat"]),
        ),
    ]))
    .await;
    fixture.script("split.ps1", "$out = [Console]::OpenStandardOutput()\nforeach ($b in [byte[]](226,156,147,112,97,115,115,101,100)) { $out.WriteByte($b); $out.Flush(); Start-Sleep -Milliseconds 20 }");
    fixture.script("large.ps1", "[Console]::Write('BEFORE_RETENTION'); [Console]::Write(('x' * 2097152)); [Console]::Write('AFTER_RETENTION')");
    fixture.script(
        "repeated.ps1",
        "1..3 | ForEach-Object { [Console]::Write('repeat'); Start-Sleep -Milliseconds 100 }",
    );
    let split = fixture.run("split").await;
    assert_eq!(split.status, RunStatus::Passed);
    assert!(split.output.contains("\u{2713}passed"));
    let large = fixture.run("large").await;
    assert_eq!(large.status, RunStatus::Passed, "{:?}", large.message);
    assert!(large.output_truncated);
    assert!(large.output.len() <= 32 * 1024);
    assert!(!large.output.contains("BEFORE_RETENTION"));
    let repeated = fixture.run("repeated").await;
    assert_eq!(repeated.status, RunStatus::Passed);
    assert!(repeated.output.contains("repeatrepeatrepeat"));
}
#[tokio::test]
async fn nested_policy_rejection_happens_before_any_run_or_side_effect() {
    let fixture = Fixture::new(BTreeMap::from([
        ("outer".into(), sequence(&["first", "inner"])),
        ("inner".into(), sequence(&["leaf"])),
        ("first".into(), command("effect.ps1", &[])),
        ("leaf".into(), command("effect.ps1", &[])),
    ]))
    .await;
    fixture.script(
        "effect.ps1",
        "Set-Content -LiteralPath effect.txt -Value started",
    );
    for confirmation in [false, true] {
        let mut loaded =
            load_manifest(&fixture.root.path().join(MANIFEST_FILE_NAME)).expect("manifest");
        let leaf = loaded.manifest.actions.get_mut("leaf").expect("leaf");
        if confirmation {
            leaf.confirmation_required = true;
        } else {
            leaf.agent_safe = false;
        }
        let result = launch_action(
            fixture.app.handle().clone(),
            fixture.state.clone(),
            fixture.state.project("regression").await.expect("project"),
            loaded,
            "outer".into(),
            Caller::Agent,
        )
        .await;
        assert!(result.is_err());
        assert!(fixture.state.recent_runs().await.is_empty());
        assert!(!fixture.root.path().join("effect.txt").exists());
    }
}
#[tokio::test]
async fn stale_native_context_and_unconfirmed_requests_never_start() {
    let mut action = command("effect.ps1", &[]);
    action.confirmation_required = true;
    let fixture = Fixture::new(BTreeMap::from([("test".into(), action)])).await;
    fixture.script(
        "effect.ps1",
        "Set-Content -LiteralPath effect.txt -Value started",
    );
    let request = fixture.request("test").await;
    for mode in [
        "project",
        "caller",
        "trust",
        "confirmation",
        "action",
        "hash",
        "sequence",
    ] {
        let mut stale = request.clone();
        match mode {
            "project" => fixture.state.persisted.write().await.selected_project_id = None,
            "caller" => fixture.state.persisted.write().await.settings.agent_mode = true,
            "trust" => fixture.state.persisted.write().await.projects[0].approved_hash = None,
            "confirmation" => stale.confirmed = false,
            "action" => stale.action_id = "removed".into(),
            "hash" => stale.expected_manifest_hash = Some("stale".into()),
            "sequence" => stale.caller = Caller::Sequence,
            _ => unreachable!(),
        }
        assert!(
            run_action_inner(fixture.app.handle(), &fixture.state, stale)
                .await
                .is_err(),
            "{mode}"
        );
        let mut state = fixture.state.persisted.write().await;
        state.selected_project_id = Some("regression".into());
        state.settings.agent_mode = false;
        state.projects[0].approved_hash = request.expected_manifest_hash.clone();
    }
    let path = fixture.root.path().join(MANIFEST_FILE_NAME);
    let mut manifest = load_manifest(&path).unwrap().manifest;
    manifest.actions.get_mut("test").unwrap().title = "Changed".into();
    fs::write(&path, canonical_manifest_yaml(&manifest).unwrap()).unwrap();
    fixture.state.persisted.write().await.projects[0].approved_hash =
        Some(load_manifest(&path).unwrap().hash);
    assert!(
        run_action_inner(fixture.app.handle(), &fixture.state, request)
            .await
            .is_err()
    );
    assert!(fixture.state.recent_runs().await.is_empty());
    assert!(!fixture.root.path().join("effect.txt").exists());
    assert_eq!(fixture.run("test").await.status, RunStatus::Passed);
}
#[tokio::test]
async fn resolver_diagnostics_do_not_disclose_synthetic_values() {
    let sentinel = "SYNTHETIC_RESOLVER_SENTINEL_73f4";
    let mut missing = command("unused.ps1", &[]);
    if let ActionKind::Command { program, .. } = &mut missing.kind {
        *program = sentinel.into();
    }
    let open = ActionDefinition {
        kind: ActionKind::Open {
            target: format!("file:///{sentinel}"),
        },
        ..command("unused.ps1", &[])
    };
    let fixture = Fixture::new(BTreeMap::from([
        ("missing".into(), missing),
        ("open".into(), open),
    ]))
    .await;
    for id in ["missing", "open"] {
        let run = fixture.run(id).await;
        assert_eq!(run.status, RunStatus::Failed);
        assert!(
            !serde_json::to_string(&run).unwrap().contains(sentinel),
            "{id} leaked resolver value"
        );
    }
    assert!(!fixture
        .events
        .lock()
        .unwrap()
        .iter()
        .any(|event| event.contains(sentinel)));
    assert!(
        !fs::read_to_string(fixture.state.storage.data_dir().join("runs.jsonl"))
            .unwrap()
            .contains(sentinel)
    );
}
#[tokio::test]
async fn arguments_reach_child_without_appearing_in_invocation_metadata() {
    let sentinel = "SYNTHETIC_ARGUMENT_SENTINEL_46b1";
    let mut action = command("receive.ps1", &["ARGUMENT_RECEIVED"]);
    if let ActionKind::Command { args, .. } = &mut action.kind {
        args.push(sentinel.into());
    }
    let fixture = Fixture::new(BTreeMap::from([("receive".into(), action)])).await;
    fixture.script("receive.ps1", &format!("param([string]$Value)\nif ($Value -ceq '{sentinel}') {{ [Console]::Write('ARGUMENT_RECEIVED') }} else {{ exit 9 }}"));
    let run = fixture.run("receive").await;
    assert_eq!(run.status, RunStatus::Passed);
    assert!(!serde_json::to_string(&run).unwrap().contains(sentinel));
    assert!(!fixture
        .events
        .lock()
        .unwrap()
        .iter()
        .any(|event| event.contains(sentinel)));
    assert!(
        !fs::read_to_string(fixture.state.storage.data_dir().join("runs.jsonl"))
            .unwrap()
            .contains(sentinel)
    );
}
#[tokio::test]
async fn concurrent_service_starts_reserve_ownership_before_spawning() {
    let mut action = command("service.ps1", &[]);
    if let ActionKind::Command {
        mode,
        startup_grace_seconds,
        ..
    } = &mut action.kind
    {
        *mode = CommandMode::Service;
        *startup_grace_seconds = Some(1);
    }
    let fixture = Fixture::new(BTreeMap::from([("service".into(), action)])).await;
    fixture.script("service.ps1", "Set-Content -LiteralPath service.pid -Value $PID\nAdd-Content -LiteralPath starts.txt -Value started\nStart-Sleep -Seconds 30");
    let (first, second) = tokio::join!(fixture.start("service"), fixture.start("service"));
    let accepted = usize::from(first.is_ok()) + usize::from(second.is_ok());
    let runs: Vec<_> = [first, second].into_iter().filter_map(Result::ok).collect();
    sleep(Duration::from_secs(2)).await;
    fixture
        .state
        .stop_service("regression:service")
        .await
        .expect("service stop");
    for run in runs {
        fixture.finished(run).await;
    }
    assert_eq!(accepted, 1, "duplicate launch was accepted");
    assert!(fixture.state.services().await.is_empty());
    assert_eq!(
        fs::read_to_string(fixture.root.path().join("starts.txt"))
            .unwrap()
            .lines()
            .count(),
        1
    );
}
#[tokio::test]
async fn inherited_pipe_deadline_fails_and_cleans_owned_descendants() {
    let fixture = Fixture::new(BTreeMap::from([(
        "inherited".into(),
        command("parent.ps1", &["PARENT_DONE"]),
    )]))
    .await;
    fixture.script(
        "child.ps1",
        "Set-Content -LiteralPath child.pid -Value $PID\nStart-Sleep -Seconds 30",
    );
    fixture.script("parent.ps1", "$info = New-Object System.Diagnostics.ProcessStartInfo; $info.FileName = 'powershell.exe'; $info.Arguments = '-NoProfile -NonInteractive -ExecutionPolicy Bypass -File child.ps1'; $info.UseShellExecute = $false; $info.CreateNoWindow = $true; $child = [System.Diagnostics.Process]::Start($info)\nwhile (-not (Test-Path child.pid)) { Start-Sleep -Milliseconds 20 }\n[Console]::Write('PARENT_DONE')");
    let start = Instant::now();
    let run = fixture.run("inherited").await;
    let child = fs::read_to_string(fixture.root.path().join("child.pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let orphan = super::tests::process_exists(child).await;
    drop(fixture);
    assert_eq!(run.status, RunStatus::Failed, "{:?}", run.message);
    assert!(start.elapsed() < Duration::from_secs(12));
    assert!(!orphan, "inherited-pipe child escaped process ownership");
}
#[tokio::test]
async fn timeout_and_cancellation_keep_terminal_status_and_cleanup() {
    let mut action = command("wait.ps1", &[]);
    if let ActionKind::Command {
        timeout_seconds, ..
    } = &mut action.kind
    {
        *timeout_seconds = Some(2);
    }
    let fixture = Fixture::new(BTreeMap::from([("wait".into(), action)])).await;
    fixture.script("wait.ps1", "Set-Content -LiteralPath wait.pid -Value $PID\n[Console]::Write('READY')\nStart-Sleep -Seconds 30");
    assert_eq!(fixture.run("wait").await.status, RunStatus::TimedOut);
    let run = fixture.start("wait").await.expect("start");
    fixture.state.cancel_run(&run.id).await.expect("cancel");
    assert_eq!(fixture.finished(run).await.status, RunStatus::Canceled);
}

#[tokio::test]
async fn environment_sentinel_is_delivered_but_absent_from_metadata_and_resolver_errors() {
    const FLAG: &str = "AGENT_HOTKEYS_ENV_REGRESSION_CHILD";
    const VARIABLE: &str = "AGENT_HOTKEYS_ENV_REGRESSION_VALUE";
    const SENTINEL: &str = "SYNTHETIC_ENV_SENTINEL_56bc";
    if std::env::var(FLAG).as_deref() != Ok("1") {
        // Only this child receives synthetic values; no global test environment mutation.
        let output = timeout(Duration::from_secs(25), Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "executor::regression::environment_sentinel_is_delivered_but_absent_from_metadata_and_resolver_errors", "--nocapture"])
            .env(FLAG, "1").env(VARIABLE, SENTINEL).kill_on_drop(true).output())
            .await.expect("bounded environment test").expect("test subprocess");
        assert!(
            output.status.success(),
            "environment subprocess failed: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        return;
    }
    let template = String::from("$") + "{env.AGENT_HOTKEYS_ENV_REGRESSION_VALUE}";
    let mut receive = command("receive.ps1", &["ENV_RECEIVED"]);
    if let ActionKind::Command { args, .. } = &mut receive.kind {
        args.push(template.clone());
    }
    let mut missing = command("unused.ps1", &[]);
    if let ActionKind::Command { program, .. } = &mut missing.kind {
        *program = template.clone();
    }
    let mut absolute = missing.clone();
    if let ActionKind::Command { program, .. } = &mut absolute.kind {
        *program = format!("{}{{project.root}}/{template}.exe", '$');
    }
    let mut cwd = command("unused.ps1", &[]);
    if let ActionKind::Command {
        working_directory, ..
    } = &mut cwd.kind
    {
        *working_directory = format!("{template}.txt");
    }
    let mut asserted = command("empty.ps1", &[]);
    if let ActionKind::Command { success, .. } = &mut asserted.kind {
        success.as_mut().unwrap().files_exist = vec![format!("../{template}")];
    }
    let open = ActionDefinition {
        kind: ActionKind::Open {
            target: format!("file:///{template}"),
        },
        ..command("unused.ps1", &[])
    };
    let fixture = Fixture::new(BTreeMap::from([
        ("receive".into(), receive),
        ("missing".into(), missing),
        ("absolute".into(), absolute),
        ("cwd".into(), cwd),
        ("asserted".into(), asserted),
        ("open".into(), open),
    ]))
    .await;
    fixture.script("receive.ps1", "param([string]$Value)\nif ($Value -ceq $env:AGENT_HOTKEYS_ENV_REGRESSION_VALUE) { [Console]::Write('ENV_RECEIVED') } else { exit 9 }");
    fixture.script("empty.ps1", "exit 0");
    fixture.script(&format!("{SENTINEL}.txt"), "not a directory");
    for id in ["receive", "missing", "absolute", "cwd", "asserted", "open"] {
        let run = fixture.run(id).await;
        assert_eq!(
            run.status,
            if id == "receive" {
                RunStatus::Passed
            } else {
                RunStatus::Failed
            }
        );
        assert!(
            !serde_json::to_string(&run).unwrap().contains(SENTINEL),
            "{id} leaked value"
        );
    }
    assert!(!fixture
        .events
        .lock()
        .unwrap()
        .iter()
        .any(|event| event.contains(SENTINEL)));
    assert!(
        !fs::read_to_string(fixture.state.storage.data_dir().join("runs.jsonl"))
            .unwrap()
            .contains(SENTINEL)
    );
}

#[tokio::test]
async fn changed_manifest_project_identity_cannot_be_reapproved_into_old_registration() {
    let fixture = Fixture::new(BTreeMap::from([(
        "test".into(),
        command("effect.ps1", &[]),
    )]))
    .await;
    fixture.script(
        "effect.ps1",
        "Set-Content -LiteralPath effect.txt -Value started",
    );
    let path = fixture.root.path().join(MANIFEST_FILE_NAME);
    let mut manifest = load_manifest(&path).unwrap().manifest;
    manifest.project.id = "different-project".into();
    fs::write(&path, canonical_manifest_yaml(&manifest).unwrap()).unwrap();
    fixture.state.persisted.write().await.projects[0].approved_hash =
        Some(load_manifest(&path).unwrap().hash);
    assert!(fixture
        .start("test")
        .await
        .unwrap_err()
        .to_string()
        .contains("identity changed"));
    assert!(fixture.state.recent_runs().await.is_empty());
    assert!(!fixture.root.path().join("effect.txt").exists());
}

#[tokio::test]
async fn collector_failure_and_abandonment_cannot_report_success() {
    struct Broken;
    impl AsyncRead for Broken {
        fn poll_read(
            self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
            _: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Ready(Err(std::io::Error::other("synthetic reader failure")))
        }
    }
    let fixture = Fixture::new(BTreeMap::from([("test".into(), command("empty.ps1", &[]))])).await;
    let pump = spawn_output_pump(
        Broken,
        "stdout",
        fixture.app.handle().clone(),
        fixture.state.clone(),
        "unused".into(),
        StdoutEvidence::new(&["PASS".into()]).unwrap(),
    );
    assert!(join_output_task(Some(pump))
        .await
        .unwrap_err()
        .to_string()
        .contains("could not read"));
    let stopped = CancellationToken::new();
    struct OnDrop(CancellationToken);
    impl Drop for OnDrop {
        fn drop(&mut self) {
            self.0.cancel();
        }
    }
    let guard = OnDrop(stopped.clone());
    let task = OutputTask(tokio::spawn(async move {
        let _guard = guard;
        std::future::pending::<()>().await;
        Ok(StdoutEvidence::default())
    }));
    drop(task);
    timeout(Duration::from_secs(1), stopped.cancelled())
        .await
        .expect("collector abort");
}

#[tokio::test]
async fn concurrent_streams_preserve_complete_journal_records() {
    let fixture = Fixture::new(BTreeMap::from([(
        "mixed".into(),
        command("mixed.ps1", &["STDOUT_DONE"]),
    )]))
    .await;
    fixture.script("mixed.ps1", "1..100 | ForEach-Object { [Console]::Write(('stdout' * 500)); [Console]::Error.Write(('stderr' * 500)) }\n[Console]::Write('STDOUT_DONE')");
    let run = fixture.run("mixed").await;
    assert_eq!(run.status, RunStatus::Passed);
    let journal = fs::read_to_string(fixture.state.storage.data_dir().join("runs.jsonl")).unwrap();
    for line in journal.lines() {
        let saved: RunRecord = serde_json::from_str(line).expect("complete journal record");
        assert!(saved.output.len() <= 32 * 1024);
    }
    let replay = fixture.state.storage.load_runs().unwrap();
    assert_eq!(replay[0].status, run.status);
    assert_eq!(replay[0].output, run.output);
}
