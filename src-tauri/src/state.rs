use std::{cmp::Reverse, collections::HashMap, path::PathBuf, sync::Arc};

use chrono::Utc;
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;

use crate::{
    error::{AppError, AppResult},
    models::{PersistedState, ProjectRecord, RunRecord, RunStatus, ServiceSummary},
    persistence::Storage,
};

#[derive(Debug, Clone)]
pub struct ServiceRuntime {
    pub summary: ServiceSummary,
    pub cancellation: CancellationToken,
}

#[derive(Debug, Default)]
pub struct RuntimeState {
    pub cancellations: RwLock<HashMap<String, CancellationToken>>,
    pub services: RwLock<HashMap<String, ServiceRuntime>>,
}

#[derive(Debug, Clone)]
pub struct AppState {
    pub storage: Storage,
    pub persisted: Arc<RwLock<PersistedState>>,
    pub runs: Arc<RwLock<Vec<RunRecord>>>,
    pub runtime: Arc<RuntimeState>,
}

impl AppState {
    pub fn load(data_dir: PathBuf) -> AppResult<Self> {
        let storage = Storage::new(data_dir)?;
        let mut persisted = storage.load_state()?;
        persisted
            .settings
            .validate()
            .map_err(AppError::Configuration)?;
        let mut runs = storage.load_runs()?;

        if persisted
            .selected_project_id
            .as_ref()
            .is_some_and(|selected| {
                !persisted
                    .projects
                    .iter()
                    .any(|project| &project.id == selected)
            })
        {
            persisted.selected_project_id =
                persisted.projects.first().map(|project| project.id.clone());
        }

        let mut recovered = false;
        for run in &mut runs {
            if run.status.is_active() {
                run.finish(
                    RunStatus::Interrupted,
                    run.exit_code,
                    Some("Native host restarted before this run completed.".to_owned()),
                );
                recovered = true;
            }
        }

        runs.truncate(persisted.settings.history_limit);
        storage.save_state(&persisted)?;
        if recovered {
            storage.rewrite_runs(&runs)?;
        }

        Ok(Self {
            storage,
            persisted: Arc::new(RwLock::new(persisted)),
            runs: Arc::new(RwLock::new(runs)),
            runtime: Arc::new(RuntimeState::default()),
        })
    }

    pub async fn save_persisted(&self) -> AppResult<()> {
        let snapshot = self.persisted.read().await.clone();
        self.storage.save_state(&snapshot)
    }

    pub async fn project(&self, project_id: &str) -> AppResult<ProjectRecord> {
        self.persisted
            .read()
            .await
            .projects
            .iter()
            .find(|project| project.id == project_id)
            .cloned()
            .ok_or_else(|| AppError::ProjectNotFound(project_id.to_owned()))
    }

    pub async fn upsert_run(&self, run: RunRecord) -> AppResult<RunRecord> {
        let history_limit = self.persisted.read().await.settings.history_limit;
        {
            let mut runs = self.runs.write().await;
            if let Some(existing) = runs.iter_mut().find(|candidate| candidate.id == run.id) {
                *existing = run.clone();
            } else {
                runs.push(run.clone());
            }
            runs.sort_by_key(|run| Reverse(run.started_at));
            runs.truncate(history_limit);
        }
        self.storage.append_run(&run)?;
        Ok(run)
    }

    pub async fn update_run<F>(&self, run_id: &str, update: F) -> AppResult<RunRecord>
    where
        F: FnOnce(&mut RunRecord),
    {
        let updated = {
            let mut runs = self.runs.write().await;
            let run = runs
                .iter_mut()
                .find(|candidate| candidate.id == run_id)
                .ok_or_else(|| AppError::RunNotActive(run_id.to_owned()))?;
            update(run);
            run.clone()
        };
        self.storage.append_run(&updated)?;
        Ok(updated)
    }

    pub async fn append_output(&self, run_id: &str, chunk: &str) -> AppResult<RunRecord> {
        let output_limit = self.persisted.read().await.settings.output_limit_bytes;
        self.update_run(run_id, |run| {
            run.output.push_str(chunk);
            if run.output.len() > output_limit {
                let start = run.output.len().saturating_sub(output_limit);
                let boundary = next_char_boundary(&run.output, start);
                run.output = run.output[boundary..].to_owned();
                run.output_truncated = true;
            }
        })
        .await
    }

