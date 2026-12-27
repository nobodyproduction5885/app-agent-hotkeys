import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  AddProjectResult,
  AppSettings,
  AppSnapshot,
  ManifestGenerationResult,
  ManifestInspection,
  ProjectSummary,
  RunChangedEvent,
  RunOutputEvent,
  RunRecord,
  RunRequest,
  RuntimeApi,
  ServiceChangedEvent,
} from "../types";

export function createTauriRuntimeApi(): RuntimeApi {
  return {
    getSnapshot: () => invoke<AppSnapshot>("get_snapshot"),

    addProject: (path, generateIfMissing) =>
      invoke<AddProjectResult>("add_project", {
        path,
        generateIfMissing,
      }),

    removeProject: (projectId) => invoke<void>("remove_project", { projectId }),

    selectProject: (projectId) => invoke<void>("select_project", { projectId }),

    pinProject: (projectId, pinned) =>
      invoke<void>("pin_project", { projectId, pinned }),

    inspectManifest: (projectId) =>
      invoke<ManifestInspection>("inspect_manifest", { projectId }),

    approveManifest: (projectId, expectedHash) =>
      invoke<ProjectSummary>("approve_manifest", {
        projectId,
        expectedHash,
      }),

    generateManifest: (projectRoot, overwrite) =>
      invoke<ManifestGenerationResult>("generate_manifest", {
        projectRoot,
        overwrite,
      }),

    runAction: (request: RunRequest) =>
      invoke<RunRecord>("run_action", {
        request,
      }),

    cancelRun: (runId) => invoke<void>("cancel_run", { runId }),

    stopService: (serviceKey) => invoke<void>("stop_service", { serviceKey }),

    setPaused: (paused) => invoke<void>("set_paused", { paused }),

    updateSettings: (settings) =>
      invoke<AppSettings>("update_settings", {
        settings,
      }),

    clearRunHistory: () => invoke<void>("clear_run_history"),

    revealPath: (path) => invoke<void>("reveal_path", { path }),

    chooseProjectFolder: async () => {
      const selected = await open({
        directory: true,
        multiple: false,
        title: "Add a project to Agent Hotkeys",
      });
      return typeof selected === "string" ? selected : null;
    },

    setStartAtLogin: (enabled) =>
      invoke<boolean>("set_start_at_login", { enabled }),

    listenRunOutput: async (handler) => {
      const unlisten = await listen<RunOutputEvent>("agent-hotkeys://run-output", (event) => {
        handler(event.payload);
      });
      return unlisten;
    },

    listenRunChanged: async (handler) => {
      const unlisten = await listen<RunChangedEvent>("agent-hotkeys://run-changed", (event) => {
        handler(event.payload);
      });
      return unlisten;
    },

    listenServiceChanged: async (handler) => {
      const unlisten = await listen<ServiceChangedEvent>(
        "agent-hotkeys://service-changed",
        (event) => {
          handler(event.payload);
        },
      );
      return unlisten;
    },
  };
}
