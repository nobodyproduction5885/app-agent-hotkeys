export type RunStatus =
  | "queued"
  | "running"
  | "service_running"
  | "passed"
  | "failed"
  | "timed_out"
  | "canceling"
  | "canceled"
  | "blocked"
  | "interrupted";

export type ActionType = "command" | "open" | "sequence";

export type AppView = "overview" | "actions" | "runs" | "services" | "settings";

export interface ProjectSummary {
  id: string;
  title: string;
  root: string;
  manifest_path: string;
  manifest_exists: boolean;
  manifest_hash: string | null;
  approved_hash: string | null;
  trusted: boolean;
  pinned: boolean;
  action_count: number;
  agent_safe_action_count: number;
  running_service_count: number;
  last_opened_at: string | null;
}

export interface ProjectDefinition {
  id: string;
  title: string;
}

export interface SuccessRules {
  exit_codes: number[];
  files_exist: string[];
  stdout_contains: string[];
}

export interface ActionSummary {
  id: string;
  title: string;
  description: string | null;
  action_type: ActionType;
  aliases: string[];
  tags: string[];
  shortcut: string | null;
  agent_safe: boolean;
  confirmation_required: boolean;
  mode: "once" | "service" | null;
  timeout_seconds: number | null;
  program: string | null;
  args: string[];
  target: string | null;
  steps: string[];
  success: SuccessRules | null;
}

export interface ManifestInspection {
  project: ProjectDefinition;
  project_root: string;
  manifest_path: string;
  manifest_hash: string;
  approved_hash: string | null;
  trusted: boolean;
  raw_yaml: string;
  actions: ActionSummary[];
  warnings: string[];
}

export interface RunRecord {
  id: string;
  parent_run_id: string | null;
  project_id: string;
  project_title: string;
  action_id: string;
  action_title: string;
  action_type: ActionType;
  caller: "human" | "agent" | "sequence";
  status: RunStatus;
  started_at: string;
  ended_at: string | null;
  duration_ms: number | null;
  exit_code: number | null;
  pid: number | null;
  output: string;
  output_truncated: boolean;
  message: string | null;
  manifest_hash: string;
  service_key: string | null;
}

export interface ServiceSummary {
  key: string;
  run_id: string;
  project_id: string;
  project_title: string;
  action_id: string;
  action_title: string;
  pid: number | null;
  started_at: string;
}

export interface AppSettings {
  summon_shortcut: string;
  cancel_shortcut: string;
  pause_shortcut: string;
  agent_mode: boolean;
  paused: boolean;
  start_at_login: boolean;
  minimize_to_tray: boolean;
  output_limit_bytes: number;
  history_limit: number;
  theme: "dark" | "light" | "system";
}

export interface AppSnapshot {
  projects: ProjectSummary[];
  selected_project_id: string | null;
  recent_runs: RunRecord[];
  services: ServiceSummary[];
  settings: AppSettings;
  runtime: "tauri" | "browser-demo";
  data_directory: string;
}

export interface AddProjectResult {
  project: ProjectSummary;
  generated_manifest: boolean;
  git_exclude_updated: boolean;
}

export interface ManifestGenerationResult {
  manifest_path: string;
  generated: boolean;
  detected_stacks: string[];
  action_ids: string[];
}

export interface RunRequest {
  project_id: string;
  action_id: string;
  caller: "human" | "agent";
  confirmed: boolean;
  expected_manifest_hash: string;
}

export interface RunOutputEvent {
  run_id: string;
  stream: "stdout" | "stderr" | "system";
  chunk: string;
  timestamp: string;
}

export interface RunChangedEvent {
  run: RunRecord;
}

export interface ServiceChangedEvent {
  services: ServiceSummary[];
}

export interface RuntimeApi {
  getSnapshot(): Promise<AppSnapshot>;
  addProject(path: string, generateIfMissing: boolean): Promise<AddProjectResult>;
  removeProject(projectId: string): Promise<void>;
  selectProject(projectId: string): Promise<void>;
  pinProject(projectId: string, pinned: boolean): Promise<void>;
  inspectManifest(projectId: string): Promise<ManifestInspection>;
  approveManifest(projectId: string, expectedHash: string): Promise<ProjectSummary>;
  generateManifest(projectRoot: string, overwrite: boolean): Promise<ManifestGenerationResult>;
  runAction(request: RunRequest): Promise<RunRecord>;
  cancelRun(runId: string): Promise<void>;
  stopService(serviceKey: string): Promise<void>;
  setPaused(paused: boolean): Promise<void>;
  updateSettings(settings: AppSettings): Promise<AppSettings>;
  clearRunHistory(): Promise<void>;
  revealPath(path: string): Promise<void>;
  chooseProjectFolder(): Promise<string | null>;
  setStartAtLogin(enabled: boolean): Promise<boolean>;
  listenRunOutput(handler: (event: RunOutputEvent) => void): Promise<() => void>;
  listenRunChanged(handler: (event: RunChangedEvent) => void): Promise<() => void>;
  listenServiceChanged(handler: (event: ServiceChangedEvent) => void): Promise<() => void>;
}
