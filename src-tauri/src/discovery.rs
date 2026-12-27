use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::Value;

use crate::{
    error::{AppError, AppResult},
    manifest::{
        canonical_manifest_yaml, manifest_path, ActionDefinition, ActionKind, CommandMode,
        Manifest, ManifestProject, SuccessRules, MANIFEST_FILE_NAME,
    },
    models::ManifestGenerationResult,
};

#[derive(Debug, Clone)]
pub struct GeneratedManifest {
    pub manifest: Manifest,
    pub detected_stacks: Vec<String>,
}

pub fn generate_manifest_file(
    project_root: &Path,
    overwrite: bool,
) -> AppResult<ManifestGenerationResult> {
    let root = canonical_project_root(project_root)?;
    let path = manifest_path(&root);

    if path.exists() && !overwrite {
        let loaded = crate::manifest::load_manifest(&path)?;
        return Ok(ManifestGenerationResult {
            manifest_path: path.to_string_lossy().into_owned(),
            generated: false,
            detected_stacks: detect_stacks(&root),
            action_ids: loaded.manifest.actions.keys().cloned().collect(),
        });
    }

    let generated = generate_starter_manifest(&root)?;
    let yaml = canonical_manifest_yaml(&generated.manifest)?;
    fs::write(&path, yaml)?;
    let _ = ensure_local_git_exclude(&root)?;

    Ok(ManifestGenerationResult {
        manifest_path: path.to_string_lossy().into_owned(),
        generated: true,
        detected_stacks: generated.detected_stacks,
        action_ids: generated.manifest.actions.keys().cloned().collect(),
    })
}

pub fn generate_starter_manifest(project_root: &Path) -> AppResult<GeneratedManifest> {
    let root = canonical_project_root(project_root)?;
    let project_id = sanitize_identifier(
        root.file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("local-project"),
    );
    let project_title = title_from_identifier(&project_id);
    let detected_stacks = detect_stacks(&root);

    let mut actions = BTreeMap::new();
    actions.insert(
        "project.open".to_owned(),
        open_action(
            "Open project",
            "Open the registered project root in its associated application.",
            ".",
            true,
            &["open", "workspace"],
            &["project"],
        ),
    );
    actions.insert(
        "project.status".to_owned(),
        command_action(
            "Show Git status",
            "Return the active branch and concise working-tree state.",
            "git",
            &["status", "--short", "--branch"],
            CommandMode::Once,
            Some(30),
            true,
            false,
            &["status", "git-status"],
            &["git", "inspection"],
            None,
        ),
    );

    let package_json = read_json(root.join("package.json"));
    if let Some(package) = &package_json {
        add_node_actions(&root, package, &mut actions);
    }

    if root.join("pyproject.toml").is_file()
        || root.join("requirements.txt").is_file()
        || root.join("setup.py").is_file()
    {
        add_python_actions(&root, &mut actions);
    }

    if root.join("Cargo.toml").is_file() {
        add_rust_actions(&mut actions);
    }

    if root.join("ProjectSettings/ProjectVersion.txt").is_file() {
        add_unity_actions(&mut actions);
    }

    add_validation_sequence(&mut actions);

    Ok(GeneratedManifest {
        manifest: Manifest {
            version: 1,
            project: ManifestProject {
                id: project_id,
                title: project_title,
            },
            actions,
        },
        detected_stacks,
    })
}

pub fn canonical_project_root(project_root: &Path) -> AppResult<PathBuf> {
    let root = project_root.canonicalize()?;
    if !root.is_dir() {
        return Err(AppError::Configuration(format!(
            "project root is not a directory: {}",
            root.display()
        )));
    }
    Ok(root)
}

pub fn infer_project_identity(project_root: &Path) -> (String, String) {
    let id = sanitize_identifier(
        project_root
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("local-project"),
    );
    let title = title_from_identifier(&id);
    (id, title)
}

