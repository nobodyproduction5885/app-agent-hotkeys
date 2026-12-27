use std::path::Path;

use chrono::Utc;
use tauri::{AppHandle, Emitter, State};

use crate::{
    discovery::{
        canonical_project_root, ensure_local_git_exclude, generate_manifest_file,
        infer_project_identity,
    },
    error::{AppError, AppResult},
    executor::{emit_services, launch_action},
    manifest::{
        inspect_manifest as build_inspection, load_manifest, manifest_path, ManifestInspection,
    },
    models::{
        AddProjectResult, AppSettings, AppSnapshot, Caller, ProjectRecord, ProjectSummary,
        RunChangedEvent, RunRecord, RunRequest,
    },
    state::AppState,
};

const RUN_CHANGED_EVENT: &str = "agent-hotkeys://run-changed";

#[tauri::command]
pub async fn get_snapshot(state: State<'_, AppState>) -> Result<AppSnapshot, String> {
    get_snapshot_inner(&state).await.map_err(error_string)
}

#[tauri::command]
pub async fn add_project(
    state: State<'_, AppState>,
    path: String,
    generate_if_missing: bool,
) -> Result<AddProjectResult, String> {
    add_project_inner(&state, &path, generate_if_missing)
        .await
        .map_err(error_string)
}

#[tauri::command]
pub async fn remove_project(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
) -> Result<(), String> {
    remove_project_inner(&app, &state, &project_id)
        .await
        .map_err(error_string)
}

#[tauri::command]
pub async fn select_project(state: State<'_, AppState>, project_id: String) -> Result<(), String> {
    state.touch_project(&project_id).await.map_err(error_string)
}

#[tauri::command]
pub async fn pin_project(
    state: State<'_, AppState>,
    project_id: String,
    pinned: bool,
) -> Result<(), String> {
    pin_project_inner(&state, &project_id, pinned)
        .await
        .map_err(error_string)
}

#[tauri::command]
pub async fn inspect_manifest(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<ManifestInspection, String> {
    inspect_manifest_inner(&state, &project_id)
        .await
        .map_err(error_string)
}

#[tauri::command]
pub async fn approve_manifest(
    state: State<'_, AppState>,
    project_id: String,
    expected_hash: String,
) -> Result<ProjectSummary, String> {
    approve_manifest_inner(&state, &project_id, &expected_hash)
        .await
        .map_err(error_string)
}

#[tauri::command]
pub async fn generate_manifest(
    state: State<'_, AppState>,
    project_root: String,
    overwrite: bool,
) -> Result<crate::models::ManifestGenerationResult, String> {
    generate_manifest_inner(&state, &project_root, overwrite)
        .await
        .map_err(error_string)
}

#[tauri::command]
pub async fn run_action(
    app: AppHandle,
    state: State<'_, AppState>,
    request: RunRequest,
) -> Result<RunRecord, String> {
    run_action_inner(&app, &state, request)
        .await
        .map_err(error_string)
}

#[tauri::command]
pub async fn cancel_run(
    app: AppHandle,
    state: State<'_, AppState>,
    run_id: String,
) -> Result<(), String> {
    let run = state
        .mark_run_canceling(&run_id)
        .await
        .map_err(error_string)?;
    let _ = app.emit(RUN_CHANGED_EVENT, RunChangedEvent { run });
    state.cancel_run(&run_id).await.map_err(error_string)
}

#[tauri::command]
pub async fn stop_service(state: State<'_, AppState>, service_key: String) -> Result<(), String> {
    state.stop_service(&service_key).await.map_err(error_string)
}

#[tauri::command]
pub async fn set_paused(state: State<'_, AppState>, paused: bool) -> Result<(), String> {
    {
        let mut persisted = state.persisted.write().await;
        persisted.settings.paused = paused;
    }
    state.save_persisted().await.map_err(error_string)
}

#[tauri::command]
pub async fn set_start_at_login(state: State<'_, AppState>, enabled: bool) -> Result<bool, String> {
    let mut settings = state.persisted.read().await.settings.clone();
    settings.start_at_login = enabled;
    update_settings_inner(&state, settings)
        .await
        .map(|saved| saved.start_at_login)
}

#[tauri::command]
pub async fn update_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    update_settings_inner(&state, settings).await
}

