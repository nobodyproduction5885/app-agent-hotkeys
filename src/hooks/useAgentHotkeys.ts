import { useCallback, useEffect, useMemo, useState } from "react";
import type {
  ActionSummary,
  AppSettings,
  AppSnapshot,
  ManifestInspection,
  ProjectSummary,
  RunRecord,
  RunRequest,
} from "../types";
import { getRuntimeApi } from "../lib/runtime";
import { assertRunContext, createReadEpoch } from "../lib/invocationContext";

const EMPTY_SNAPSHOT: AppSnapshot = {
  projects: [],
  selected_project_id: null,
  recent_runs: [],
  services: [],
  settings: {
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
  },
  runtime: "browser-demo",
  data_directory: "",
};

export interface AgentHotkeysController {
  snapshot: AppSnapshot;
  selectedProject: ProjectSummary | null;
  inspection: ManifestInspection | null;
  actions: ActionSummary[];
  selectedRun: RunRecord | null;
  loading: boolean;
  busy: boolean;
  error: string | null;
  refresh(): Promise<void>;
  selectProject(projectId: string): Promise<void>;
  pinProject(projectId: string, pinned: boolean): Promise<void>;
  addProject(path: string, generateIfMissing: boolean): Promise<ProjectSummary>;
  removeProject(projectId: string): Promise<void>;
  approveManifest(projectId: string, expectedHash: string): Promise<void>;
  generateManifest(projectRoot: string, overwrite: boolean): Promise<void>;
  runAction(request: RunRequest): Promise<RunRecord>;
  cancelRun(runId: string): Promise<void>;
  stopService(serviceKey: string): Promise<void>;
  setPaused(paused: boolean): Promise<void>;
  updateSettings(settings: AppSettings): Promise<void>;
  clearRunHistory(): Promise<void>;
  revealPath(path: string): Promise<void>;
  chooseProjectFolder(): Promise<string | null>;
  selectRun(runId: string | null): void;
  reportError(message: string): void;
  clearError(): void;
}