pub fn detect_stacks(project_root: &Path) -> Vec<String> {
    let mut stacks = Vec::new();
    if project_root.join("package.json").is_file() {
        stacks.push("node".to_owned());
    }
    if project_root.join("src-tauri/tauri.conf.json").is_file()
        || project_root.join("src-tauri/tauri.conf.json5").is_file()
    {
        stacks.push("tauri".to_owned());
    }
    if project_root.join("pyproject.toml").is_file()
        || project_root.join("requirements.txt").is_file()
        || project_root.join("setup.py").is_file()
    {
        stacks.push("python".to_owned());
    }
    if project_root.join("Cargo.toml").is_file() {
        stacks.push("rust".to_owned());
    }
    if project_root
        .join("ProjectSettings/ProjectVersion.txt")
        .is_file()
    {
        stacks.push("unity".to_owned());
    }
    if stacks.is_empty() {
        stacks.push("generic".to_owned());
    }
    stacks
}

pub fn ensure_local_git_exclude(project_root: &Path) -> AppResult<bool> {
    let exclude_path = resolve_git_exclude(project_root);
    let Some(exclude_path) = exclude_path else {
        return Ok(false);
    };

    if let Some(parent) = exclude_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut content = if exclude_path.is_file() {
        fs::read_to_string(&exclude_path)?
    } else {
        String::new()
    };
    if content
        .lines()
        .any(|line| line.trim() == MANIFEST_FILE_NAME)
    {
        return Ok(false);
    }

    if !content.is_empty() && !content.ends_with('\n') {
        content.push('\n');
    }
    content.push_str("\n# Local Agent Hotkeys actions\n");
    content.push_str(MANIFEST_FILE_NAME);
    content.push('\n');
    fs::write(exclude_path, content)?;
    Ok(true)
}

fn resolve_git_exclude(project_root: &Path) -> Option<PathBuf> {
    let output = Command::new("git")
        .arg("-C")
        .arg(project_root)
        .args([
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "info/exclude",
        ])
        .output()
        .ok();

    if let Some(output) = output.filter(|result| result.status.success()) {
        let value = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !value.is_empty() {
            return Some(PathBuf::from(value));
        }
    }

    let fallback = project_root.join(".git/info/exclude");
    project_root.join(".git").is_dir().then_some(fallback)
}

fn add_node_actions(
    root: &Path,
    package: &Value,
    actions: &mut BTreeMap<String, ActionDefinition>,
) {
    let Some(scripts) = package.get("scripts").and_then(Value::as_object) else {
        return;
    };
    let manager = package_manager(root);

    if scripts.contains_key("dev") {
        actions.insert(
            "project.start".to_owned(),
            script_action(
                "Start development service",
                "Run the package development script as a managed service.",
                &manager,
                "dev",
                CommandMode::Service,
                None,
                true,
            ),
        );
    } else if scripts.contains_key("start") {
        actions.insert(
            "project.start".to_owned(),
            script_action(
                "Start project service",
                "Run the package start script as a managed service.",
                &manager,
                "start",
                CommandMode::Service,
                None,
                true,
            ),
        );
    }

    for (script, id, title, timeout, tags) in [
        (
            "test",
            "project.test",
            "Run test suite",
            900,
            vec!["test", "validation"],
        ),
        (
            "typecheck",
            "project.typecheck",
            "Run type checking",
            600,
            vec!["types", "validation"],
        ),
        (
            "lint",
            "project.lint",
            "Run lint checks",
            600,
            vec!["lint", "validation"],
        ),
        (
            "build",
            "project.build",
            "Build project",
            1_200,
            vec!["build", "validation"],
        ),
    ] {
        if scripts.contains_key(script) {
            let mut action = script_action(
                title,
                &format!("Run the package '{script}' script."),
                &manager,
                script,
                CommandMode::Once,
                Some(timeout),
                true,
            );
            action.tags = tags.into_iter().map(str::to_owned).collect();
            actions.insert(id.to_owned(), action);
        }
    }

    if root.join("src-tauri").is_dir() && scripts.contains_key("tauri") {
        actions.insert(
            "app.tauri.dev".to_owned(),
            script_action(
                "Start Tauri development app",
                "Launch the desktop application through the package Tauri script.",
                &manager,
                "tauri",
                CommandMode::Service,
                None,
                true,
            ),
        );
    }
}

