import { basename } from "./format";
import { assertRunContext } from "./invocationContext";
import { createDemoInspection, createDemoSnapshot, demoActions } from "../data/demo";
import type {
  ActionSummary,
  AppSettings,
  ManifestInspection,
  ProjectSummary,
  RunChangedEvent,
  RunOutputEvent,
  RunRecord,
  RunRequest,
  RuntimeApi,
  ServiceChangedEvent,
  ServiceSummary,
} from "../types";

interface MockEvents {
  output: RunOutputEvent;
  run: RunChangedEvent;
  service: ServiceChangedEvent;
}

type EventName = keyof MockEvents;
type Handler<K extends EventName> = (event: MockEvents[K]) => void;

export function createMockRuntimeApi(): RuntimeApi {
  const snapshot = createDemoSnapshot();
  const inspections = new Map<string, ManifestInspection>();
  for (const project of snapshot.projects) {
    inspections.set(project.id, createDemoInspection(project.id));
  }
  const handlers: { [K in EventName]: Set<Handler<K>> } = {
    output: new Set(),
    run: new Set(),
    service: new Set(),
  };

  const emit = <K extends EventName>(name: K, payload: MockEvents[K]) => {
    for (const handler of handlers[name]) {
      handler(payload);
    }
  };

  const persistRun = (run: RunRecord) => {
    snapshot.recent_runs = [
      run,
      ...snapshot.recent_runs.filter((candidate) => candidate.id !== run.id),
    ].slice(0, snapshot.settings.history_limit);
    emit("run", { run: structuredClone(run) });
  };

  const publishServices = () => {
    emit("service", { services: structuredClone(snapshot.services) });
  };

  const findProject = (projectId: string): ProjectSummary => {
    const project = snapshot.projects.find((candidate) => candidate.id === projectId);
    if (!project) {
      throw new Error(`Project '${projectId}' is not registered.`);
    }
    return project;
  };

  const findAction = (projectId: string, actionId: string): ActionSummary => {
    const inspection = inspections.get(projectId);
    const action = inspection?.actions.find((candidate) => candidate.id === actionId);
    if (!action) {
      throw new Error(`Action '${actionId}' is not registered for '${projectId}'.`);
    }
    return action;
  };

  const api: RuntimeApi = {
    async getSnapshot() {
      return structuredClone(snapshot);
    },

    async addProject(path, generateIfMissing) {
      const folder = basename(path);
      const id = folder.toLocaleLowerCase().replace(/[^a-z0-9-]+/g, "-");
      const existing = snapshot.projects.find((project) => project.id === id);
      if (existing) {
        snapshot.selected_project_id = existing.id;
        return {
          project: structuredClone(existing),
          generated_manifest: false,
          git_exclude_updated: false,
        };
      }
      const generatedManifest = generateIfMissing;
      const hash = `demo-${crypto.randomUUID().replaceAll("-", "")}`;
      const project: ProjectSummary = {
        id,
        title: folder
          .split(/[-_]/)
          .filter(Boolean)
          .map((part) => part[0]?.toUpperCase() + part.slice(1))
          .join(" "),
        root: path,
        manifest_path: `${path.replace(/[\\/]$/, "")}\\.agent-hotkeys.local.yaml`,
        manifest_exists: generatedManifest,
        manifest_hash: generatedManifest ? hash : null,
        approved_hash: null,
        trusted: false,
        pinned: false,
        action_count: generatedManifest ? demoActions.length : 0,
        agent_safe_action_count: generatedManifest
          ? demoActions.filter((action) => action.agent_safe).length
          : 0,
        running_service_count: 0,
        last_opened_at: new Date().toISOString(),
      };
      snapshot.projects = [...snapshot.projects, project];
      snapshot.selected_project_id = project.id;
      inspections.set(project.id, {
        ...createDemoInspection(),
        project: { id: project.id, title: project.title },
        project_root: project.root,
        manifest_path: project.manifest_path,
        manifest_hash: hash,
        approved_hash: null,
        trusted: false,
        raw_yaml: createDemoInspection().raw_yaml.replaceAll(
          "demo-reader",
          project.id,
        ),
        warnings: ["New manifest requires approval before actions can run."],
      });
      return {
        project: structuredClone(project),
        generated_manifest: generatedManifest,
        git_exclude_updated: true,
      };
    },

    async removeProject(projectId) {
      for (const run of [...snapshot.recent_runs]) {
        if (run.project_id === projectId && ["running", "service_running"].includes(run.status)) {
          await api.cancelRun(run.id);
        }
      }
      snapshot.projects = snapshot.projects.filter((project) => project.id !== projectId);
      snapshot.services = snapshot.services.filter((service) => service.project_id !== projectId);
      inspections.delete(projectId);
      if (snapshot.selected_project_id === projectId) {
        snapshot.selected_project_id = snapshot.projects[0]?.id ?? null;
      }
      publishServices();
    },

    async selectProject(projectId) {
      const project = findProject(projectId);
      project.last_opened_at = new Date().toISOString();
      snapshot.selected_project_id = projectId;
    },

    async pinProject(projectId, pinned) {
      const project = findProject(projectId);
      if (pinned) {
        for (const candidate of snapshot.projects) {
          candidate.pinned = false;
        }
      }
      project.pinned = pinned;
    },

    async inspectManifest(projectId) {
      findProject(projectId);
      const inspection = inspections.get(projectId);
      if (!inspection) {
        throw new Error("The project does not have a readable manifest.");
      }
      return structuredClone(inspection);
    },

    async approveManifest(projectId, expectedHash) {
      const project = findProject(projectId);
      const inspection = inspections.get(projectId);
      if (!inspection || inspection.manifest_hash !== expectedHash) {
        throw new Error("Manifest changed during approval. Review it again.");
      }
      inspection.approved_hash = expectedHash;
      inspection.trusted = true;
      inspection.warnings = [];
      project.approved_hash = expectedHash;
      project.trusted = true;
      return structuredClone(project);
    },

    async generateManifest(projectRoot, overwrite) {
      const project = snapshot.projects.find((candidate) => candidate.root === projectRoot);
      if (project?.manifest_exists && !overwrite) {
        return {
          manifest_path: project.manifest_path,
          generated: false,
          detected_stacks: ["node"],
          action_ids: demoActions.map((action) => action.id),
        };
      }
      if (project) {
        project.manifest_exists = true;
        project.trusted = false;
        project.approved_hash = null;
        project.manifest_hash = `demo-${crypto.randomUUID().replaceAll("-", "")}`;
        project.action_count = demoActions.length;
        project.agent_safe_action_count = demoActions.filter((action) => action.agent_safe).length;
        inspections.set(project.id, {
          ...createDemoInspection(project.id),
          manifest_hash: project.manifest_hash,
          approved_hash: null,
          trusted: false,
          warnings: ["Generated manifest requires approval."],
        });
      }
      return {
        manifest_path: `${projectRoot.replace(/[\\/]$/, "")}\\.agent-hotkeys.local.yaml`,
        generated: true,
        detected_stacks: ["node"],
        action_ids: demoActions.map((action) => action.id),
      };
    },

    async runAction(request: RunRequest) {
      assertRunContext(request, snapshot, inspections.get(request.project_id) ?? null);
      if (snapshot.settings.paused) {
        throw new Error("Agent Hotkeys is paused.");
      }
      const project = findProject(request.project_id);
      if (!project.trusted) {
        throw new Error("Project manifest is not approved.");
      }
      const action = findAction(request.project_id, request.action_id);
      if (request.caller === "agent" && !action.agent_safe) {
        throw new Error("This action is not available to agent callers.");
      }
      if (action.confirmation_required && !request.confirmed) {
        throw new Error("Confirmation is required for this action.");
      }
      const serviceKey = action.mode === "service" ? `${project.id}:${action.id}` : null;
      if (serviceKey && (
        snapshot.services.some((service) => service.key === serviceKey) ||
        snapshot.recent_runs.some((run) => run.service_key === serviceKey &&
          ["running", "service_running", "queued", "canceling"].includes(run.status))
      )) {
        throw new Error("This managed service is already running or starting.");
      }

      const run: RunRecord = {
        id: `run_${crypto.randomUUID().replaceAll("-", "")}`,
        parent_run_id: null,
        project_id: project.id,
        project_title: project.title,
        action_id: action.id,
        action_title: action.title,
        action_type: action.action_type,
        caller: request.caller,
        status: "running",
        started_at: new Date().toISOString(),
        ended_at: null,
        duration_ms: null,
        exit_code: null,
        pid: action.action_type === "command" ? 12_000 + Math.floor(Math.random() * 20_000) : null,
        output: "",
        output_truncated: false,
        message: "Browser demo is simulating native execution.",
        manifest_hash: project.manifest_hash ?? "demo",
        service_key: serviceKey,
      };
      persistRun(run);

      const emitLine = (chunk: string, delay: number) => {
        window.setTimeout(() => {
          if (run.status !== "running") return;
          run.output += chunk;
          emit("output", {
            run_id: run.id,
            stream: "stdout",
            chunk,
            timestamp: new Date().toISOString(),
          });
          persistRun(run);
        }, delay);
      };

      emitLine(`SIMULATE ${action.id} (arguments omitted)\n`, 180);
      emitLine(`Agent Hotkeys resolved project ${project.id}.\n`, 520);

      window.setTimeout(() => {
        if (run.status !== "running") return;
        if (action.mode === "service") {
          run.status = "service_running";
          run.message = "Managed service is running.";
          const service: ServiceSummary = {
            key: run.service_key ?? `${project.id}:${action.id}`,
            run_id: run.id,
            project_id: project.id,
            project_title: project.title,
            action_id: action.id,
            action_title: action.title,
            pid: run.pid,
            started_at: run.started_at,
          };
          snapshot.services = [
            service,
            ...snapshot.services.filter((candidate) => candidate.key !== service.key),
          ];
          project.running_service_count = snapshot.services.filter(
            (candidate) => candidate.project_id === project.id,
          ).length;
          run.output += "Service startup check passed.\n";
          persistRun(run);
          publishServices();
          return;
        }

        run.status = "passed";
        run.exit_code = 0;
        run.ended_at = new Date().toISOString();
        run.duration_ms = new Date(run.ended_at).getTime() - new Date(run.started_at).getTime();
        run.message = "Demo completion simulated; native assertions were not executed.";
        run.output += "PASS (simulated)\n";
        persistRun(run);
      }, action.action_type === "sequence" ? 2_400 : 1_400);

      return structuredClone(run);
    },

    async cancelRun(runId) {
      const run = snapshot.recent_runs.find((candidate) => candidate.id === runId);
      if (!run) {
        throw new Error("Run not found.");
      }
      run.status = "canceled";
      run.ended_at = new Date().toISOString();
      run.duration_ms = new Date(run.ended_at).getTime() - new Date(run.started_at).getTime();
      run.message = "Canceled by user.";
      snapshot.services = snapshot.services.filter((service) => service.run_id !== run.id);
      for (const project of snapshot.projects) {
        project.running_service_count = snapshot.services.filter((service) => service.project_id === project.id).length;
      }
      persistRun(run);
      publishServices();
    },

    async stopService(serviceKey) {
      const service = snapshot.services.find((candidate) => candidate.key === serviceKey);
      if (!service) {
        throw new Error("Service is not running.");
      }
      await api.cancelRun(service.run_id);
    },

    async setPaused(paused) {
      snapshot.settings.paused = paused;
    },

    async updateSettings(settings: AppSettings) {
      snapshot.settings = structuredClone(settings);
      return structuredClone(snapshot.settings);
    },

    async clearRunHistory() {
      snapshot.recent_runs = snapshot.recent_runs.filter((run) =>
        ["running", "service_running", "canceling"].includes(run.status),
      );
    },

    async revealPath() {
      // Browser demo intentionally does not touch the host filesystem.
    },

    async chooseProjectFolder() {
      return "C:\\Samples\\Demo\\Projects\\new-agent-project";
    },

    async setStartAtLogin(enabled) {
      snapshot.settings.start_at_login = enabled;
      return enabled;
    },

    async listenRunOutput(handler) {
      const typed = handler as Handler<"output">;
      handlers.output.add(typed);
      return () => handlers.output.delete(typed);
    },

    async listenRunChanged(handler) {
      const typed = handler as Handler<"run">;
      handlers.run.add(typed);
      return () => handlers.run.delete(typed);
    },

    async listenServiceChanged(handler) {
      const typed = handler as Handler<"service">;
      handlers.service.add(typed);
      return () => handlers.service.delete(typed);
    },
  };

  return api;
}
