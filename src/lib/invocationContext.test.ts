import { describe, expect, it } from "vitest";
import { createDemoInspection, createDemoSnapshot } from "../data/demo";
import { assertRunContext, captureRunRequest, createReadEpoch, createConfirmationConsumer, isRunContextCurrent } from "./invocationContext";

function fixture() {
  const snapshot = createDemoSnapshot();
  const inspection = createDemoInspection();
  const action = inspection.actions.find((candidate) => candidate.id === "project.test.reader");
  if (!action) throw new Error("Missing fixture action");
  const request = captureRunRequest(action, snapshot, inspection);
  return { snapshot, inspection, action, request };
}

describe("invocation context", () => {
  it("captures immutable project, action, caller, and manifest identity", () => {
    const { snapshot, inspection, request } = fixture();
    expect(Object.isFrozen(request)).toBe(true);
    expect(request.confirmed).toBe(false);
    expect(request.expected_manifest_hash).toBe(inspection.manifest_hash);
    expect(request.project_id).toBe(snapshot.selected_project_id);
    expect(isRunContextCurrent(request, snapshot, inspection)).toBe(true);
  });

  it("rejects a project switch without retargeting the original request", () => {
    const { snapshot, inspection, request } = fixture();
    snapshot.selected_project_id = "demo-builder";
    expect(() => assertRunContext(request, snapshot, inspection)).toThrow("context changed");
    expect(request.project_id).toBe("demo-reader");
  });

  it("rejects both stale and newly reapproved replacement manifests", () => {
    const { snapshot, inspection, request } = fixture();
    inspection.manifest_hash = "replacement-hash";
    expect(isRunContextCurrent(request, snapshot, inspection)).toBe(false);
    inspection.approved_hash = "replacement-hash";
    snapshot.projects[0]!.approved_hash = "replacement-hash";
    expect(isRunContextCurrent(request, snapshot, inspection)).toBe(false);
  });

  it("rejects caller-mode drift instead of relabeling a pending human request", () => {
    const { snapshot, inspection, request } = fixture();
    snapshot.settings.agent_mode = true;
    expect(isRunContextCurrent({ ...request, confirmed: true }, snapshot, inspection)).toBe(false);
    expect(request.caller).toBe("human");
  });

  it("rejects missing project, missing inspection, and revoked trust", () => {
    const { snapshot, inspection, request } = fixture();
    expect(isRunContextCurrent(request, snapshot, null)).toBe(false);
    inspection.trusted = false;
    expect(isRunContextCurrent(request, snapshot, inspection)).toBe(false);
    inspection.trusted = true;
    snapshot.selected_project_id = null;
    expect(isRunContextCurrent(request, snapshot, inspection)).toBe(false);
  });

  it("cannot revive a stale action object from a previous inspection", () => {
    const { snapshot, inspection, action } = fixture();
    expect(() => captureRunRequest({ ...action }, snapshot, inspection)).toThrow("context changed");
  });

  it("blocks agent-unsafe and paused requests before offering confirmation", () => {
    const { snapshot, inspection, action } = fixture();
    const unsafe = { ...action, agent_safe: false, confirmation_required: true };
    inspection.actions = [unsafe];
    snapshot.settings.agent_mode = true;
    expect(() => captureRunRequest(unsafe, snapshot, inspection)).toThrow("Agent mode");
    snapshot.settings.agent_mode = false;
    snapshot.settings.paused = true;
    expect(() => captureRunRequest(unsafe, snapshot, inspection)).toThrow("paused");
  });
});

describe("asynchronous invocation boundaries", () => {
  it("ignores a slow refresh after a newer project selection completes", async () => {
    const epoch = createReadEpoch();
    let release!: () => void;
    const oldResponse = new Promise<void>((resolve) => { release = resolve; });
    const oldIsCurrent = epoch.begin();
    const committed: string[] = [];
    const older = oldResponse.then(() => { if (oldIsCurrent()) committed.push("old project"); });
    epoch.invalidate();
    const newIsCurrent = epoch.begin();
    if (newIsCurrent()) committed.push("new project");
    release();
    await older;
    expect(committed).toEqual(["new project"]);
  });

  it("invalidates pending reads immediately, before the selection request settles", () => {
    const epoch = createReadEpoch();
    const pending = epoch.begin();
    epoch.invalidate();
    expect(pending()).toBe(false);
  });

  it("allows only one submission even after an asynchronous rejection", async () => {
    const { request } = fixture();
    const consume = createConfirmationConsumer();
    const first = consume(request);
    expect(first).toEqual({ ...request, confirmed: true });
    expect(consume(request)).toBeNull();
    await Promise.resolve();
    expect(consume(request)).toBeNull();
    expect(request.confirmed).toBe(false);
    expect(consume({ ...request })).not.toBeNull();
  });

  it("rejects an action removed while confirmation is pending", () => {
    const { snapshot, inspection, request } = fixture();
    inspection.actions = [];
    expect(isRunContextCurrent(request, snapshot, inspection)).toBe(false);
  });
});