fn add_python_actions(root: &Path, actions: &mut BTreeMap<String, ActionDefinition>) {
    actions.entry("project.test".to_owned()).or_insert_with(|| {
        command_action(
            "Run Python tests",
            "Execute pytest through the active Python environment.",
            "python",
            &["-m", "pytest"],
            CommandMode::Once,
            Some(900),
            true,
            false,
            &["test", "pytest"],
            &["python", "test", "validation"],
            None,
        )
    });

    let pyproject = fs::read_to_string(root.join("pyproject.toml")).unwrap_or_default();
    if pyproject.contains("[tool.ruff") || pyproject.contains("ruff") {
        actions.entry("project.lint".to_owned()).or_insert_with(|| {
            command_action(
                "Run Ruff",
                "Run Python lint checks with Ruff.",
                "python",
                &["-m", "ruff", "check", "."],
                CommandMode::Once,
                Some(600),
                true,
                false,
                &["lint", "ruff"],
                &["python", "lint", "validation"],
                None,
            )
        });
    }
    if pyproject.contains("[tool.mypy") || pyproject.contains("mypy") {
        actions
            .entry("project.typecheck".to_owned())
            .or_insert_with(|| {
                command_action(
                    "Run mypy",
                    "Run static type checking with mypy.",
                    "python",
                    &["-m", "mypy", "."],
                    CommandMode::Once,
                    Some(900),
                    true,
                    false,
                    &["types", "mypy"],
                    &["python", "types", "validation"],
                    None,
                )
            });
    }
}

fn add_rust_actions(actions: &mut BTreeMap<String, ActionDefinition>) {
    actions.entry("project.test".to_owned()).or_insert_with(|| {
        command_action(
            "Run Cargo tests",
            "Compile and execute the Rust test suite.",
            "cargo",
            &["test", "--all-targets"],
            CommandMode::Once,
            Some(1_200),
            true,
            false,
            &["test", "cargo-test"],
            &["rust", "test", "validation"],
            None,
        )
    });
    actions
        .entry("project.build".to_owned())
        .or_insert_with(|| {
            command_action(
                "Build Rust project",
                "Build all configured Rust targets.",
                "cargo",
                &["build", "--all-targets"],
                CommandMode::Once,
                Some(1_200),
                true,
                false,
                &["build", "cargo-build"],
                &["rust", "build", "validation"],
                None,
            )
        });
    actions.entry("project.lint".to_owned()).or_insert_with(|| {
        command_action(
            "Run Clippy",
            "Run Clippy across all targets and deny warnings.",
            "cargo",
            &["clippy", "--all-targets", "--", "-D", "warnings"],
            CommandMode::Once,
            Some(1_200),
            true,
            false,
            &["lint", "clippy"],
            &["rust", "lint", "validation"],
            None,
        )
    });
}

fn add_unity_actions(actions: &mut BTreeMap<String, ActionDefinition>) {
    actions.insert(
        "unity.open".to_owned(),
        command_action(
            "Open Unity project",
            "Launch the configured Unity Editor for this project.",
            "${env.UNITY_EDITOR}",
            &["-projectPath", "${project.root}"],
            CommandMode::Service,
            None,
            true,
            false,
            &["unity", "editor"],
            &["unity", "service"],
            None,
        ),
    );
    actions.insert(
        "unity.test.editmode".to_owned(),
        command_action(
            "Run Unity EditMode tests",
            "Execute EditMode tests in batch mode and write results under Library/AgentHotkeys.",
            "${env.UNITY_EDITOR}",
            &[
                "-batchmode",
                "-quit",
                "-projectPath",
                "${project.root}",
                "-runTests",
                "-testPlatform",
                "editmode",
                "-testResults",
                "${project.root}/Library/AgentHotkeys/editmode-results.xml",
            ],
            CommandMode::Once,
            Some(3_600),
            true,
            false,
            &["unity-editmode"],
            &["unity", "test", "validation"],
            None,
        ),
    );
    actions.insert(
        "unity.test.playmode".to_owned(),
        command_action(
            "Run Unity PlayMode tests",
            "Execute PlayMode tests in batch mode and write results under Library/AgentHotkeys.",
            "${env.UNITY_EDITOR}",
            &[
                "-batchmode",
                "-quit",
                "-projectPath",
                "${project.root}",
                "-runTests",
                "-testPlatform",
                "playmode",
                "-testResults",
                "${project.root}/Library/AgentHotkeys/playmode-results.xml",
            ],
            CommandMode::Once,
            Some(3_600),
            true,
            false,
            &["unity-playmode"],
            &["unity", "test", "validation"],
            None,
        ),
    );
}

