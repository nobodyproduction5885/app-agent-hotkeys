import type {
  ActionSummary,
  AppSettings,
  AppSnapshot,
  ManifestInspection,
  ProjectSummary,
  RunRecord,
  ServiceSummary,
} from "../types";

const now = Date.now();
const iso = (offsetMs: number) => new Date(now + offsetMs).toISOString();
const demoServicePid = 4_242;
const demoCompletedPid = 4_343;

export const demoSettings: AppSettings = {
  summon_shortcut: "Ctrl+Alt+Space",
  cancel_shortcut: "Ctrl+Alt+Escape",
  pause_shortcut: "Ctrl+Alt+P",
  agent_mode: false,
  paused: false,
  start_at_login: false,
  minimize_to_tray: true,
  output_limit_bytes: 262_144,
  history_limit: 500,
  theme: "dark",
};

export const demoActions: ActionSummary[] = [
  {
    id: "project.open",
    title: "Open workspace",
    description: "Open the project workspace in its associated editor.",
    action_type: "open",
    aliases: ["open", "workspace"],
    tags: ["project"],
    shortcut: null,
    agent_safe: true,
    confirmation_required: false,
    mode: null,
    timeout_seconds: null,
    program: null,
    args: [],
    target: "demo-reader.code-workspace",
    steps: [],
    success: null,
  },
  {
    id: "project.start",
    title: "Start development server",
    description: "Run the Vite development service and keep it managed by Agent Hotkeys.",
    action_type: "command",
    aliases: ["dev", "start"],
    tags: ["service", "development"],
    shortcut: "Ctrl+Alt+1",
    agent_safe: true,
    confirmation_required: false,
    mode: "service",
    timeout_seconds: null,
    program: "pnpm",
    args: ["dev"],
    target: null,
    steps: [],
    success: null,
  },
  {
    id: "project.test.reader",
    title: "Run reader tests",
    description: "Execute the focused Bible reader test suite.",
    action_type: "command",
    aliases: ["reader-tests", "tr"],
    tags: ["test", "validation"],
    shortcut: "Ctrl+Alt+2",
    agent_safe: true,
    confirmation_required: false,
    mode: "once",
    timeout_seconds: 300,
    program: "pnpm",
    args: ["test", "--", "reader"],
    target: null,
    steps: [],
    success: {
      exit_codes: [0],
      files_exist: [],
      stdout_contains: [],
    },
  },
  {
    id: "project.validate",
    title: "Validate project",
    description: "Run type checking, tests, and a production build in order.",
    action_type: "sequence",
    aliases: ["validate", "check"],
    tags: ["validation", "sequence"],
    shortcut: "Ctrl+Alt+3",
    agent_safe: true,
    confirmation_required: false,
    mode: null,
    timeout_seconds: null,
    program: null,
    args: [],
    target: null,
    steps: ["project.typecheck", "project.test.reader", "project.build"],
    success: null,
  },
  {
    id: "project.reset-study-data",
    title: "Reset local study data",
    description: "Delete and rebuild the local study database.",
    action_type: "command",
    aliases: ["reset-data"],
    tags: ["local-data", "destructive"],
    shortcut: "Ctrl+Alt+4",
    agent_safe: false,
    confirmation_required: true,
    mode: "once",
    timeout_seconds: 120,
    program: "pwsh",
    args: ["-NoProfile", "-File", "scripts/reset-local-study-data.ps1"],
    target: null,
    steps: [],
    success: null,
  },
];

export const demoProjects: ProjectSummary[] = [
  {
    id: "demo-reader",
    title: "Demo Reader",
    root: "C:\\Samples\\Demo\\Projects\\demo-reader",
    manifest_path:
      "C:\\Samples\\Demo\\Projects\\demo-reader\\.agent-hotkeys.local.yaml",
    manifest_exists: true,
    manifest_hash: "9a8f2f9d8b17c97ff57b8330f20f2d4d953e1af7db9f0a4f9a6659b45b43de19",
    approved_hash: "9a8f2f9d8b17c97ff57b8330f20f2d4d953e1af7db9f0a4f9a6659b45b43de19",
    trusted: true,
    pinned: true,
    action_count: 9,
    agent_safe_action_count: 8,
    running_service_count: 1,
    last_opened_at: iso(-90_000),
  },
  {
    id: "demo-builder",
    title: "Demo Builder",
    root: "C:\\Samples\\Demo\\Projects\\demo-builder",
    manifest_path:
      "C:\\Samples\\Demo\\Projects\\demo-builder\\.agent-hotkeys.local.yaml",
    manifest_exists: true,
    manifest_hash: "4bccbcaf055f8ab081f943785afbf52e83e85509a08b86a31c1cf846ed2989aa",
    approved_hash: "4bccbcaf055f8ab081f943785afbf52e83e85509a08b86a31c1cf846ed2989aa",
    trusted: true,
    pinned: false,
    action_count: 7,
    agent_safe_action_count: 7,
    running_service_count: 0,
    last_opened_at: iso(-4_800_000),
  },
  {
    id: "game-sample-catalog",
    title: "Sample Workshop",
    root: "C:\\Samples\\Demo\\Projects\\game-sample-catalog",
    manifest_path:
      "C:\\Samples\\Demo\\Projects\\game-sample-catalog\\.agent-hotkeys.local.yaml",
    manifest_exists: true,
    manifest_hash: "bf1dc1e20fc31770fd574cde6f4b61822b683f6fd44139ef8438323d44f9bd69",
    approved_hash: null,
    trusted: false,
    pinned: false,
    action_count: 6,
    agent_safe_action_count: 5,
    running_service_count: 0,
    last_opened_at: iso(-86_400_000),
  },
];

