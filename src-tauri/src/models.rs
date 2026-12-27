use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Queued,
    Running,
    ServiceRunning,
    Passed,
    Failed,
    TimedOut,
    Canceling,
    Canceled,
    Blocked,
    Interrupted,
}

impl RunStatus {
    pub fn is_active(&self) -> bool {
        matches!(
            self,
            Self::Queued | Self::Running | Self::ServiceRunning | Self::Canceling
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Caller {
    Human,
    Agent,
    Sequence,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ActionType {
    Command,
    Open,
    Sequence,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectRecord {
    pub id: String,
    pub title: String,
    pub root: PathBuf,
    pub manifest_path: PathBuf,
    pub approved_hash: Option<String>,
    #[serde(default)]
    pub pinned: bool,
    pub created_at: DateTime<Utc>,
    pub last_opened_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectSummary {
    pub id: String,
    pub title: String,
    pub root: String,
    pub manifest_path: String,
    pub manifest_exists: bool,
    pub manifest_hash: Option<String>,
    pub approved_hash: Option<String>,
    pub trusted: bool,
    pub pinned: bool,
    pub action_count: usize,
    pub agent_safe_action_count: usize,
    pub running_service_count: usize,
    pub last_opened_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub summon_shortcut: String,
    pub cancel_shortcut: String,
    pub pause_shortcut: String,
    pub agent_mode: bool,
    pub paused: bool,
    pub start_at_login: bool,
    pub minimize_to_tray: bool,
    pub output_limit_bytes: usize,
    pub history_limit: usize,
    pub theme: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            summon_shortcut: "Ctrl+Alt+Space".to_owned(),
            cancel_shortcut: "Ctrl+Alt+Escape".to_owned(),
            pause_shortcut: "Ctrl+Alt+P".to_owned(),
            agent_mode: false,
            paused: false,
            start_at_login: false,
            minimize_to_tray: true,
            output_limit_bytes: 256 * 1024,
            history_limit: 500,
            theme: "dark".to_owned(),
        }
    }
}

impl AppSettings {
    pub fn validate(&self) -> Result<(), String> {
        if self.summon_shortcut.trim().is_empty()
            || self.cancel_shortcut.trim().is_empty()
            || self.pause_shortcut.trim().is_empty()
        {
            return Err("Global shortcuts cannot be empty".to_owned());
        }
        let shortcuts = [
            self.summon_shortcut.trim(),
            self.cancel_shortcut.trim(),
            self.pause_shortcut.trim(),
        ];
        for (index, shortcut) in shortcuts.iter().enumerate() {
            if shortcuts[index + 1..]
                .iter()
                .any(|other| shortcut.eq_ignore_ascii_case(other))
            {
                return Err(format!(
                    "Global shortcut '{shortcut}' is assigned to more than one action"
                ));
            }
        }
        if self.output_limit_bytes < 32 * 1024 || self.output_limit_bytes > 4 * 1024 * 1024 {
            return Err("Output limit must be between 32 KiB and 4 MiB".to_owned());
        }
        if self.history_limit < 25 || self.history_limit > 10_000 {
            return Err("History limit must be between 25 and 10,000 runs".to_owned());
        }
        if !matches!(self.theme.as_str(), "dark" | "light" | "system") {
            return Err("Theme must be dark, light, or system".to_owned());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PersistedState {
    #[serde(default)]
    pub projects: Vec<ProjectRecord>,
    pub selected_project_id: Option<String>,
    #[serde(default)]
    pub settings: AppSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunRecord {
    pub id: String,
    pub parent_run_id: Option<String>,
    pub project_id: String,
    pub project_title: String,
    pub action_id: String,
    pub action_title: String,
    pub action_type: ActionType,
    pub caller: Caller,
    pub status: RunStatus,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub duration_ms: Option<i64>,
    pub exit_code: Option<i32>,
    pub pid: Option<u32>,
    #[serde(default)]
    pub output: String,
    #[serde(default)]
    pub output_truncated: bool,
    pub message: Option<String>,
    pub manifest_hash: String,
    pub service_key: Option<String>,
}

impl RunRecord {
    pub fn finish(
        &mut self,
        status: RunStatus,
        exit_code: Option<i32>,
        message: impl Into<Option<String>>,
    ) {
        let ended = Utc::now();
        self.status = status;
        self.exit_code = exit_code;
        self.ended_at = Some(ended);
        self.duration_ms = Some((ended - self.started_at).num_milliseconds());
        self.message = message.into();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceSummary {
    pub key: String,
    pub run_id: String,
    pub project_id: String,
    pub project_title: String,
    pub action_id: String,
    pub action_title: String,
    pub pid: Option<u32>,
    pub started_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSnapshot {
    pub projects: Vec<ProjectSummary>,
    pub selected_project_id: Option<String>,
    pub recent_runs: Vec<RunRecord>,
    pub services: Vec<ServiceSummary>,
    pub settings: AppSettings,
    pub runtime: String,
    pub data_directory: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddProjectResult {
    pub project: ProjectSummary,
    pub generated_manifest: bool,
    pub git_exclude_updated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestGenerationResult {
    pub manifest_path: String,
    pub generated: bool,
    pub detected_stacks: Vec<String>,
    pub action_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunRequest {
    pub project_id: String,
    pub action_id: String,
    pub caller: Caller,
    #[serde(default)]
    pub confirmed: bool,
    // Optional on the wire only to give old callers an actionable rejection, not a bypass.
    #[serde(default)]
    pub expected_manifest_hash: Option<String>,
}

impl RunRequest {
    pub fn validate_context(
        &self,
        selected_project_id: Option<&str>,
        agent_mode: bool,
        current_hash: &str,
    ) -> Result<(), String> {
        let expected_caller = if agent_mode {
            Caller::Agent
        } else {
            Caller::Human
        };
        if selected_project_id != Some(self.project_id.as_str())
            || self.caller != expected_caller
            || current_hash.is_empty()
            || self.expected_manifest_hash.as_deref() != Some(current_hash)
        {
            return Err("Action context changed or is missing; refresh the project and request the action again.".to_owned());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RunOutputEvent {
    pub run_id: String,
    pub stream: String,
    pub chunk: String,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunChangedEvent {
    pub run: RunRecord,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServiceChangedEvent {
    pub services: Vec<ServiceSummary>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_shortcuts_are_rejected_case_insensitively() {
        let settings = AppSettings {
            cancel_shortcut: "ctrl+alt+space".to_owned(),
            ..AppSettings::default()
        };
        let error = settings.validate().expect_err("duplicate shortcut");
        assert!(error.contains("assigned to more than one action"));
    }

    fn request() -> RunRequest {
        RunRequest {
            project_id: "a".into(),
            action_id: "test".into(),
            caller: Caller::Human,
            confirmed: true,
            expected_manifest_hash: Some("reviewed-hash".into()),
        }
    }

    #[test]
    fn reviewed_context_is_accepted() {
        request()
            .validate_context(Some("a"), false, "reviewed-hash")
            .expect("same context");
    }

    #[test]
    fn confirmation_cannot_change_project_manifest_or_caller() {
        let request = request();
        assert!(request
            .validate_context(Some("b"), false, "reviewed-hash")
            .is_err());
        assert!(request
            .validate_context(None, false, "reviewed-hash")
            .is_err());
        assert!(request
            .validate_context(Some("a"), true, "reviewed-hash")
            .is_err());
        assert!(request
            .validate_context(Some("a"), false, "new-hash")
            .is_err());
    }

    #[test]
    fn absent_hash_and_sequence_caller_do_not_bypass_context_validation() {
        let mut request = request();
        request.expected_manifest_hash = None;
        assert!(request
            .validate_context(Some("a"), false, "reviewed-hash")
            .is_err());
        request.expected_manifest_hash = Some("reviewed-hash".into());
        request.caller = Caller::Sequence;
        assert!(request
            .validate_context(Some("a"), false, "reviewed-hash")
            .is_err());
    }
}
