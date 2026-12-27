import { describe, expect, it, vi } from "vitest";
import { createShortcutCapture, removeShortcutToken, shortcutFromKey } from "./shortcutRecording";

const key = (key: string, code: string, modifiers = {}) => ({
  key, code, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...modifiers,
});

describe("shortcut recording", () => {
  it("records actual modifier and letter key presses", () => {
    expect(shortcutFromKey(key("Control", "ControlLeft", { ctrlKey: true }))).toBe("Ctrl");
    expect(shortcutFromKey(key("Alt", "AltLeft", { ctrlKey: true, altKey: true }))).toBe("Ctrl+Alt");
    expect(shortcutFromKey(key("h", "KeyH", { ctrlKey: true, altKey: true }))).toBe("Ctrl+Alt+H");
  });

  it.each([
    [key(" ", "Space", { ctrlKey: true }), "Ctrl+Space"],
    [key("F9", "F9", { altKey: true }), "Alt+F9"],
    [key("(", "Digit9", { ctrlKey: true, shiftKey: true }), "Ctrl+Shift+9"],
    [key("+", "Equal", { ctrlKey: true, shiftKey: true }), "Ctrl+Shift+Equal"],
    [key("Delete", "Delete", { ctrlKey: true }), "Ctrl+Delete"],
  ])("uses stable key names for native registration", (event, expected) => {
    expect(shortcutFromKey(event)).toBe(expected);
  });

  it.each(["Dead", "Process", "Unidentified", "AltGraph"])("does not record %s", (name) => {
    expect(shortcutFromKey(key(name, ""))).toBeNull();
  });

  it("removes one whole key and safely handles partial and empty drafts", () => {
    expect(removeShortcutToken("Ctrl+Alt+Space")).toBe("Ctrl+Alt");
    expect(removeShortcutToken("Ctrl+Alt")).toBe("Ctrl");
    expect(removeShortcutToken("Ctrl")).toBe("");
    expect(removeShortcutToken("Ctrl+Alt+")).toBe("Ctrl");
    expect(removeShortcutToken("")).toBe("");
  });

  it("consumes core and project shortcuts only during the owned recording session", () => {
    const capture = createShortcutCapture();
    const receive = vi.fn();
    expect(capture.dispatch("Ctrl+Alt+H")).toBe(false);
    const release = capture.begin(receive);
    expect(capture.dispatch("Ctrl+Alt+H")).toBe(true);
    expect(capture.dispatch("Ctrl+Alt+9")).toBe(true);
    expect(receive.mock.calls).toEqual([["Ctrl+Alt+H"], ["Ctrl+Alt+9"]]);
    release();
    expect(capture.dispatch("Ctrl+Alt+9")).toBe(false);
  });

  it("does not let cleanup from an old field release a new recording", () => {
    const capture = createShortcutCapture();
    const old = vi.fn();
    const current = vi.fn();
    const releaseOld = capture.begin(old);
    const releaseCurrent = capture.begin(current);
    releaseOld();
    expect(capture.dispatch("Ctrl+Alt+H")).toBe(true);
    expect(old).not.toHaveBeenCalled();
    expect(current).toHaveBeenCalledExactlyOnceWith("Ctrl+Alt+H");
    releaseCurrent();
    expect(capture.dispatch("Ctrl+Alt+H")).toBe(false);
  });
});