export const demoRuns: RunRecord[] = [
  {
    id: "run_demo_running",
    parent_run_id: null,
    project_id: "demo-reader",
    project_title: "Demo Reader",
    action_id: "project.start",
    action_title: "Start development server",
    action_type: "command",
    caller: "human",
    status: "service_running",
    started_at: iso(-210_000),
    ended_at: null,
    duration_ms: null,
    exit_code: null,
    pid: demoServicePid,
    output:
      "> demo-reader@0.8.0 dev\n> vite\n\nVITE ready in 483 ms\nLocal: http://localhost:3100/\n",
    output_truncated: false,
    message: "Managed service is running",
    manifest_hash: demoProjects[0]?.manifest_hash ?? "",
    service_key: "demo-reader:project.start",
  },
  {
    id: "run_demo_passed",
    parent_run_id: null,
    project_id: "demo-reader",
    project_title: "Demo Reader",
    action_id: "project.test.reader",
    action_title: "Run reader tests",
    action_type: "command",
    caller: "agent",
    status: "passed",
    started_at: iso(-3_400_000),
    ended_at: iso(-3_368_640),
    duration_ms: 31_360,
    exit_code: 0,
    pid: demoCompletedPid,
    output:
      "✓ Reader navigation (42)\n✓ Reader selection (68)\n✓ Reader language study (74)\n\n184 passed\n0 failed\n",
    output_truncated: false,
    message: "All success checks passed",
    manifest_hash: demoProjects[0]?.manifest_hash ?? "",
    service_key: null,
  },
  {
    id: "run_demo_failed",
    parent_run_id: null,
    project_id: "demo-builder",
    project_title: "Demo Builder",
    action_id: "project.validate",
    action_title: "Validate project",
    action_type: "sequence",
    caller: "human",
    status: "failed",
    started_at: iso(-82_000_000),
    ended_at: iso(-81_960_000),
    duration_ms: 40_000,
    exit_code: 1,
    pid: null,
    output: "501 passed, 1 failed\nFAILED tests/test_registry.py::test_duplicate_provider\n",
    output_truncated: false,
    message: "Sequence stopped at project.test",
    manifest_hash: demoProjects[1]?.manifest_hash ?? "",
    service_key: null,
  },
];

export const demoServices: ServiceSummary[] = [
  {
    key: "demo-reader:project.start",
    run_id: "run_demo_running",
    project_id: "demo-reader",
    project_title: "Demo Reader",
    action_id: "project.start",
    action_title: "Start development server",
    pid: demoServicePid,
    started_at: iso(-210_000),
  },
];

const demoYaml = `version: 1

project:
  id: demo-reader
  title: Demo Reader

actions:
  project.open:
    title: Open workspace
    type: open
    target: demo-reader.code-workspace
    agent_safe: true

  project.start:
    title: Start development server
    type: command
    program: pnpm
    args: [dev]
    working_directory: .
    mode: service
    shortcut: Ctrl+Alt+1
    agent_safe: true

  project.test.reader:
    title: Run reader tests
    type: command
    program: pnpm
    args: [test, "--", reader]
    working_directory: .
    timeout_seconds: 300
    shortcut: Ctrl+Alt+2
    agent_safe: true
`;

export function createDemoInspection(projectId = "demo-reader"): ManifestInspection {
  const project = demoProjects.find((candidate) => candidate.id === projectId) ?? demoProjects[0];
  if (!project) {
    throw new Error("Demo project data is unavailable.");
  }
  return {
    project: { id: project.id, title: project.title },
    project_root: project.root,
    manifest_path: project.manifest_path,
    manifest_hash: project.manifest_hash ?? "missing",
    approved_hash: project.approved_hash,
    trusted: project.trusted,
    raw_yaml: demoYaml.replaceAll("demo-reader", project.id).replace(
      "Demo Reader",
      project.title,
    ),
    actions: demoActions,
    warnings: project.trusted ? [] : ["Manifest changed after its last approval."],
  };
}

export function createDemoSnapshot(): AppSnapshot {
  return {
    projects: structuredClone(demoProjects),
    selected_project_id: demoProjects[0]?.id ?? null,
    recent_runs: structuredClone(demoRuns),
    services: structuredClone(demoServices),
    settings: structuredClone(demoSettings),
    runtime: "browser-demo",
    data_directory: "%LOCALAPPDATA%\\AgentHotkeys",
  };
}