fn add_validation_sequence(actions: &mut BTreeMap<String, ActionDefinition>) {
    let preferred = [
        "project.typecheck",
        "project.lint",
        "project.test",
        "project.build",
    ];
    let steps: Vec<String> = preferred
        .into_iter()
        .filter(|id| actions.contains_key(*id))
        .map(str::to_owned)
        .collect();
    if steps.len() < 2 {
        return;
    }

    actions.insert(
        "project.validate".to_owned(),
        ActionDefinition {
            title: "Validate project".to_owned(),
            description: Some(
                "Run the registered local validation actions in a deterministic order.".to_owned(),
            ),
            aliases: vec!["validate".to_owned(), "check".to_owned()],
            tags: vec!["validation".to_owned(), "sequence".to_owned()],
            shortcut: None,
            agent_safe: true,
            confirmation_required: false,
            kind: ActionKind::Sequence { steps },
        },
    );
}

fn package_manager(root: &Path) -> String {
    if root.join("pnpm-lock.yaml").is_file() {
        "pnpm".to_owned()
    } else if root.join("yarn.lock").is_file() {
        "yarn".to_owned()
    } else if root.join("bun.lockb").is_file() || root.join("bun.lock").is_file() {
        "bun".to_owned()
    } else {
        "npm".to_owned()
    }
}

