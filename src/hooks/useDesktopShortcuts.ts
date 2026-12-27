import { useEffect, useRef } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauriRuntime } from "../lib/runtime";
import type { ActionSummary, AppSettings, ProjectSummary, RunRecord } from "../types";
import { isActiveStatus } from "../lib/format";
import {
  matchesKeyboardShortcut,
  registerShortcutGroups,
  shortcutFailureMessage,
  validateShortcutBindings,
  type ShortcutBinding,
} from "../lib/shortcutRegistration";

interface ShortcutOptions {
  settings: AppSettings;
  recentRuns: RunRecord[];
  project: ProjectSummary | null;
  actions: ActionSummary[];
  onOpenPalette(): void;
  onCancelRun(runId: string): void;
  onTogglePause(paused: boolean): void;
  onRunAction(action: ActionSummary): void | Promise<void>;
  onShortcutError(message: string): void;
  captureShortcut(shortcut: string): boolean;
}

let shortcutRegistrationQueue: Promise<void> = Promise.resolve();

export function useDesktopShortcuts({
  settings,
  recentRuns,
  project,
  actions,
  onOpenPalette,
  onCancelRun,
  onTogglePause,
  onRunAction,
  onShortcutError,
  captureShortcut,
}: ShortcutOptions): void {
  const callbacks = useRef({
    recentRuns,
    paused: settings.paused,
    onOpenPalette,
    onCancelRun,
    onTogglePause,
    onRunAction,
    onShortcutError,
    captureShortcut,
  });

  useEffect(() => {
    callbacks.current = {
      recentRuns,
      paused: settings.paused,
      onOpenPalette,
      onCancelRun,
      onTogglePause,
      onRunAction,
      onShortcutError,
      captureShortcut,
    };
  }, [
    onCancelRun,
    onOpenPalette,
    onRunAction,
    onShortcutError,
    captureShortcut,
    onTogglePause,
    recentRuns,
    settings.paused,
  ]);

  useEffect(() => {
    let disposed = false;

    const reportShortcutError = (cause: unknown) => {
      if (disposed) return;
      console.error("Failed to handle an Agent Hotkeys shortcut", cause);
      callbacks.current.onShortcutError(shortcutFailureMessage(cause));
    };

    const cancelLatest = () => {
      const active = callbacks.current.recentRuns.find((run) => isActiveStatus(run.status));
      if (active) {
        callbacks.current.onCancelRun(active.id);
      }
    };

    const coreBindings: ShortcutBinding[] = [
      {
        id: "core.open-palette",
        shortcut: settings.summon_shortcut,
        handler: () => callbacks.current.onOpenPalette(),
      },
      {
        id: "core.cancel-run",
        shortcut: settings.cancel_shortcut,
        handler: cancelLatest,
      },
      {
        id: "core.toggle-pause",
        shortcut: settings.pause_shortcut,
        handler: () => callbacks.current.onTogglePause(!callbacks.current.paused),
      },
    ];

    let coreBindingsValid = true;
    try {
      validateShortcutBindings(coreBindings);
    } catch (cause) {
      coreBindingsValid = false;
      reportShortcutError(cause);
    }

    let projectBindings: ShortcutBinding[] = [];
    if (coreBindingsValid && project?.trusted) {
      const candidates: ShortcutBinding[] = actions.flatMap((action) =>
        action.shortcut
          ? [
              {
                id: action.id,
                shortcut: action.shortcut,
                handler: () => callbacks.current.onRunAction(action),
              },
            ]
          : [],
      );
      try {
        validateShortcutBindings([...coreBindings, ...candidates]);
        projectBindings = candidates;
      } catch (cause) {
        // A malformed, duplicate, or reserved project binding disables only project shortcuts.
        reportShortcutError(cause);
      }
    }

    if (!isTauriRuntime()) {
      const activeBindings = coreBindingsValid ? [...coreBindings, ...projectBindings] : [];
      const onKeyDown = (event: KeyboardEvent) => {
        if (event.defaultPrevented) return;
        const binding = activeBindings.find((candidate) =>
          matchesKeyboardShortcut(candidate.shortcut, event),
        );
        if (!binding) return;

        event.preventDefault();
        if (callbacks.current.captureShortcut(binding.shortcut)) return;
        void Promise.resolve(binding.handler({ state: "Pressed" })).catch(reportShortcutError);
      };
      window.addEventListener("keydown", onKeyDown);
      return () => {
        disposed = true;
        window.removeEventListener("keydown", onKeyDown);
      };
    }

    let unregisterShortcuts: (() => Promise<void>) | null = null;

    const registerShortcuts = async () => {
      if (!coreBindingsValid) return;

      const { isRegistered, register, unregister } = await import(
        "@tauri-apps/plugin-global-shortcut"
      );
      const wrapNative = (binding: ShortcutBinding): ShortcutBinding => ({
        ...binding,
        handler: async (event: { state: string }) => {
          if (disposed || event.state !== "Pressed") return;
          try {
            if (callbacks.current.captureShortcut(binding.shortcut)) return;
            const window = getCurrentWindow();
            await window.show();
            await window.setFocus();
            await binding.handler(event);
          } catch (cause) {
            reportShortcutError(cause);
          }
        },
      });

      const registration = await registerShortcutGroups(
        { isRegistered, register, unregister },
        coreBindings.map(wrapNative),
        projectBindings.map(wrapNative),
      );
      unregisterShortcuts = registration.cleanup;
      if (registration.projectError) {
        // The project group rolled itself back; summon, cancel, and pause remain registered.
        reportShortcutError(registration.projectError);
      }
    };

    shortcutRegistrationQueue = shortcutRegistrationQueue.then(
      registerShortcuts,
      registerShortcuts,
    );
    void shortcutRegistrationQueue.catch(reportShortcutError);

    return () => {
      disposed = true;
      const disposeShortcuts = async () => {
        await unregisterShortcuts?.();
      };
      shortcutRegistrationQueue = shortcutRegistrationQueue.then(
        disposeShortcuts,
        disposeShortcuts,
      );
    };
  }, [
    actions,
    project?.id,
    project?.trusted,
    settings.cancel_shortcut,
    settings.pause_shortcut,
    settings.summon_shortcut,
  ]);
}
