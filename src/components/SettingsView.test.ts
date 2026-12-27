import { Children, isValidElement, type ChangeEvent, type ReactElement, type ReactNode, type SetStateAction } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AppSettings } from "../types";

const hooks = vi.hoisted(() => ({ useState: vi.fn() }));
vi.mock("react", async (importOriginal) => ({
  ...await importOriginal<typeof import("react")>(),
  useState: hooks.useState,
}));

import { SettingsView } from "./SettingsView";
import { ShortcutField } from "./ShortcutField";

const settings: AppSettings = {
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

interface ControlProps {
  children?: ReactNode;
  label?: string;
  value?: string | number;
  disabled?: boolean;
  onChange?: (event: ChangeEvent<HTMLInputElement> | string) => void;
  onClick?: () => void;
}

function elements(node: ReactNode): ReactElement<ControlProps>[] {
  return Children.toArray(node).flatMap((child) =>
    isValidElement<ControlProps>(child)
      ? [child, ...elements(child.props.children)]
      : [],
  );
}

function harness(busy = false) {
  let draft = { ...settings };
  const pending: SetStateAction<AppSettings>[] = [];
  hooks.useState.mockImplementation(() => [
    draft,
    (update: SetStateAction<AppSettings>) => pending.push(update),
  ]);
  const onSave = vi.fn();
  const render = () => SettingsView({
    settings,
    dataDirectory: "disposable-data",
    busy,
    onSave,
    onClearHistory: vi.fn(),
  });
  const field = (label: string) => {
    const shortcut = elements(render()).find((element) => element.type === ShortcutField && element.props.label === label);
    if (shortcut) return shortcut;
    const container = elements(render()).find((element) =>
      element.type === "label" && elements(element.props.children).some((child) =>
        child.type === "span" && child.props.children === label,
      ),
    );
    const input = elements(container?.props.children).find((child) => child.type === "input");
    if (!input?.props.onChange) throw new Error("Missing field: " + label);
    return input;
  };
  const button = (label: string) => {
    const result = elements(render()).find((element) =>
      element.type === "button" && Children.toArray(element.props.children).includes(label),
    );
    if (!result?.props.onClick) throw new Error("Missing button: " + label);
    return result;
  };
  return {
    field,
    button,
    onSave,
    change(label: string, value: string) {
      const control = field(label);
      if (control.type === ShortcutField) {
        control.props.onChange?.(value);
        return;
      }
      let currentTarget: { value: string } | null = { value };
      const event = { get currentTarget() { return currentTarget; } } as ChangeEvent<HTMLInputElement>;
      field(label).props.onChange?.(event);
      // React's currentTarget exists only during event dispatch. Apply queued
      // state updates afterwards, including a replay as in Strict Mode.
      currentTarget = null;
    },
    flush() {
      for (const update of pending.splice(0)) {
        if (typeof update === "function") {
          const next = update(draft);
          expect(update(draft)).toEqual(next);
          draft = next;
        } else {
          draft = update;
        }
      }
    },
  };
}

describe("SettingsView draft editing", () => {
  beforeEach(() => hooks.useState.mockReset());

  const shortcuts = [
    ["Open command palette", settings.summon_shortcut],
    ["Cancel latest active run", settings.cancel_shortcut],
    ["Pause or resume execution", settings.pause_shortcut],
  ] as const;

  for (const [label, original] of shortcuts) {
    it.each([
      ["Backspace", original.slice(0, -1)],
      ["Delete", original.slice(1)],
      ["clear the field", ""],
      ["leave a partial shortcut", "Ctrl+Alt+"],
      ["leave an invalid shortcut", "not a shortcut"],
    ])("allows %s in " + label + " without saving or retaining the event", (_operation, value) => {
      const view = harness();
      view.change(label, value);
      expect(view.onSave).not.toHaveBeenCalled();
      expect(() => view.flush()).not.toThrow();
      expect(view.field(label).props.value).toBe(value);
      expect(view.onSave).not.toHaveBeenCalled();
    });
  }

  it("preserves multiple queued edits and saves the replacement only on request", () => {
    const view = harness();
    view.change("Open command palette", "Ctrl+Alt+");
    view.change("Cancel latest active run", "Ctrl+Alt+X");
    view.change("Open command palette", "Ctrl+Alt+H");
    view.flush();

    expect(view.onSave).not.toHaveBeenCalled();
    view.button("Save settings").props.onClick?.();
    expect(view.onSave).toHaveBeenCalledExactlyOnceWith({
      ...settings,
      summon_shortcut: "Ctrl+Alt+H",
      cancel_shortcut: "Ctrl+Alt+X",
    });
  });

  it("resets an invalid draft without saving it", () => {
    const view = harness();
    view.change("Open command palette", "Ctrl+");
    view.flush();
    view.button("Reset").props.onClick?.();
    view.flush();
    expect(view.field("Open command palette").props.value).toBe(settings.summon_shortcut);
    expect(view.button("Save settings").props.disabled).toBe(true);
    expect(view.onSave).not.toHaveBeenCalled();
  });

  it.each([
    ["Output limit per run", "512", 512],
    ["Retained runs", "250", 250],
  ])("also captures %s before the event ends", (label, value, expected) => {
    const view = harness();
    view.change(label, value);
    expect(() => view.flush()).not.toThrow();
    expect(view.field(label).props.value).toBe(expected);
    expect(view.onSave).not.toHaveBeenCalled();
  });

  it("keeps Save disabled while busy even after editing", () => {
    const view = harness(true);
    view.change("Open command palette", "Ctrl+Alt+H");
    view.flush();
    expect(view.button("Save settings").props.disabled).toBe(true);
    expect(view.onSave).not.toHaveBeenCalled();
  });
});


describe("SettingsView shortcut save guard", () => {
  beforeEach(() => hooks.useState.mockReset());

  it.each(["", "Ctrl+Alt+", "not a shortcut", settings.cancel_shortcut])(
    "keeps the draft editable but prevents saving incomplete or conflicting value %j",
    (value) => {
      const view = harness();
      view.change("Open command palette", value);
      view.flush();
      expect(view.field("Open command palette").props.value).toBe(value);
      expect(view.button("Save settings").props.disabled).toBe(true);
      view.button("Save settings").props.onClick?.();
      expect(view.onSave).not.toHaveBeenCalled();
      view.change("Open command palette", "Ctrl+Alt+H");
      view.flush();
      expect(view.button("Save settings").props.disabled).toBe(false);
      view.button("Save settings").props.onClick?.();
      expect(view.onSave).toHaveBeenCalledExactlyOnceWith({ ...settings, summon_shortcut: "Ctrl+Alt+H" });
    },
  );
});