async fn update_settings_inner(
    state: &AppState,
    mut settings: AppSettings,
) -> Result<AppSettings, String> {
    settings
        .validate()
        .map_err(AppError::Configuration)
        .map_err(error_string)?;

    let mut persisted = state.persisted.write().await;
    let original = persisted.clone();
    let startup_change = if original.settings.start_at_login != settings.start_at_login {
        let (effective, change) =
            crate::autostart::set_start_at_login(settings.start_at_login).map_err(error_string)?;
        settings.start_at_login = effective;
        Some(change)
    } else {
        None
    };

    let mut updated = original.clone();
    updated.settings = settings.clone();
    if let Err(save_error) = state.storage.save_state(&updated) {
        if let Some(change) = startup_change {
            if let Err(rollback_error) = crate::autostart::rollback_startup_change(change) {
                return Err(format!(
                    "{save_error}; exact start-at-login registry rollback also failed: {rollback_error}"
                ));
            }
        }
        return Err(error_string(save_error));
    }
    *persisted = updated;
    Ok(settings)
}

#[tauri::command]
pub async fn clear_run_history(state: State<'_, AppState>) -> Result<(), String> {
    state.clear_completed_runs().await.map_err(error_string)
}

#[tauri::command]
pub async fn reveal_path(state: State<'_, AppState>, path: String) -> Result<(), String> {
    reveal_path_inner(&state, Path::new(&path))
        .await
        .map_err(error_string)
}

async fn get_snapshot_inner(state: &AppState) -> AppResult<AppSnapshot> {
    let persisted = state.persisted.read().await.clone();
    let services = state.services().await;
    let mut projects = Vec::with_capacity(persisted.projects.len());

    for project in &persisted.projects {
        projects.push(project_summary(project, &services).await);
    }
    projects.sort_by(|left, right| {
        right
            .pinned
            .cmp(&left.pinned)
            .then_with(|| right.last_opened_at.cmp(&left.last_opened_at))
            .then_with(|| left.title.cmp(&right.title))
    });

    Ok(AppSnapshot {
        projects,
        selected_project_id: persisted.selected_project_id,
        recent_runs: state.recent_runs().await,
        services,
        settings: persisted.settings,
        runtime: "tauri".to_owned(),
        data_directory: state.storage.data_dir().to_string_lossy().into_owned(),
    })
}

async fn add_project_inner(
    state: &AppState,
    path: &str,
    generate_if_missing: bool,
) -> AppResult<AddProjectResult> {
    let root = canonical_project_root(Path::new(path))?;
    let path = manifest_path(&root);
    let generated_manifest = if !path.is_file() && generate_if_missing {
        generate_manifest_file(&root, false)?.generated
    } else {
        false
    };
    let git_exclude_updated = ensure_local_git_exclude(&root)?;

    let (id, title) = if path.is_file() {
        let loaded = load_manifest(&path)?;
        (
            loaded.manifest.project.id.clone(),
            loaded.manifest.project.title.clone(),
        )
    } else {
        infer_project_identity(&root)
    };

    {
        let mut persisted = state.persisted.write().await;
        if let Some(existing_index) = persisted
            .projects
            .iter()
            .position(|project| project.root == root)
        {
            let existing_id = {
                let existing = &mut persisted.projects[existing_index];
                existing.title = title;
                existing.manifest_path = path.clone();
                existing.last_opened_at = Some(Utc::now());
                existing.id.clone()
            };
            persisted.selected_project_id = Some(existing_id);
        } else {
            if persisted
                .projects
                .iter()
                .any(|project| project.id == id && project.root != root)
            {
                return Err(AppError::Configuration(format!(
                    "project id '{id}' is already used by another registered folder"
                )));
            }
            let pin_new_project = persisted.projects.is_empty();
            persisted.projects.push(ProjectRecord {
                id: id.clone(),
                title,
                root: root.clone(),
                manifest_path: path.clone(),
                approved_hash: None,
                pinned: pin_new_project,
                created_at: Utc::now(),
                last_opened_at: Some(Utc::now()),
            });
            persisted.selected_project_id = Some(id.clone());
        }
    }
    state.save_persisted().await?;

    let project = state.project(&id).await?;
    let services = state.services().await;
    Ok(AddProjectResult {
        project: project_summary(&project, &services).await,
        generated_manifest,
        git_exclude_updated,
    })
}

