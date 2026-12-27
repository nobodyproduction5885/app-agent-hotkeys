import type { ActionSummary, AppSnapshot, ManifestInspection, RunRequest } from "../types";

const STALE_CONTEXT = "Action context changed or is missing. Refresh the project and request the action again.";

export function isRunContextCurrent(
  request: RunRequest,
  snapshot: AppSnapshot,
  inspection: ManifestInspection | null,
): boolean {
  const project = snapshot.projects.find((candidate) => candidate.id === request.project_id);
  return Boolean(
    inspection &&
      project?.trusted &&
      inspection.trusted &&
      snapshot.selected_project_id === request.project_id &&
      inspection.project.id === request.project_id &&
      request.expected_manifest_hash &&
      request.expected_manifest_hash === inspection.manifest_hash &&
      inspection.approved_hash === inspection.manifest_hash &&
      project.approved_hash === inspection.manifest_hash &&
      request.caller === (snapshot.settings.agent_mode ? "agent" : "human") &&
      inspection.actions.some((action) => action.id === request.action_id),
  );
}

export function assertRunContext(
  request: RunRequest,
  snapshot: AppSnapshot,
  inspection: ManifestInspection | null,
): void {
  if (!isRunContextCurrent(request, snapshot, inspection)) {
    throw new Error(STALE_CONTEXT);
  }
}

export function captureRunRequest(
  action: ActionSummary,
  snapshot: AppSnapshot,
  inspection: ManifestInspection | null,
): RunRequest {
  if (!inspection || !snapshot.selected_project_id || !inspection.actions.includes(action)) {
    throw new Error(STALE_CONTEXT);
  }
  const request: RunRequest = {
    project_id: snapshot.selected_project_id,
    action_id: action.id,
    expected_manifest_hash: inspection.manifest_hash,
    caller: snapshot.settings.agent_mode ? "agent" : "human",
    confirmed: false,
  };
  assertRunContext(request, snapshot, inspection);
  if (snapshot.settings.paused) throw new Error("Agent Hotkeys is paused.");
  if (request.caller === "agent" && !action.agent_safe) {
    throw new Error("This action is unavailable in Agent mode.");
  }
  return Object.freeze(request);
}


// A later selection, mutation, or refresh invalidates older asynchronous reads.
export function createReadEpoch() {
  let epoch = 0;
  return {
    invalidate() { epoch += 1; },
    begin() {
      const captured = ++epoch;
      return () => captured === epoch;
    },
  };
}

// Consume before awaiting native validation, including when that validation rejects.
export function createConfirmationConsumer() {
  const consumed = new WeakSet<RunRequest>();
  return (request: RunRequest): RunRequest | null => {
    if (consumed.has(request)) return null;
    consumed.add(request);
    return Object.freeze({ ...request, confirmed: true });
  };
}
