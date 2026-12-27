import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { captureRunRequest } from "./invocationContext";
import { createMockRuntimeApi } from "./runtimeMock";
import type { RuntimeApi } from "../types";

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal("window", { setTimeout: globalThis.setTimeout });
});

afterEach(() => {
  vi.clearAllTimers();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

async function request(api: RuntimeApi, id = "project.test.reader") {
  const snapshot = await api.getSnapshot();
  if (!snapshot.selected_project_id) throw new Error("Missing demo project");
  const inspection = await api.inspectManifest(snapshot.selected_project_id);
  const action = inspection.actions.find((candidate) => candidate.id === id);
  if (!action) throw new Error("Missing demo action");
  return captureRunRequest(action, snapshot, inspection);
}

describe("mock runtime integrity", () => {
  it("rejects old requests after switching projects", async () => {
    const api = createMockRuntimeApi();
    const pending = await request(api);
    await api.selectProject("demo-builder");
    await expect(api.runAction({ ...pending, confirmed: true })).rejects.toThrow("context changed");
  });

  it("rejects old requests after mode changes", async () => {
    const api = createMockRuntimeApi();
    const pending = await request(api);
    const snapshot = await api.getSnapshot();
    await api.updateSettings({ ...snapshot.settings, agent_mode: true });
    await expect(api.runAction({ ...pending, confirmed: true })).rejects.toThrow("context changed");
  });

  it("does not turn a canceled run into a pass when completion timers fire", async () => {
    const api = createMockRuntimeApi();
    const run = await api.runAction(await request(api));
    await api.cancelRun(run.id);
    await vi.runAllTimersAsync();
    const final = (await api.getSnapshot()).recent_runs.find((candidate) => candidate.id === run.id);
    expect(final?.status).toBe("canceled");
    expect(final?.output).not.toContain("PASS");
  });

  it("rejects duplicate service starts before delayed startup finishes", async () => {
    const api = createMockRuntimeApi();
    for (const service of (await api.getSnapshot()).services) await api.stopService(service.key);
    const pending = await request(api, "project.start");
    const run = await api.runAction(pending);
    await expect(api.runAction(pending)).rejects.toThrow("already running or starting");
    await api.cancelRun(run.id);
    await vi.runAllTimersAsync();
    expect((await api.getSnapshot()).services).toHaveLength(0);
  });

  it("publishes authoritative output snapshots and labels results simulated", async () => {
    const api = createMockRuntimeApi();
    const output: string[] = [];
    const unlisten = await api.listenRunChanged(({ run }) => output.push(run.output));
    const run = await api.runAction(await request(api));
    await vi.runAllTimersAsync();
    const final = (await api.getSnapshot()).recent_runs.find((candidate) => candidate.id === run.id);
    expect(final?.status).toBe("passed");
    expect(final?.message).toContain("simulated");
    expect(output.at(-1)).toBe(final?.output);
    unlisten();
  });
});