async fn remove_project_inner(
    app: &AppHandle,
    state: &AppState,
    project_id: &str,
) -> AppResult<()> {
    let services = state.services().await;
    for service in services
        .iter()
        .filter(|service| service.project_id == project_id)
    {
        let _ = state.stop_service(&service.key).await;
    }

    {
        let mut persisted = state.persisted.write().await;
        let original_len = persisted.projects.len();
        persisted
            .projects
            .retain(|project| project.id != project_id);
        if persisted.projects.len() == original_len {
            return Err(AppError::ProjectNotFound(project_id.to_owned()));
        }
        if persisted.selected_project_id.as_deref() == Some(project_id) {
            persisted.selected_project_id =
                persisted.projects.first().map(|project| project.id.clone());
        }
    }

    state.save_persisted().await?;
    emit_services(app, state).await;
    Ok(())
}

async fn pin_project_inner(state: &AppState, project_id: &str, pinned: bool) -> AppResult<()> {
    {
        let mut persisted = state.persisted.write().await;
        if pinned {
            for project in &mut persisted.projects {
                project.pinned = false;
            }
        }
        let project = persisted
            .projects
            .iter_mut()
            .find(|project| project.id == project_id)
            .ok_or_else(|| AppError::ProjectNotFound(project_id.to_owned()))?;
        project.pinned = pinned;
    }
    state.save_persisted().await
}

async fn inspect_manifest_inner(
    state: &AppState,
    project_id: &str,
) -> AppResult<ManifestInspection> {
    let project = state.project(project_id).await?;
    let loaded = load_manifest(&project.manifest_path)?;
    Ok(build_inspection(
        &loaded,
        &project.root,
        project.approved_hash,
    ))
}

async fn approve_manifest_inner(
    state: &AppState,
    project_id: &str,
    expected_hash: &str,
) -> AppResult<ProjectSummary> {
    let project = state.project(project_id).await?;
    let loaded = load_manifest(&project.manifest_path)?;
    if loaded.hash != expected_hash {
        return Err(AppError::ManifestHashMismatch);
    }

    {
        let mut persisted = state.persisted.write().await;
        let project = persisted
            .projects
            .iter_mut()
            .find(|candidate| candidate.id == project_id)
            .ok_or_else(|| AppError::ProjectNotFound(project_id.to_owned()))?;
        project.approved_hash = Some(loaded.hash);
    }
    state.save_persisted().await?;
    let project = state.project(project_id).await?;
    Ok(project_summary(&project, &state.services().await).await)
}

async fn generate_manifest_inner(
    state: &AppState,
    project_root: &str,
    overwrite: bool,
) -> AppResult<crate::models::ManifestGenerationResult> {
    let root = canonical_project_root(Path::new(project_root))?;
    let result = generate_manifest_file(&root, overwrite)?;

    let loaded = load_manifest(&manifest_path(&root))?;
    {
        let mut persisted = state.persisted.write().await;
        if let Some(project) = persisted
            .projects
            .iter_mut()
            .find(|project| project.root == root)
        {
            project.title = loaded.manifest.project.title.clone();
            project.manifest_path = manifest_path(&root);
            project.approved_hash = None;
        }
    }
    state.save_persisted().await?;
    Ok(result)
}

pub(crate) async fn run_action_inner<R: tauri::Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    request: RunRequest,
) -> AppResult<RunRecord> {
    let project = state.project(&request.project_id).await?;
    let loaded = load_manifest(&project.manifest_path)?;
    if loaded.manifest.project.id != project.id {
        return Err(AppError::Configuration(
            "Manifest project identity changed; register and review the project again.".into(),
        ));
    }
    {
        let persisted = state.persisted.read().await;
        if persisted.settings.paused {
            return Err(AppError::Paused);
        }
        request
            .validate_context(
                persisted.selected_project_id.as_deref(),
                persisted.settings.agent_mode,
                &loaded.hash,
            )
            .map_err(AppError::Configuration)?;
        let current = persisted
            .projects
            .iter()
            .find(|p| p.id == project.id)
            .ok_or_else(|| AppError::ProjectNotFound(project.id.clone()))?;
        if current.root != project.root || current.manifest_path != project.manifest_path {
            return Err(AppError::Configuration(
                "Registered project changed; request the action again.".into(),
            ));
        }
        if current.approved_hash.as_deref() != Some(loaded.hash.as_str()) {
            return Err(AppError::ManifestUntrusted(project.id.clone()));
        }
    }

    let action = loaded
        .manifest
        .actions
        .get(&request.action_id)
        .ok_or_else(|| AppError::ActionNotFound {
            project_id: request.project_id.clone(),
            action_id: request.action_id.clone(),
        })?;
    if request.caller == Caller::Agent && !action.agent_safe {
        return Err(AppError::AgentActionDenied(request.action_id));
    }
    if action.confirmation_required && !request.confirmed {
        return Err(AppError::ConfirmationRequired(request.action_id));
    }

    launch_action(
        app.clone(),
        state.clone(),
        project,
        loaded,
        request.action_id,
        request.caller,
    )
    .await
}

