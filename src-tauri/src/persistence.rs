use std::{
    cmp::Reverse,
    collections::HashMap,
    fs::{self, OpenOptions},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::{
    error::AppResult,
    models::{PersistedState, RunRecord},
};

#[derive(Debug, Clone)]
pub struct Storage {
    data_dir: PathBuf,
    state_path: PathBuf,
    runs_path: PathBuf,
    io_lock: Arc<parking_lot::Mutex<()>>,
}

impl Storage {
    pub fn new(data_dir: PathBuf) -> AppResult<Self> {
        fs::create_dir_all(&data_dir)?;
        Ok(Self {
            state_path: data_dir.join("state.json"),
            runs_path: data_dir.join("runs.jsonl"),
            data_dir,
            io_lock: Arc::new(parking_lot::Mutex::new(())),
        })
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn load_state(&self) -> AppResult<PersistedState> {
        let _guard = self.io_lock.lock();
        if !self.state_path.is_file() {
            return Ok(PersistedState::default());
        }
        let bytes = fs::read(&self.state_path)?;
        if bytes.is_empty() {
            return Ok(PersistedState::default());
        }
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub fn save_state(&self, state: &PersistedState) -> AppResult<()> {
        let _guard = self.io_lock.lock();
        let temporary = self.state_path.with_extension("json.tmp");
        let payload = serde_json::to_vec_pretty(state)?;
        fs::write(&temporary, payload)?;
        replace_file(&temporary, &self.state_path)?;
        Ok(())
    }

    pub fn load_runs(&self) -> AppResult<Vec<RunRecord>> {
        let _guard = self.io_lock.lock();
        if !self.runs_path.is_file() {
            return Ok(Vec::new());
        }

        let file = fs::File::open(&self.runs_path)?;
        let reader = BufReader::new(file);
        let mut latest = HashMap::<String, RunRecord>::new();

        for line in reader.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<RunRecord>(&line) {
                Ok(run) => {
                    latest.insert(run.id.clone(), run);
                }
                Err(error) => {
                    eprintln!("Ignoring invalid Agent Hotkeys run record: {error}");
                }
            }
        }

        let mut runs: Vec<_> = latest.into_values().collect();
        runs.sort_by_key(|run| Reverse(run.started_at));
        Ok(runs)
    }

    pub fn append_run(&self, run: &RunRecord) -> AppResult<()> {
        let _guard = self.io_lock.lock();
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.runs_path)?;
        // One complete record per serialized append; concurrent stream pumps cannot interleave JSON.
        let mut record = serde_json::to_vec(run)?;
        record.push(b'\n');
        file.write_all(&record)?;
        file.flush()?;
        Ok(())
    }

    pub fn rewrite_runs(&self, runs: &[RunRecord]) -> AppResult<()> {
        let _guard = self.io_lock.lock();
        let temporary = self.runs_path.with_extension("jsonl.tmp");
        {
            let mut file = fs::File::create(&temporary)?;
            for run in runs.iter().rev() {
                serde_json::to_writer(&mut file, run)?;
                file.write_all(b"\n")?;
            }
            file.flush()?;
        }
        replace_file(&temporary, &self.runs_path)?;
        Ok(())
    }
}

fn replace_file(source: &Path, destination: &Path) -> AppResult<()> {
    if destination.exists() {
        #[cfg(windows)]
        {
            fs::remove_file(destination)?;
        }
    }
    fs::rename(source, destination)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;
    use crate::{
        error::AppError,
        models::{ActionType, Caller, RunStatus},
    };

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

    #[test]
    fn malformed_persisted_state_fails_closed() {
        let root = tempfile::tempdir().expect("root");
        let storage = Storage::new(root.path().to_path_buf()).expect("storage");
        fs::write(&storage.state_path, b"{not-json").expect("malformed state");

        let error = storage.load_state().expect_err("malformed state must fail");
        assert!(matches!(error, AppError::Json(_)));
        assert!(error.to_string().contains("Invalid JSON"));
    }

    #[test]
    fn partial_jsonl_tail_preserves_complete_records() {
        let root = tempfile::tempdir().expect("root");
        let storage = Storage::new(root.path().to_path_buf()).expect("storage");
        storage
            .append_run(&sample_run("complete", RunStatus::Passed))
            .expect("complete run");
        let mut file = OpenOptions::new()
            .append(true)
            .open(&storage.runs_path)
            .expect("runs log");
        file.write_all(b"{\"id\":\"partial\"")
            .expect("partial tail");
        file.flush().expect("flush tail");

        let runs = storage.load_runs().expect("load complete records");
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].id, "complete");
    }

    #[test]
    fn rewrite_runs_compacts_duplicate_log_entries() {
        let root = tempfile::tempdir().expect("root");
        let storage = Storage::new(root.path().to_path_buf()).expect("storage");
        let mut run = sample_run("same-run", RunStatus::Running);
        storage.append_run(&run).expect("running entry");
        run.finish(RunStatus::Passed, Some(0), Some("done".to_owned()));
        storage.append_run(&run).expect("completed entry");

        let latest = storage.load_runs().expect("latest runs");
        storage.rewrite_runs(&latest).expect("compact log");
        let lines = fs::read_to_string(&storage.runs_path).expect("read compact log");
        assert_eq!(lines.lines().count(), 1);
        assert_eq!(
            storage.load_runs().expect("reload")[0].status,
            RunStatus::Passed
        );
    }
}
