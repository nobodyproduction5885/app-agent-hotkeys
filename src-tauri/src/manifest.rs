use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt, fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use regex::Regex;
use serde::{
    de::{self, MapAccess, Visitor},
    Deserialize, Deserializer, Serialize,
};
use sha2::{Digest, Sha256};

use crate::{
    error::{AppError, AppResult},
    models::ActionType,
};

mod contract;
mod templates;

pub const MANIFEST_FILE_NAME: &str = ".agent-hotkeys.local.yaml";
pub const SUPPORTED_MANIFEST_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    pub project: ManifestProject,
    #[serde(deserialize_with = "deserialize_unique_actions")]
    pub actions: BTreeMap<String, ActionDefinition>,
}

fn deserialize_unique_actions<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<String, ActionDefinition>, D::Error>
where
    D: Deserializer<'de>,
{
    struct UniqueActionsVisitor;

    impl<'de> Visitor<'de> for UniqueActionsVisitor {
        type Value = BTreeMap<String, ActionDefinition>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a map of uniquely named actions")
        }

        fn visit_map<M>(self, mut access: M) -> Result<Self::Value, M::Error>
        where
            M: MapAccess<'de>,
        {
            let mut actions = BTreeMap::new();
            while let Some((id, action)) = access.next_entry::<String, ActionDefinition>()? {
                if actions.insert(id.clone(), action).is_some() {
                    return Err(de::Error::custom(format!("duplicate action id '{id}'")));
                }
            }
            Ok(actions)
        }
    }

    deserializer.deserialize_map(UniqueActionsVisitor)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestProject {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionDefinition {
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
    #[serde(default)]
    pub agent_safe: bool,
    #[serde(default)]
    pub confirmation_required: bool,
    #[serde(flatten)]
    pub kind: ActionKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ActionKind {
    Command {
        program: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default = "default_working_directory")]
        working_directory: String,
        #[serde(default)]
        mode: CommandMode,
        timeout_seconds: Option<u64>,
        #[serde(default)]
        startup_grace_seconds: Option<u64>,
        #[serde(default)]
        env: BTreeMap<String, String>,
        #[serde(default)]
        success: Option<SuccessRules>,
    },
    Open {
        target: String,
    },
    Sequence {
        steps: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CommandMode {
    #[default]
    Once,
    Service,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SuccessRules {
    #[serde(default = "default_exit_codes")]
    pub exit_codes: Vec<i32>,
    #[serde(default)]
    pub files_exist: Vec<String>,
    #[serde(default)]
    pub stdout_contains: Vec<String>,
}

impl Default for SuccessRules {
    fn default() -> Self {
        Self {
            exit_codes: default_exit_codes(),
            files_exist: Vec::new(),
            stdout_contains: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct LoadedManifest {
    pub manifest: Manifest,
    pub raw_yaml: String,
    pub hash: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectDefinition {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ActionSummary {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub action_type: ActionType,
    pub aliases: Vec<String>,
    pub tags: Vec<String>,
    pub shortcut: Option<String>,
    pub agent_safe: bool,
    pub confirmation_required: bool,
    pub mode: Option<CommandMode>,
    pub timeout_seconds: Option<u64>,
    pub program: Option<String>,
    pub args: Vec<String>,
    pub target: Option<String>,
    pub steps: Vec<String>,
    pub success: Option<SuccessRules>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ManifestInspection {
    pub project: ProjectDefinition,
    pub project_root: String,
    pub manifest_path: String,
    pub manifest_hash: String,
    pub approved_hash: Option<String>,
    pub trusted: bool,
    pub raw_yaml: String,
    pub actions: Vec<ActionSummary>,
    pub warnings: Vec<String>,
}

impl ActionDefinition {
    pub fn action_type(&self) -> ActionType {
        match &self.kind {
            ActionKind::Command { .. } => ActionType::Command,
            ActionKind::Open { .. } => ActionType::Open,
            ActionKind::Sequence { .. } => ActionType::Sequence,
        }
    }

    pub fn to_summary(&self, id: &str) -> ActionSummary {
        let (mode, timeout_seconds, program, args, target, steps, success) = match &self.kind {
            ActionKind::Command {
                mode,
                timeout_seconds,
                program,
                args,
                success,
                ..
            } => (
                Some(*mode),
                *timeout_seconds,
                Some(program.clone()),
                args.clone(),
                None,
                Vec::new(),
                success.clone(),
            ),
            ActionKind::Open { target } => (
                None,
                None,
                None,
                Vec::new(),
                Some(target.clone()),
                Vec::new(),
                None,
            ),
            ActionKind::Sequence { steps } => {
                (None, None, None, Vec::new(), None, steps.clone(), None)
            }
        };

        ActionSummary {
            id: id.to_owned(),
            title: self.title.clone(),
            description: self.description.clone(),
            action_type: self.action_type(),
            aliases: self.aliases.clone(),
            tags: self.tags.clone(),
            shortcut: self.shortcut.clone(),
            agent_safe: self.agent_safe,
            confirmation_required: self.confirmation_required,
            mode,
            timeout_seconds,
            program,
            args,
            target,
            steps,
            success,
        }
    }
}

pub fn manifest_path(project_root: &Path) -> PathBuf {
    project_root.join(MANIFEST_FILE_NAME)
}

pub fn load_manifest(path: &Path) -> AppResult<LoadedManifest> {
    if !path.is_file() {
        return Err(AppError::ManifestNotFound(path.to_path_buf()));
    }

    let raw_yaml = fs::read_to_string(path)?;
    contract::validate_document(&raw_yaml)?;
    let manifest: Manifest = serde_yaml::from_str(&raw_yaml)?;
    validate_manifest(&manifest)?;

    let normalized = raw_yaml.replace("\r\n", "\n");
    let hash = hex::encode(Sha256::digest(normalized.as_bytes()));

    Ok(LoadedManifest {
        manifest,
        raw_yaml,
        hash,
        path: path.to_path_buf(),
    })
}

pub fn inspect_manifest(
    loaded: &LoadedManifest,
    project_root: &Path,
    approved_hash: Option<String>,
) -> ManifestInspection {
    let trusted = approved_hash.as_deref() == Some(loaded.hash.as_str());
    let actions = loaded
        .manifest
        .actions
        .iter()
        .map(|(id, action)| action.to_summary(id))
        .collect();

    let mut warnings = Vec::new();
    if !trusted {
        warnings.push(match approved_hash.as_ref() {
            Some(_) => "Manifest changed after its last approval.".to_owned(),
            None => "Manifest has not been approved on this machine.".to_owned(),
        });
    }
    if loaded
        .manifest
        .actions
        .values()
        .any(|action| !action.agent_safe)
    {
        warnings.push(
            "Human-only actions are hidden and denied while Agent mode is active.".to_owned(),
        );
    }

    ManifestInspection {
        project: ProjectDefinition {
            id: loaded.manifest.project.id.clone(),
            title: loaded.manifest.project.title.clone(),
        },
        project_root: project_root.to_string_lossy().into_owned(),
        manifest_path: loaded.path.to_string_lossy().into_owned(),
        manifest_hash: loaded.hash.clone(),
        approved_hash,
        trusted,
        raw_yaml: loaded.raw_yaml.clone(),
        actions,
        warnings,
    }
}

pub fn validate_manifest(manifest: &Manifest) -> AppResult<()> {
    if manifest.version != SUPPORTED_MANIFEST_VERSION {
        return Err(AppError::ManifestValidation(format!(
            "unsupported version {}; expected {}",
            manifest.version, SUPPORTED_MANIFEST_VERSION
        )));
    }

    validate_identifier("project.id", &manifest.project.id)?;
    if manifest.project.title.trim().is_empty() {
        return Err(AppError::ManifestValidation(
            "project.title cannot be empty".to_owned(),
        ));
    }
    if manifest.actions.is_empty() {
        return Err(AppError::ManifestValidation(
            "at least one action is required".to_owned(),
        ));
    }
    if manifest.actions.len() > 500 {
        return Err(AppError::ManifestValidation(
            "a manifest cannot contain more than 500 actions".to_owned(),
        ));
    }

    let mut aliases = HashMap::<String, String>::new();
    let mut shortcuts = HashMap::<String, String>::new();
    for (id, action) in &manifest.actions {
        validate_identifier("action id", id)?;
        validate_action(id, action)?;

        for alias in &action.aliases {
            validate_identifier("action alias", alias)?;
            if manifest.actions.contains_key(alias) {
                return Err(AppError::ManifestValidation(format!(
                    "alias '{alias}' conflicts with an action id"
                )));
            }
            if let Some(existing) = aliases.insert(alias.clone(), id.clone()) {
                return Err(AppError::ManifestValidation(format!(
                    "alias '{alias}' is shared by '{existing}' and '{id}'"
                )));
            }
        }

        if let Some(shortcut) = &action.shortcut {
            let identity = normalize_shortcut_identity(shortcut).map_err(|reason| {
                AppError::ManifestValidation(format!(
                    "action '{id}' has invalid shortcut '{shortcut}': {reason}"
                ))
            })?;
            if let Some(existing) = shortcuts.insert(identity, id.clone()) {
                return Err(AppError::ManifestValidation(format!(
                    "shortcut '{shortcut}' is shared by '{existing}' and '{id}'"
                )));
            }
        }
    }

    for (id, action) in &manifest.actions {
        if let ActionKind::Sequence { steps } = &action.kind {
            if steps.is_empty() {
                return Err(AppError::ManifestValidation(format!(
                    "sequence '{id}' must contain at least one step"
                )));
            }
            for step in steps {
                let referenced = manifest.actions.get(step).ok_or_else(|| {
                    AppError::ManifestValidation(format!(
                        "sequence '{id}' references unknown action '{step}'"
                    ))
                })?;
                if matches!(
                    &referenced.kind,
                    ActionKind::Command {
                        mode: CommandMode::Service,
                        ..
                    }
                ) {
                    return Err(AppError::ManifestValidation(format!(
                        "sequence '{id}' cannot contain service action '{step}' in manifest version 1"
                    )));
                }
            }
        }
    }

    validate_sequence_cycles(manifest)?;
    contract::validate_sequence_policy(manifest)?;
    Ok(())
}

pub fn normalize_shortcut_identity(value: &str) -> Result<String, String> {
    if value.is_empty() || value.trim() != value {
        return Err("shortcut cannot be empty or contain surrounding whitespace".to_owned());
    }
    if value.chars().any(char::is_control) {
        return Err("shortcut cannot contain control characters".to_owned());
    }

    let tokens: Vec<&str> = value.split('+').collect();
    if tokens.len() < 2
        || tokens
            .iter()
            .any(|token| token.is_empty() || token.trim() != *token)
    {
        return Err(
            "shortcut must contain at least one modifier and one key separated by '+'".to_owned(),
        );
    }

    let mut modifiers = HashSet::<&'static str>::new();
    let mut key = None::<String>;
    for token in tokens {
        if !token
            .chars()
            .all(|character| character.is_ascii_alphanumeric())
        {
            return Err(format!("unsupported token '{token}'"));
        }

        let normalized = token.to_ascii_lowercase();
        let modifier = match normalized.as_str() {
            "ctrl" | "control" | "commandorcontrol" | "cmdorcontrol" | "cmdorctrl" => Some("ctrl"),
            "alt" => Some("alt"),
            "shift" => Some("shift"),
            "cmd" | "command" | "meta" | "super" => Some("meta"),
            _ => None,
        };

        if let Some(modifier) = modifier {
            if !modifiers.insert(modifier) {
                return Err(format!("repeated modifier '{token}'"));
            }
        } else if key.replace(normalized).is_some() {
            return Err("shortcut must contain exactly one non-modifier key".to_owned());
        }
    }

    let key = key.ok_or_else(|| "shortcut must contain one non-modifier key".to_owned())?;
    if modifiers.is_empty() {
        return Err("shortcut must contain at least one modifier".to_owned());
    }

    let mut parts = Vec::new();
    for modifier in ["ctrl", "alt", "shift", "meta"] {
        if modifiers.contains(modifier) {
            parts.push(modifier.to_owned());
        }
    }
    parts.push(key);
    Ok(parts.join("+"))
}

fn validate_action(id: &str, action: &ActionDefinition) -> AppResult<()> {
    if action.title.trim().is_empty() {
        return Err(AppError::ManifestValidation(format!(
            "action '{id}' title cannot be empty"
        )));
    }
    if action.title.len() > 160 {
        return Err(AppError::ManifestValidation(format!(
            "action '{id}' title is too long"
        )));
    }
    if action.aliases.len() > 20 || action.tags.len() > 20 {
        return Err(AppError::ManifestValidation(format!(
            "action '{id}' has too many aliases or tags"
        )));
    }

    match &action.kind {
        ActionKind::Command {
            program,
            args,
            working_directory,
            timeout_seconds,
            startup_grace_seconds,
            env,
            success,
            ..
        } => {
            if program.trim().is_empty() {
                return Err(AppError::ManifestValidation(format!(
                    "command action '{id}' program cannot be empty"
                )));
            }
            if args.len() > 200 {
                return Err(AppError::ManifestValidation(format!(
                    "command action '{id}' has more than 200 arguments"
                )));
            }
            if working_directory.trim().is_empty() {
                return Err(AppError::ManifestValidation(format!(
                    "command action '{id}' working_directory cannot be empty"
                )));
            }
            if matches!(*timeout_seconds, Some(0 | 86_401..)) {
                return Err(AppError::ManifestValidation(format!(
                    "command action '{id}' timeout_seconds must be between 1 and 86400"
                )));
            }
            if matches!(*startup_grace_seconds, Some(0 | 301..)) {
                return Err(AppError::ManifestValidation(format!(
                    "command action '{id}' startup_grace_seconds must be between 1 and 300"
                )));
            }
            for name in env.keys() {
                validate_environment_name(id, name)?;
            }
            if let Some(rules) = success {
                if rules.exit_codes.is_empty() {
                    return Err(AppError::ManifestValidation(format!(
                        "command action '{id}' success.exit_codes cannot be empty"
                    )));
                }
                if rules.files_exist.len() > 100 || rules.stdout_contains.len() > 100 {
                    return Err(AppError::ManifestValidation(format!(
                        "command action '{id}' has too many success assertions"
                    )));
                }
                if rules
                    .stdout_contains
                    .iter()
                    .any(|marker| marker.is_empty() || marker.len() > 4096)
                {
                    return Err(AppError::ManifestValidation(format!(
                        "command action '{id}' stdout markers must contain 1 to 4096 UTF-8 bytes"
                    )));
                }
            }
        }
        ActionKind::Open { target } => {
            if target.trim().is_empty() {
                return Err(AppError::ManifestValidation(format!(
                    "open action '{id}' target cannot be empty"
                )));
            }
        }
        ActionKind::Sequence { steps } => {
            if steps.len() > 100 {
                return Err(AppError::ManifestValidation(format!(
                    "sequence '{id}' cannot contain more than 100 steps"
                )));
            }
        }
    }
    Ok(())
}

fn validate_identifier(label: &str, value: &str) -> AppResult<()> {
    static IDENTIFIER: OnceLock<Regex> = OnceLock::new();
    let regex = IDENTIFIER
        .get_or_init(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,127}$").expect("valid regex"));
    if regex.is_match(value) {
        Ok(())
    } else {
        Err(AppError::ManifestValidation(format!(
            "{label} '{value}' must use lowercase letters, numbers, dots, underscores, or hyphens"
        )))
    }
}

fn validate_environment_name(action_id: &str, value: &str) -> AppResult<()> {
    static ENV_NAME: OnceLock<Regex> = OnceLock::new();
    let regex =
        ENV_NAME.get_or_init(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*$").expect("valid regex"));
    if regex.is_match(value) {
        Ok(())
    } else {
        Err(AppError::ManifestValidation(format!(
            "action '{action_id}' has invalid environment name '{value}'"
        )))
    }
}

fn validate_sequence_cycles(manifest: &Manifest) -> AppResult<()> {
    fn visit(
        id: &str,
        manifest: &Manifest,
        visiting: &mut HashSet<String>,
        visited: &mut HashSet<String>,
    ) -> AppResult<()> {
        if visited.contains(id) {
            return Ok(());
        }
        if !visiting.insert(id.to_owned()) {
            return Err(AppError::ManifestValidation(format!(
                "sequence cycle detected at '{id}'"
            )));
        }

        if let Some(ActionDefinition {
            kind: ActionKind::Sequence { steps },
            ..
        }) = manifest.actions.get(id)
        {
            for step in steps {
                if matches!(
                    manifest.actions.get(step).map(|action| &action.kind),
                    Some(ActionKind::Sequence { .. })
                ) {
                    visit(step, manifest, visiting, visited)?;
                }
            }
        }

        visiting.remove(id);
        visited.insert(id.to_owned());
        Ok(())
    }

    let mut visiting = HashSet::new();
    let mut visited = HashSet::new();
    for (id, action) in &manifest.actions {
        if matches!(&action.kind, ActionKind::Sequence { .. }) {
            visit(id, manifest, &mut visiting, &mut visited)?;
        }
    }
    Ok(())
}

pub fn expand_template(
    value: &str,
    project_root: &Path,
    manifest_directory: &Path,
) -> AppResult<String> {
    templates::expand(value, project_root, manifest_directory)
}

pub fn canonical_manifest_yaml(manifest: &Manifest) -> AppResult<String> {
    let mut yaml = serde_yaml::to_string(manifest)?;
    if !yaml.ends_with('\n') {
        yaml.push('\n');
    }
    Ok(yaml)
}

fn default_working_directory() -> String {
    ".".to_owned()
}

fn default_exit_codes() -> Vec<i32> {
    vec![0]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_manifest() -> Manifest {
        serde_yaml::from_str(
            r#"
version: 1
project:
  id: demo-project
  title: Demo Project
actions:
  project.test:
    title: Run tests
    type: command
    program: cargo
    args: [test]
    shortcut: Ctrl+Alt+2
    agent_safe: true
  project.validate:
    title: Validate
    type: sequence
    steps: [project.test]
    agent_safe: true
"#,
        )
        .expect("sample manifest")
    }

    #[test]
    fn validates_a_minimal_manifest() {
        validate_manifest(&sample_manifest()).expect("valid manifest");
    }

    #[test]
    fn exposes_shortcuts_in_action_summaries() {
        let manifest = sample_manifest();
        let summary = manifest
            .actions
            .get("project.test")
            .expect("test action")
            .to_summary("project.test");
        assert_eq!(summary.shortcut.as_deref(), Some("Ctrl+Alt+2"));
    }

    #[test]
    fn normalizes_shortcut_aliases_and_modifier_order() {
        assert_eq!(
            normalize_shortcut_identity("Alt+Control+K").expect("shortcut"),
            "ctrl+alt+k"
        );
        assert_eq!(
            normalize_shortcut_identity("CmdOrCtrl+Shift+F6").expect("shortcut"),
            "ctrl+shift+f6"
        );
    }

    #[test]
    fn rejects_duplicate_shortcuts_after_normalization() {
        let manifest: Manifest = serde_yaml::from_str(
            r#"
version: 1
project: { id: demo, title: Demo }
actions:
  one:
    title: One
    type: open
    target: https://example.com/one
    shortcut: Ctrl+Alt+K
  two:
    title: Two
    type: open
    target: https://example.com/two
    shortcut: Alt+Control+k
"#,
        )
        .expect("parse");
        let error = validate_manifest(&manifest).expect_err("duplicate shortcut");
        assert!(error
            .to_string()
            .contains("shortcut 'Alt+Control+k' is shared"));
    }

    #[test]
    fn rejects_malformed_shortcuts() {
        let manifest: Manifest = serde_yaml::from_str(
            r#"
version: 1
project: { id: demo, title: Demo }
actions:
  one:
    title: One
    type: open
    target: https://example.com/one
    shortcut: F6
"#,
        )
        .expect("parse");
        let error = validate_manifest(&manifest).expect_err("missing modifier");
        assert!(error
            .to_string()
            .contains("must contain at least one modifier"));
    }

    #[test]
    fn rejects_sequence_cycles() {
        let manifest: Manifest = serde_yaml::from_str(
            r#"
version: 1
project: { id: demo, title: Demo }
actions:
  one:
    title: One
    type: sequence
    steps: [two]
  two:
    title: Two
    type: sequence
    steps: [one]
"#,
        )
        .expect("parse");
        assert!(validate_manifest(&manifest).is_err());
    }

    #[test]
    fn rejects_duplicate_action_ids_during_yaml_parse() {
        let error = serde_yaml::from_str::<Manifest>(
            r#"
version: 1
project: { id: demo, title: Demo }
actions:
  duplicate:
    title: First
    type: open
    target: https://example.com/first
  duplicate:
    title: Second
    type: open
    target: https://example.com/second
"#,
        )
        .expect_err("duplicate action id");
        assert!(error.to_string().to_lowercase().contains("duplicate"));
    }

    #[test]
    fn rejects_duplicate_aliases() {
        let manifest: Manifest = serde_yaml::from_str(
            r#"
version: 1
project: { id: demo, title: Demo }
actions:
  one:
    title: One
    type: open
    target: https://example.com/one
    aliases: [shared]
  two:
    title: Two
    type: open
    target: https://example.com/two
    aliases: [shared]
"#,
        )
        .expect("parse");
        let error = validate_manifest(&manifest).expect_err("duplicate alias");
        assert!(error.to_string().contains("alias 'shared' is shared"));
    }

    #[test]
    fn rejects_services_embedded_in_sequences() {
        let manifest: Manifest = serde_yaml::from_str(
            r#"
version: 1
project: { id: demo, title: Demo }
actions:
  service:
    title: Service
    type: command
    program: service.exe
    mode: service
  sequence:
    title: Sequence
    type: sequence
    steps: [service]
"#,
        )
        .expect("parse");
        let error = validate_manifest(&manifest).expect_err("service sequence");
        assert!(error.to_string().contains("cannot contain service action"));
    }

    #[test]
    fn missing_environment_reference_is_actionable() {
        const NAME: &str = "AGENT_HOTKEYS_TEST_VARIABLE_THAT_MUST_NOT_EXIST";
        std::env::remove_var(NAME);
        let error = expand_template(
            &format!("${{env.{NAME}}}"),
            Path::new("/tmp/project"),
            Path::new("/tmp/project"),
        )
        .expect_err("missing environment variable");
        assert!(error.to_string().contains(&format!(
            "required environment variable '{NAME}' is not defined"
        )));
    }

    #[test]
    fn changed_manifest_invalidates_approval() {
        let root = tempfile::tempdir().expect("root");
        let path = root.path().join(MANIFEST_FILE_NAME);
        std::fs::write(
            &path,
            canonical_manifest_yaml(&sample_manifest()).expect("yaml"),
        )
        .expect("write manifest");
        let approved = load_manifest(&path).expect("approved manifest");
        assert!(inspect_manifest(&approved, root.path(), Some(approved.hash.clone())).trusted);

        std::fs::write(
            &path,
            canonical_manifest_yaml(&sample_manifest())
                .expect("yaml")
                .replace("Demo Project", "Changed Project"),
        )
        .expect("change manifest");
        let changed = load_manifest(&path).expect("changed manifest");
        let inspection = inspect_manifest(&changed, root.path(), Some(approved.hash));
        assert!(!inspection.trusted);
        assert!(inspection
            .warnings
            .iter()
            .any(|warning| warning.contains("changed after its last approval")));
    }

    #[test]
    fn expands_project_and_environment_references() {
        std::env::set_var("AGENT_HOTKEYS_TEST_VALUE", "value");
        let result = expand_template(
            "${project.root}/bin/${env.AGENT_HOTKEYS_TEST_VALUE}",
            Path::new("/tmp/project"),
            Path::new("/tmp/project"),
        )
        .expect("expand");
        assert!(result.ends_with("/bin/value"));
        std::env::remove_var("AGENT_HOTKEYS_TEST_VALUE");
    }
}
