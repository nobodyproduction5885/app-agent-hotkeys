import { Children, isValidElement, type ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { createShortcutCapture } from "../lib/shortcutRecording";

const hooks = vi.hoisted(() => ({
  useState: vi.fn(), useRef: vi.fn(), useEffect: vi.fn(),
}));
vi.mock("react", async (importOriginal) => ({
  ...await importOriginal<typeof import("react")>(),
  ...hooks,
  useId: () => "shortcut-test",
  useCallback: (callback: unknown) => callback,
}));
import { ShortcutField } from "./ShortcutField";

interface Props {
  id?: string;
  children?: ReactNode;
  onClick?: () => void;
  onBlur?: () => void;
  onKeyDown?: (event: Record<string, unknown>) => void;
  onChange?: (event: { currentTarget: { value: string } | null }) => void;
}
function elements(node: ReactNode): Props[] {
  return Children.toArray(node).flatMap((child) =>
    isValidElement<Props>(child) ? [child.props, ...elements(child.props.children)] : [],
  );
}

function harness() {
  const states: unknown[] = [];
  const pending: (() => void)[] = [];
  let index = 0;
  let value = "Ctrl+Alt+Space";
  const capture = createShortcutCapture();
  const release = { current: null };
  hooks.useRef.mockReturnValue(release);
  hooks.useState.mockImplementation((initial: unknown) => {
    const slot = index++;
    if (!(slot in states)) states[slot] = initial;
    return [states[slot], (update: unknown) => pending.push(() => {
      states[slot] = typeof update === "function" ? update(states[slot]) : update;
    })];
  });
  const onChange = vi.fn((next: string) => pending.push(() => { value = next; }));
  const render = () => {
    index = 0;
    return ShortcutField({ label: "Open palette", value, onChange, beginCapture: capture.begin });
  };
  const control = () => elements(render()).find((element) => element.id === "shortcut-test")!;
  const mode = () => elements(render()).find((element) =>
    element.children === "Custom text" || element.children === "Record keys",
  )!;
  render();
  const cleanup = hooks.useEffect.mock.calls[0][0]() as () => void;
  const view = {
    capture,
    onChange,
    control,
    cleanup,
    value: () => value,
    flush() {
      pending.splice(0).forEach((update) => update());
      render();
    },
    record() {
      control().onClick?.();
      view.flush();
    },
    toggleMode() {
      mode().onClick?.();
      view.flush();
    },
    key(key: string, code = key, modifiers = {}, repeat = false) {
      const event = {
        key, code, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false,
        repeat, nativeEvent: { isComposing: false },
        preventDefault: vi.fn(), stopPropagation: vi.fn(), ...modifiers,
      };
      control().onKeyDown?.(event);
      view.flush();
      return event;
    },
  };
  return view;
}

describe("ShortcutField events", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.stubGlobal("window", new EventTarget());
  });

  it("requires explicit recording and captures a key combination without spelling it", () => {
    const view = harness();
    view.key("h", "KeyH", { ctrlKey: true, altKey: true });
    expect(view.onChange).not.toHaveBeenCalled();
    view.record();
    view.key("Control", "ControlLeft", { ctrlKey: true });
    view.key("Alt", "AltLeft", { ctrlKey: true, altKey: true });
    view.key("h", "KeyH", { ctrlKey: true, altKey: true });
    expect(view.value()).toBe("Ctrl+Alt+H");
  });

  it("uses whole-token Backspace/Delete, ignoring held-key repeats", () => {
    const view = harness();
    view.record();
    view.key("Backspace");
    expect(view.value()).toBe("Ctrl+Alt");
    view.key("Backspace", "Backspace", {}, true);
    expect(view.value()).toBe("Ctrl+Alt");
    view.key("Delete");
    expect(view.value()).toBe("Ctrl");
    view.key("Delete");
    expect(view.value()).toBe("");
  });

  it("allows custom partial/invalid text after currentTarget is cleared", () => {
    const view = harness();
    view.toggleMode();
    for (const value of ["Ctrl+Alt+Spac", "trl+Alt+Spac", "", "Ctrl+Alt+", "invalid text"]) {
      const event = { currentTarget: { value } as { value: string } | null };
      view.control().onChange?.(event);
      event.currentTarget = null;
      expect(() => view.flush()).not.toThrow();
      expect(view.value()).toBe(value);
    }
    view.toggleMode();
    expect(view.value()).toBe("invalid text");
  });

  it("records a registered project shortcut without dispatching an action", () => {
    const view = harness();
    view.record();
    expect(view.capture.dispatch("Ctrl+Alt+9")).toBe(true);
    view.flush();
    expect(view.value()).toBe("Ctrl+Alt+9");
    view.control().onBlur?.();
    view.flush();
    expect(view.capture.dispatch("Ctrl+Alt+9")).toBe(false);
  });

  it.each(["Tab", "Escape"])("%s finishes recording without clearing the draft", (key) => {
    const view = harness();
    view.record();
    const event = view.key(key);
    expect(view.value()).toBe("Ctrl+Alt+Space");
    expect(view.capture.dispatch("Ctrl+Alt+9")).toBe(false);
    if (key === "Tab") expect(event.preventDefault).not.toHaveBeenCalled();
  });

  it("releases recording on window blur, mode switch, and unmount", () => {
    const view = harness();
    view.record();
    window.dispatchEvent(new Event("blur"));
    view.flush();
    expect(view.capture.dispatch("Ctrl+Alt+9")).toBe(false);
    view.record();
    view.toggleMode();
    expect(view.capture.dispatch("Ctrl+Alt+9")).toBe(false);
    view.toggleMode();
    view.record();
    view.cleanup();
    expect(view.capture.dispatch("Ctrl+Alt+9")).toBe(false);
  });
});
