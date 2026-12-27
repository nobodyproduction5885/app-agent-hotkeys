import { describe, expect, it, vi } from "vitest";
import {
  matchesKeyboardShortcut,
  normalizeShortcutIdentity,
  registerShortcutBindings,
  registerShortcutGroups,
  shortcutFailureMessage,
  validateShortcutBindings,
  type ShortcutPluginLike,
} from "./shortcutRegistration";

function plugin(overrides: Partial<ShortcutPluginLike> = {}): ShortcutPluginLike {
  return {
    isRegistered: vi.fn(async () => false),
    register: vi.fn(async () => undefined),
    unregister: vi.fn(async () => undefined),
    ...overrides,
  };
}

describe("shortcut identities", () => {
  it("normalizes modifier order, aliases, and case", () => {
    expect(normalizeShortcutIdentity("Alt+Control+K")).toBe("ctrl+alt+k");
    expect(normalizeShortcutIdentity("CmdOrCtrl+Shift+F6")).toBe("ctrl+shift+f6");
  });

  it("rejects malformed shortcuts", () => {
    expect(() => normalizeShortcutIdentity("F6")).toThrow("at least one modifier");
    expect(() => normalizeShortcutIdentity("Ctrl+K+L")).toThrow("exactly one non-modifier");
    expect(() => normalizeShortcutIdentity("Ctrl+Alt+K ")).toThrow("surrounding whitespace");
  });

  it("matches browser keyboard events using the normalized identity", () => {
    expect(
      matchesKeyboardShortcut("Alt+Ctrl+K", {
        key: "k",
        code: "KeyK",
        ctrlKey: true,
        altKey: true,
        shiftKey: false,
        metaKey: false,
      }),
    ).toBe(true);
    expect(
      matchesKeyboardShortcut("Ctrl+Alt+1", {
        key: "1",
        code: "Digit1",
        ctrlKey: true,
        altKey: true,
        shiftKey: true,
        metaKey: false,
      }),
    ).toBe(false);
  });

  it("matches recorded punctuation by its physical key code", () => {
    expect(matchesKeyboardShortcut("Ctrl+Shift+Equal", {
      key: "+", code: "Equal", ctrlKey: true, altKey: false, shiftKey: true, metaKey: false,
    })).toBe(true);
  });

  it("detects project collisions with reserved core controls before registration", async () => {
    const adapter = plugin();
    const bindings = [
      { shortcut: "Ctrl+Alt+K", id: "core.open-palette", handler: vi.fn() },
      { shortcut: "Alt+Control+k", id: "project.test", handler: vi.fn() },
    ];

    expect(() => validateShortcutBindings(bindings)).toThrow(
      "assigned to both 'core.open-palette' and 'project.test'",
    );
    await expect(registerShortcutBindings(adapter, bindings)).rejects.toThrow(
      "assigned to both 'core.open-palette' and 'project.test'",
    );
    expect(adapter.register).not.toHaveBeenCalled();
  });
});

describe("registerShortcutBindings", () => {
  it("unregisters a stale binding before re-registering and cleans up", async () => {
    const operations: string[] = [];
    const adapter = plugin({
      isRegistered: vi.fn(async (shortcut) => shortcut === "Ctrl+Alt+Space"),
      register: vi.fn(async (shortcut) => {
        operations.push(`register:${shortcut}`);
      }),
      unregister: vi.fn(async (shortcut) => {
        operations.push(`unregister:${shortcut}`);
      }),
    });

    const cleanup = await registerShortcutBindings(adapter, [
      { shortcut: "Ctrl+Alt+Space", handler: vi.fn() },
      { shortcut: "Ctrl+Alt+P", handler: vi.fn() },
    ]);
    await cleanup();

    expect(operations).toEqual([
      "unregister:Ctrl+Alt+Space",
      "register:Ctrl+Alt+Space",
      "register:Ctrl+Alt+P",
      "unregister:Ctrl+Alt+P",
      "unregister:Ctrl+Alt+Space",
    ]);
  });

  it("rolls back partial registration after permission denial", async () => {
    const unregister = vi.fn(async () => undefined);
    const adapter = plugin({
      register: vi.fn(async (shortcut) => {
        if (shortcut === "Ctrl+Alt+Escape") {
          throw new Error("global-shortcut permission denied");
        }
      }),
      unregister,
    });

    await expect(
      registerShortcutBindings(adapter, [
        { shortcut: "Ctrl+Alt+Space", handler: vi.fn() },
        { shortcut: "Ctrl+Alt+Escape", handler: vi.fn() },
      ]),
    ).rejects.toThrow("permission denied");
    expect(unregister).toHaveBeenCalledExactlyOnceWith("Ctrl+Alt+Space");
  });

  it("turns plugin failures into an actionable collision or permission message", () => {
    expect(shortcutFailureMessage(new Error("hotkey already registered"))).toContain(
      "Check for a collision or denied permission. hotkey already registered",
    );
  });
});

describe("registerShortcutGroups", () => {
  it("keeps core controls active when a project group partially collides", async () => {
    const operations: string[] = [];
    const adapter = plugin({
      register: vi.fn(async (shortcut) => {
        operations.push(`register:${shortcut}`);
        if (shortcut === "Ctrl+Alt+2") {
          throw new Error("project shortcut already owned by another application");
        }
      }),
      unregister: vi.fn(async (shortcut) => {
        operations.push(`unregister:${shortcut}`);
      }),
    });

    const registration = await registerShortcutGroups(
      adapter,
      [{ shortcut: "Ctrl+Alt+Space", id: "core.open-palette", handler: vi.fn() }],
      [
        { shortcut: "Ctrl+Alt+1", id: "project.start", handler: vi.fn() },
        { shortcut: "Ctrl+Alt+2", id: "project.test", handler: vi.fn() },
      ],
    );

    expect(registration.projectError).toBeInstanceOf(Error);
    expect(operations).toEqual([
      "register:Ctrl+Alt+Space",
      "register:Ctrl+Alt+1",
      "register:Ctrl+Alt+2",
      "unregister:Ctrl+Alt+1",
    ]);

    await registration.cleanup();
    expect(operations.at(-1)).toBe("unregister:Ctrl+Alt+Space");
  });
});