    #[cfg(test)]
    pub async fn run(&self, run_id: &str) -> Option<RunRecord> {
        self.runs
            .read()
            .await
            .iter()
            .find(|candidate| candidate.id == run_id)
            .cloned()
    }

    pub async fn recent_runs(&self) -> Vec<RunRecord> {
        self.runs.read().await.clone()
    }

    pub async fn clear_completed_runs(&self) -> AppResult<()> {
        let retained = {
            let mut runs = self.runs.write().await;
            runs.retain(|run| run.status.is_active());
            runs.clone()
        };
        self.storage.rewrite_runs(&retained)
    }

    pub async fn register_cancellation(&self, run_id: String, token: CancellationToken) {
        self.runtime
            .cancellations
            .write()
            .await
            .insert(run_id, token);
    }

    pub async fn remove_cancellation(&self, run_id: &str) {
        self.runtime.cancellations.write().await.remove(run_id);
    }

    pub async fn cancel_run(&self, run_id: &str) -> AppResult<()> {
        let token = self
            .runtime
            .cancellations
            .read()
            .await
            .get(run_id)
            .cloned()
            .ok_or_else(|| AppError::RunNotActive(run_id.to_owned()))?;
        token.cancel();
        Ok(())
    }

    pub async fn register_service(&self, service: ServiceRuntime) -> AppResult<()> {
        let mut services = self.runtime.services.write().await;
        if services.contains_key(&service.summary.key) {
            return Err(AppError::DuplicateService(service.summary.key));
        }
        services.insert(service.summary.key.clone(), service);
        Ok(())
    }

    pub async fn set_service_pid(
        &self,
        key: &str,
        run_id: &str,
        pid: Option<u32>,
    ) -> AppResult<()> {
        let mut services = self.runtime.services.write().await;
        let service = services
            .get_mut(key)
            .filter(|s| s.summary.run_id == run_id)
            .ok_or_else(|| AppError::ServiceNotFound(key.to_owned()))?;
        service.summary.pid = pid;
        Ok(())
    }

    pub async fn remove_service(&self, service_key: &str, run_id: &str) {
        let mut services = self.runtime.services.write().await;
        if services
            .get(service_key)
            .is_some_and(|s| s.summary.run_id == run_id)
        {
            services.remove(service_key);
        }
    }

    pub async fn stop_service(&self, service_key: &str) -> AppResult<()> {
        let service = self
            .runtime
            .services
            .read()
            .await
            .get(service_key)
            .cloned()
            .ok_or_else(|| AppError::ServiceNotFound(service_key.to_owned()))?;
        service.cancellation.cancel();
        Ok(())
    }

    pub async fn services(&self) -> Vec<ServiceSummary> {
        let mut services: Vec<_> = self
            .runtime
            .services
            .read()
            .await
            .values()
            .map(|service| service.summary.clone())
            .collect();
        services.sort_by_key(|service| Reverse(service.started_at));
        services
    }

    pub async fn mark_run_canceling(&self, run_id: &str) -> AppResult<RunRecord> {
        self.update_run(run_id, |run| {
            if run.status.is_active() {
                run.status = RunStatus::Canceling;
                run.message = Some("Cancellation requested.".to_owned());
            }
        })
        .await
    }

    pub async fn touch_project(&self, project_id: &str) -> AppResult<()> {
        {
            let mut state = self.persisted.write().await;
            let project = state
                .projects
                .iter_mut()
                .find(|candidate| candidate.id == project_id)
                .ok_or_else(|| AppError::ProjectNotFound(project_id.to_owned()))?;
            project.last_opened_at = Some(Utc::now());
            state.selected_project_id = Some(project_id.to_owned());
        }
        self.save_persisted().await
    }
}

fn next_char_boundary(value: &str, mut index: usize) -> usize {
    while index < value.len() && !value.is_char_boundary(index) {
        index += 1;
    }
    index
}

