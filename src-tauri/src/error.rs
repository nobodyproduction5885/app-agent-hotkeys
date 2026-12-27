use std::path::PathBuf;

use thiserror::Error;

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Invalid JSON: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Invalid YAML: {0}")]
    Yaml(#[from] serde_yaml::Error),

    #[error("Project '{0}' is not registered")]
    ProjectNotFound(String),

    #[error("Action '{action_id}' is not registered for project '{project_id}'")]
    ActionNotFound {
        project_id: String,
        action_id: String,
    },

    #[error("Manifest not found at {0}")]
    ManifestNotFound(PathBuf),

    #[error("Manifest validation failed: {0}")]
    ManifestValidation(String),

    #[error("Manifest approval is missing or stale for project '{0}'")]
    ManifestUntrusted(String),

    #[error("Manifest changed during approval; review the current file again")]
    ManifestHashMismatch,

    #[error("Action '{0}' requires explicit confirmation")]
    ConfirmationRequired(String),

    #[error("Action '{0}' is not available to agent callers")]
    AgentActionDenied(String),

    #[error("Agent Hotkeys is paused")]
    Paused,

    #[error("Path is outside the registered project root: {0}")]
    PathOutsideProject(PathBuf),

    #[error("Executable is unavailable: {0}")]
    ExecutableUnavailable(String),

    #[error("Run '{0}' is not active")]
    RunNotActive(String),

    #[error("Service '{0}' is not running")]
    ServiceNotFound(String),

    #[error("Duplicate managed service '{0}'")]
    DuplicateService(String),

    #[error("Action execution failed: {0}")]
    Execution(String),

    #[error("Configuration error: {0}")]
    Configuration(String),
}