fn script_action(
    title: &str,
    description: &str,
    manager: &str,
    script: &str,
    mode: CommandMode,
    timeout_seconds: Option<u64>,
    agent_safe: bool,
) -> ActionDefinition {
    let args = match manager {
        "npm" if script == "test" => vec!["test".to_owned()],
        "npm" => vec!["run".to_owned(), script.to_owned()],
        _ => vec![script.to_owned()],
    };
    ActionDefinition {
        title: title.to_owned(),
        description: Some(description.to_owned()),
        aliases: vec![script.to_owned()],
        tags: vec!["node".to_owned()],
        shortcut: None,
        agent_safe,
        confirmation_required: false,
        kind: ActionKind::Command {
            program: manager.to_owned(),
            args,
            working_directory: ".".to_owned(),
            mode,
            timeout_seconds,
            startup_grace_seconds: Some(1),
            env: BTreeMap::new(),
            success: None,
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn command_action(
    title: &str,
    description: &str,
    program: &str,
    args: &[&str],
    mode: CommandMode,
    timeout_seconds: Option<u64>,
    agent_safe: bool,
    confirmation_required: bool,
    aliases: &[&str],
    tags: &[&str],
    success: Option<SuccessRules>,
) -> ActionDefinition {
    ActionDefinition {
        title: title.to_owned(),
        description: Some(description.to_owned()),
        aliases: aliases.iter().map(|value| (*value).to_owned()).collect(),
        tags: tags.iter().map(|value| (*value).to_owned()).collect(),
        shortcut: None,
        agent_safe,
        confirmation_required,
        kind: ActionKind::Command {
            program: program.to_owned(),
            args: args.iter().map(|value| (*value).to_owned()).collect(),
            working_directory: ".".to_owned(),
            mode,
            timeout_seconds,
            startup_grace_seconds: Some(1),
            env: BTreeMap::new(),
            success,
        },
    }
}

fn open_action(
    title: &str,
    description: &str,
    target: &str,
    agent_safe: bool,
    aliases: &[&str],
    tags: &[&str],
) -> ActionDefinition {
    ActionDefinition {
        title: title.to_owned(),
        description: Some(description.to_owned()),
        aliases: aliases.iter().map(|value| (*value).to_owned()).collect(),
        tags: tags.iter().map(|value| (*value).to_owned()).collect(),
        shortcut: None,
        agent_safe,
        confirmation_required: false,
        kind: ActionKind::Open {
            target: target.to_owned(),
        },
    }
}

fn sanitize_identifier(value: &str) -> String {
    let mut output = String::new();
    let mut previous_dash = false;
    for character in value.to_lowercase().chars() {
        if character.is_ascii_alphanumeric() || matches!(character, '.' | '_') {
            output.push(character);
            previous_dash = false;
        } else if !previous_dash {
            output.push('-');
            previous_dash = true;
        }
    }
    let trimmed = output.trim_matches('-').trim_start_matches(['.', '_']);
    if trimmed.is_empty() {
        "local-project".to_owned()
    } else {
        trimmed.chars().take(128).collect()
    }
}

fn title_from_identifier(value: &str) -> String {
    value
        .split(['-', '_', '.'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut characters = part.chars();
            match characters.next() {
                Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn read_json(path: PathBuf) -> Option<Value> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_repository_names() {
        assert_eq!(sanitize_identifier("My Cool_App"), "my-cool_app");
        assert_eq!(sanitize_identifier(".hidden"), "hidden");
        assert_eq!(sanitize_identifier("_private"), "private");
        assert_eq!(sanitize_identifier("...___"), "local-project");
        assert_eq!(title_from_identifier("my-cool_app"), "My Cool App");
    }

    #[test]
    fn generates_generic_actions() {
        let directory = tempfile::tempdir().expect("tempdir");
        let generated = generate_starter_manifest(directory.path()).expect("manifest");
        assert!(generated.manifest.actions.contains_key("project.open"));
        assert!(generated.manifest.actions.contains_key("project.status"));
        assert!(generated
            .manifest
            .actions
            .values()
            .all(|action| action.shortcut.is_none()));
    }

    #[test]
    fn detects_node_project() {
        let directory = tempfile::tempdir().expect("tempdir");
        fs::write(
            directory.path().join("package.json"),
            r#"{"scripts":{"dev":"vite","test":"vitest","build":"vite build"}}"#,
        )
        .expect("package");
        let generated = generate_starter_manifest(directory.path()).expect("manifest");
        assert!(generated.detected_stacks.contains(&"node".to_owned()));
        assert!(generated.manifest.actions.contains_key("project.start"));
        assert!(generated.manifest.actions.contains_key("project.validate"));
    }

    #[test]
    fn local_exclude_is_idempotent_for_standard_git_directory() {
        let directory = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(directory.path().join(".git/info")).expect("git dirs");
        assert!(ensure_local_git_exclude(directory.path()).expect("first"));
        assert!(!ensure_local_git_exclude(directory.path()).expect("second"));
    }
    #[test]
    fn every_generated_stack_round_trips_through_the_strict_loader() {
        for stack in ["generic", "node", "python", "rust", "unity", "combined"] {
            let root = tempfile::tempdir().unwrap();
            if matches!(stack, "node" | "combined") {
                fs::write(root.path().join("package.json"),
                    r#"{"scripts":{"dev":"vite","typecheck":"tsc","lint":"eslint","test":"vitest","build":"vite build"}}"#).unwrap();
            }
            if matches!(stack, "python" | "combined") {
                fs::write(
                    root.path().join("pyproject.toml"),
                    "[project]\nname='fixture'",
                )
                .unwrap();
            }
            if matches!(stack, "rust" | "combined") {
                fs::write(root.path().join("Cargo.toml"), "[package]\nname='fixture'").unwrap();
            }
            if matches!(stack, "unity" | "combined") {
                fs::create_dir(root.path().join("ProjectSettings")).unwrap();
                fs::write(
                    root.path().join("ProjectSettings/ProjectVersion.txt"),
                    "fixture",
                )
                .unwrap();
            }
            generate_manifest_file(root.path(), false).unwrap();
            crate::manifest::load_manifest(&manifest_path(root.path())).expect(stack);
        }
    }
}