#[cfg(test)]
mod tests {
    use crate::models::{ActionType, Caller};

    use super::*;

    fn sample_run(id: &str, status: RunStatus) -> RunRecord {
        RunRecord {
            id: id.to_owned(),
            parent_run_id: None,
            project_id: "project".to_owned(),
            project_title: "Project".to_owned(),
            action_id: "project.test".to_owned(),
            action_title: "Test".to_owned(),
            action_type: ActionType::Command,
            caller: Caller::Human,
            status,
            started_at: Utc::now(),
            ended_at: None,
            duration_ms: None,
            exit_code: None,
            pid: None,
            output: String::new(),
            output_truncated: false,
            message: None,
            manifest_hash: "hash".to_owned(),
            service_key: None,
        }
    }

    #[tokio::test]
    async fn output_truncation_preserves_utf8_boundaries() {
        let root = tempfile::tempdir().expect("root");
        let state = AppState::load(root.path().to_path_buf()).expect("state");
        state.persisted.write().await.settings.output_limit_bytes = 7;
        state
            .upsert_run(sample_run("run", RunStatus::Running))
            .await
            .expect("run");

        let updated = state
            .append_output("run", "start-αβγδ")
            .await
            .expect("output");
        assert!(updated.output.len() <= 7);
        assert!(updated.output_truncated);
        assert!(updated.output.is_char_boundary(0));
        assert!(updated.output.ends_with("γδ"));
    }

    #[tokio::test]
    async fn duplicate_service_registration_fails_closed() {
        let root = tempfile::tempdir().expect("root");
        let state = AppState::load(root.path().to_path_buf()).expect("state");
        let service = ServiceRuntime {
            summary: ServiceSummary {
                key: "project:service".to_owned(),
                run_id: "run".to_owned(),
                project_id: "project".to_owned(),
                project_title: "Project".to_owned(),
                action_id: "service".to_owned(),
                action_title: "Service".to_owned(),
                pid: Some(42),
                started_at: Utc::now(),
            },
            cancellation: CancellationToken::new(),
        };
        state
            .register_service(service.clone())
            .await
            .expect("first registration");
        let error = state
            .register_service(service)
            .await
            .expect_err("duplicate service");
        assert!(matches!(error, AppError::DuplicateService(_)));
    }

    #[tokio::test]
    async fn restart_interrupts_active_runs_and_drops_stale_services() {
        let root = tempfile::tempdir().expect("root");
        let storage = Storage::new(root.path().to_path_buf()).expect("storage");
        storage
            .save_state(&PersistedState::default())
            .expect("persisted state");
        let mut run = sample_run("service-run", RunStatus::ServiceRunning);
        run.service_key = Some("project:service".to_owned());
        storage.append_run(&run).expect("active service run");

        let state = AppState::load(root.path().to_path_buf()).expect("recovered state");
        let recovered = state.run("service-run").await.expect("recovered run");
        assert_eq!(recovered.status, RunStatus::Interrupted);
        assert!(recovered
            .message
            .as_deref()
            .is_some_and(|message| message.contains("restarted")));
        assert!(state.services().await.is_empty());
        assert_eq!(
            Storage::new(root.path().to_path_buf())
                .expect("storage")
                .load_runs()
                .expect("reloaded runs")[0]
                .status,
            RunStatus::Interrupted
        );
    }

    #[test]
    fn invalid_persisted_shortcuts_fail_closed_on_startup() {
        let root = tempfile::tempdir().expect("root");
        let storage = Storage::new(root.path().to_path_buf()).expect("storage");
        let persisted = PersistedState {
            settings: crate::models::AppSettings {
                cancel_shortcut: "Ctrl+Alt+Space".to_owned(),
                ..crate::models::AppSettings::default()
            },
            ..PersistedState::default()
        };
        storage.save_state(&persisted).expect("persisted state");

        let error = AppState::load(root.path().to_path_buf()).expect_err("invalid shortcuts");
        assert!(matches!(error, AppError::Configuration(_)));
        assert!(error
            .to_string()
            .contains("assigned to more than one action"));
    }
}