async fn reveal_path_inner(state: &AppState, requested: &Path) -> AppResult<()> {
    let canonical = requested.canonicalize()?;
    let projects = state.persisted.read().await.projects.clone();
    let allowed = projects.iter().any(|project| {
        canonical.starts_with(&project.root)
            || canonical == project.manifest_path
            || canonical == project.root
    });
    if !allowed {
        return Err(AppError::PathOutsideProject(canonical));
    }

    reveal_native(&canonical)
}

fn reveal_native(path: &Path) -> AppResult<()> {
    #[cfg(windows)]
    {
        let status = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", path.to_string_lossy()))
            .status()?;
        if !status.success() {
            return Err(AppError::Execution(
                "Windows Explorer did not accept the reveal request".to_owned(),
            ));
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .status()?;
        if !status.success() {
            return Err(AppError::Execution(
                "Finder did not accept the reveal request".to_owned(),
            ));
        }
        Ok(())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        let status = std::process::Command::new("xdg-open")
            .arg(target)
            .status()?;
        if !status.success() {
            return Err(AppError::Execution(
                "File manager did not accept the reveal request".to_owned(),
            ));
        }
        Ok(())
    }
}

async fn project_summary(
    project: &ProjectRecord,
    services: &[crate::models::ServiceSummary],
) -> ProjectSummary {
    let manifest_exists = project.manifest_path.is_file();
    let loaded = manifest_exists
        .then(|| load_manifest(&project.manifest_path))
        .transpose()
        .ok()
        .flatten();
    let manifest_hash = loaded.as_ref().map(|manifest| manifest.hash.clone());
    let trusted = manifest_hash
        .as_deref()
        .zip(project.approved_hash.as_deref())
        .is_some_and(|(current, approved)| current == approved);
    let action_count = loaded
        .as_ref()
        .map(|manifest| manifest.manifest.actions.len())
        .unwrap_or_default();
    let agent_safe_action_count = loaded
        .as_ref()
        .map(|manifest| {
            manifest
                .manifest
                .actions
                .values()
                .filter(|action| action.agent_safe)
                .count()
        })
        .unwrap_or_default();

    ProjectSummary {
        id: project.id.clone(),
        title: project.title.clone(),
        root: project.root.to_string_lossy().into_owned(),
        manifest_path: project.manifest_path.to_string_lossy().into_owned(),
        manifest_exists,
        manifest_hash,
        approved_hash: project.approved_hash.clone(),
        trusted,
        pinned: project.pinned,
        action_count,
        agent_safe_action_count,
        running_service_count: services
            .iter()
            .filter(|service| service.project_id == project.id)
            .count(),
        last_opened_at: project.last_opened_at,
    }
}

#[cfg(feature = "native-acceptance")]
#[tauri::command]
pub fn acceptance_tray_action(app: AppHandle, action: String) -> Result<(), String> {
    crate::tray::acceptance_action(&app, &action)
}

fn error_string(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rejected_startup_change_never_persists_a_stale_enabled_setting() {
        let root = tempfile::tempdir().expect("root");
        let state = AppState::load(root.path().to_path_buf()).expect("state");
        let mut settings = state.persisted.read().await.settings.clone();
        settings.start_at_login = true;

        let error = update_settings_inner(&state, settings)
            .await
            .expect_err("debug executable must be ineligible");

        assert!(error.contains("unavailable from development"));
        assert!(!state.persisted.read().await.settings.start_at_login);
        assert!(
            !state
                .storage
                .load_state()
                .expect("persisted state")
                .settings
                .start_at_login
        );
    }
}
