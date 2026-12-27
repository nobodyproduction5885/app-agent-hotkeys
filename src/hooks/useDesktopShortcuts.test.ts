import { describe, expect, it, vi } from "vitest";
import type { ActionSummary, AppSettings, ProjectSummary } from "../types";
import { createShortcutCapture } from "../lib/shortcutRecording";

const mocks = vi.hoisted(() => ({
  effects: [] as (() => void | (() => void))[],
  show: vi.fn(async () => undefined),
  focus: vi.fn(async () => undefined),
  register: vi.fn<(shortcut: string, handler: (event: { state: string }) => Promise<void>) => Promise<void>>(async () => undefined),
  unregister: vi.fn(async () => undefined),
}));
vi.mock("react", () => ({
  useRef: (value: unknown) => ({ current: value }),
  useEffect: (effect: () => void | (() => void)) => mocks.effects.push(effect),
}));
vi.mock("../lib/runtime", () => ({ isTauriRuntime: () => true }));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({ show: mocks.show, setFocus: mocks.focus }),
}));
vi.mock("@tauri-apps/plugin-global-shortcut", () => ({
  isRegistered: async () => false,
  register: mocks.register,
  unregister: mocks.unregister,
}));

import { useDesktopShortcuts } from "./useDesktopShortcuts";

describe("native shortcut recording dispatch", () => {
  it("consumes registered core/project shortcuts during recording and restores normal dispatch after release", async () => {
    const capture = createShortcutCapture();
    const receive = vi.fn();
    const open = vi.fn();
    const run = vi.fn();
    const error = vi.fn();
    const settings: AppSettings = {
      summon_shortcut: "Ctrl+Alt+H", cancel_shortcut: "Ctrl+Alt+Escape", pause_shortcut: "Ctrl+Alt+P",
      agent_mode: false, paused: false, start_at_login: false, minimize_to_tray: true,
      output_limit_bytes: 262_144, history_limit: 500, theme: "dark",
    };
    useDesktopShortcuts({
      settings, recentRuns: [],
      project: { id: "disposable", trusted: true } as ProjectSummary,
      actions: [{ id: "acceptance.direct", shortcut: "Ctrl+Alt+9" } as ActionSummary],
      onOpenPalette: open, onCancelRun: vi.fn(), onTogglePause: vi.fn(),
      onRunAction: run, onShortcutError: error, captureShortcut: capture.dispatch,
    });
    const cleanup = mocks.effects.map((effect) => effect());
    await vi.waitFor(() => expect(mocks.register).toHaveBeenCalledTimes(4));
    const handler = (shortcut: string) => mocks.register.mock.calls.find(([key]) => key === shortcut)![1];
    const release = capture.begin(receive);
    await handler("Ctrl+Alt+H")({ state: "Pressed" });
    await handler("Ctrl+Alt+9")({ state: "Pressed" });
    expect(receive.mock.calls).toEqual([["Ctrl+Alt+H"], ["Ctrl+Alt+9"]]);
    expect(open).not.toHaveBeenCalled();
    expect(run).not.toHaveBeenCalled();
    expect(mocks.show).not.toHaveBeenCalled();
    expect(mocks.focus).not.toHaveBeenCalled();

    release();
    await handler("Ctrl+Alt+H")({ state: "Pressed" });
    await handler("Ctrl+Alt+9")({ state: "Pressed" });
    expect(open).toHaveBeenCalledTimes(1);
    expect(run).toHaveBeenCalledTimes(1);
    expect(mocks.show).toHaveBeenCalledTimes(2);
    expect(error).not.toHaveBeenCalled();
    cleanup.forEach((dispose) => dispose?.());
    await vi.waitFor(() => expect(mocks.unregister).toHaveBeenCalledTimes(4));
    await handler("Ctrl+Alt+9")({ state: "Pressed" });
    expect(run).toHaveBeenCalledTimes(1);
  });
});