export function useAgentHotkeys(): AgentHotkeysController {
  const api = useMemo(() => getRuntimeApi(), []);
  const [readEpoch] = useState(createReadEpoch);
  const [snapshot, setSnapshot] = useState<AppSnapshot>(EMPTY_SNAPSHOT);
  const [inspection, setInspection] = useState<ManifestInspection | null>(null);
  const [selectedRunId, setSelectedRunId] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const selectedProject = useMemo(
    () =>
      snapshot.projects.find((project) => project.id === snapshot.selected_project_id) ?? null,
    [snapshot.projects, snapshot.selected_project_id],
  );

  const selectedRun = useMemo(
    () => snapshot.recent_runs.find((run) => run.id === selectedRunId) ?? null,
    [selectedRunId, snapshot.recent_runs],
  );

  const actions = inspection?.actions ?? [];

  const readCurrentState = useCallback(async () => {
    const isCurrent = readEpoch.begin();
    const nextSnapshot = await api.getSnapshot();
    if (!nextSnapshot.selected_project_id) {
      return { nextSnapshot, nextInspection: null, inspectionError: null, isCurrent };
    }
    try {
      const nextInspection = await api.inspectManifest(nextSnapshot.selected_project_id);
      return { nextSnapshot, nextInspection, inspectionError: null, isCurrent };
    } catch (cause) {
      return {
        nextSnapshot,
        nextInspection: null,
        inspectionError: toMessage(cause),
        isCurrent,
      };
    }
  }, [api, readEpoch]);

  const refresh = useCallback(async () => {
    const { nextSnapshot, nextInspection, inspectionError, isCurrent } = await readCurrentState();
    if (!isCurrent()) return;
    setSnapshot(nextSnapshot);
    setInspection(nextInspection);
    if (inspectionError) {
      setError(inspectionError);
    }
  }, [readCurrentState]);

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const { nextSnapshot, nextInspection, inspectionError, isCurrent } = await readCurrentState();
        if (!cancelled && isCurrent()) {
          setSnapshot(nextSnapshot);
          setInspection(nextInspection);
          if (inspectionError) {
            setError(inspectionError);
          }
        }
      } catch (cause) {
        if (!cancelled) {
          setError(toMessage(cause));
        }
      } finally {
        if (!cancelled) {
          setLoading(false);
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [readCurrentState]);

  useEffect(() => {
    const cleanup: Array<() => void> = [];
    let disposed = false;
    const retainListener = (unlisten: () => void) => {
      if (disposed) unlisten();
      else cleanup.push(unlisten);
    };
    const reportListenerError = (cause: unknown) => {
      if (!disposed) setError(toMessage(cause));
    };

    // Native run-changed includes authoritative, bounded output after each chunk.
    // Do not append run-output again or deduplicate real repeated lines by suffix.
    void api.listenRunChanged(({ run }) => {
      if (disposed) return;
      setSnapshot((current) => ({
        ...current,
        recent_runs: [
          run,
          ...current.recent_runs.filter((candidate) => candidate.id !== run.id),
        ].slice(0, current.settings.history_limit),
      }));
    }).then(retainListener).catch(reportListenerError);

    void api.listenServiceChanged(({ services }) => {
      if (disposed) return;
      setSnapshot((current) => {
        const counts = new Map<string, number>();
        for (const service of services) {
          counts.set(service.project_id, (counts.get(service.project_id) ?? 0) + 1);
        }
        return {
          ...current,
          services,
          projects: current.projects.map((project) => ({
            ...project,
            running_service_count: counts.get(project.id) ?? 0,
          })),
        };
      });
    }).then(retainListener).catch(reportListenerError);

    return () => {
      disposed = true;
      for (const unlisten of cleanup) {
        unlisten();
      }
    };
  }, [api]);

  const withBusy = useCallback(async <T,>(task: () => Promise<T>): Promise<T> => {
    readEpoch.invalidate();
    setBusy(true);
    setError(null);
    try {
      return await task();
    } catch (cause) {
      const message = toMessage(cause);
      setError(message);
      throw cause;
    } finally {
      setBusy(false);
    }
  }, [readEpoch]);

  const selectProject = useCallback(
    (projectId: string) =>
      withBusy(async () => {
        await api.selectProject(projectId);
        await refresh();
      }),
    [api, refresh, withBusy],
  );

  const pinProject = useCallback(
    (projectId: string, pinned: boolean) =>
      withBusy(async () => {
        await api.pinProject(projectId, pinned);
        await refresh();
      }),
    [api, refresh, withBusy],
  );

  const addProject = useCallback(
    (path: string, generateIfMissing: boolean) =>
      withBusy(async () => {
        const result = await api.addProject(path, generateIfMissing);
        await refresh();
        return result.project;
      }),
    [api, refresh, withBusy],
  );

  const removeProject = useCallback(
    (projectId: string) =>
      withBusy(async () => {
        await api.removeProject(projectId);
        await refresh();
      }),
    [api, refresh, withBusy],
  );

  const approveManifest = useCallback(
    (projectId: string, expectedHash: string) =>
      withBusy(async () => {
        await api.approveManifest(projectId, expectedHash);
        await refresh();
      }),
    [api, refresh, withBusy],
  );

  const generateManifest = useCallback(
    (projectRoot: string, overwrite: boolean) =>
      withBusy(async () => {
        await api.generateManifest(projectRoot, overwrite);
        await refresh();
      }),
    [api, refresh, withBusy],
  );

  const runAction = useCallback(
    (request: RunRequest) =>
      withBusy(async () => {
        // Never rebuild this request from whichever project happens to be selected now.
        const { nextSnapshot, nextInspection, isCurrent } = await readCurrentState();
        if (!isCurrent()) throw new Error("Action context changed during refresh. Request the action again.");
        setSnapshot(nextSnapshot);
        setInspection(nextInspection);
        assertRunContext(request, nextSnapshot, nextInspection);
        let run: RunRecord;
        try {
          run = await api.runAction(request);
        } catch (cause) {
          await refresh();
          throw cause;
        }
        setSelectedRunId(run.id);
        setSnapshot((current) => ({
          ...current,
          recent_runs: [
            run,
            ...current.recent_runs.filter((candidate) => candidate.id !== run.id),
          ],
        }));
        return run;
      }),
    [api, readCurrentState, refresh, withBusy],
  );

  const cancelRun = useCallback(
    (runId: string) =>
      withBusy(async () => {
        await api.cancelRun(runId);
        await refresh();
      }),
    [api, refresh, withBusy],
  );

  const stopService = useCallback(
    (serviceKey: string) =>
      withBusy(async () => {
        await api.stopService(serviceKey);
        await refresh();
      }),
    [api, refresh, withBusy],
  );

  const setPaused = useCallback(
    (paused: boolean) =>
      withBusy(async () => {
        await api.setPaused(paused);
        setSnapshot((current) => ({
          ...current,
          settings: { ...current.settings, paused },
        }));
      }),
    [api, withBusy],
  );

  const updateSettings = useCallback(
    (settings: AppSettings) =>
      withBusy(async () => {
        const saved = await api.updateSettings(settings);
        setSnapshot((current) => ({ ...current, settings: saved }));
      }),
    [api, withBusy],
  );

  const clearRunHistory = useCallback(
    () =>
      withBusy(async () => {
        await api.clearRunHistory();
        setSelectedRunId(null);
        await refresh();
      }),
    [api, refresh, withBusy],
  );

  return {
    snapshot,
    selectedProject,
    inspection,
    actions,
    selectedRun,
    loading,
    busy,
    error,
    refresh,
    selectProject,
    pinProject,
    addProject,
    removeProject,
    approveManifest,
    generateManifest,
    runAction,
    cancelRun,
    stopService,
    setPaused,
    updateSettings,
    clearRunHistory,
    revealPath: api.revealPath,
    chooseProjectFolder: api.chooseProjectFolder,
    selectRun: setSelectedRunId,
    reportError: setError,
    clearError: () => setError(null),
  };
}

function toMessage(cause: unknown): string {
  if (cause instanceof Error) {
    return cause.message;
  }
  if (typeof cause === "string") {
    return cause;
  }
  try {
    return JSON.stringify(cause);
  } catch {
    return "Unexpected Agent Hotkeys error.";
  }
}
