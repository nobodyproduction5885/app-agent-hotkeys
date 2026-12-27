import type { AppSettings } from "../types";
import { validateShortcutBindings, type KeyboardShortcutEventLike } from "./shortcutRegistration";

export function shortcutFromKey(event: KeyboardShortcutEventLike): string | null {
  if (["Dead", "Process", "Unidentified", "AltGraph"].includes(event.key)) return null;
  const modifiers = [
    event.ctrlKey && "Ctrl",
    event.altKey && "Alt",
    event.shiftKey && "Shift",
    event.metaKey && "Super",
  ].filter((value): value is string => Boolean(value));
  if (["Control", "Alt", "Shift", "Meta", "OS"].includes(event.key)) {
    return modifiers.join("+");
  }
  let key = event.code && event.code !== "Unidentified" ? event.code : event.key;
  if (/^Key[A-Z]$/.test(key)) key = key.slice(3);
  else if (/^Digit[0-9]$/.test(key)) key = key.slice(5);
  else if (key === " ") key = "Space";
  else if (key === "Esc") key = "Escape";
  else if (key.length === 1) key = key.toUpperCase();
  if (!/^[A-Za-z0-9]+$/.test(key)) return null;
  return [...modifiers, key].join("+");
}

export function removeShortcutToken(value: string): string {
  return value.split("+").filter(Boolean).slice(0, -1).join("+");
}

export function shortcutDraftError(settings: AppSettings): string | null {
  try {
    validateShortcutBindings([
      { id: "Open command palette", shortcut: settings.summon_shortcut, handler: () => undefined },
      { id: "Cancel latest active run", shortcut: settings.cancel_shortcut, handler: () => undefined },
      { id: "Pause or resume execution", shortcut: settings.pause_shortcut, handler: () => undefined },
    ]);
    return null;
  } catch (error) {
    return error instanceof Error ? error.message : String(error);
  }
}

// An owned recording session consumes registered hotkeys before they can invoke
// actions. Releasing an older field must not release a newer field's session.
export function createShortcutCapture() {
  let active: { receive(shortcut: string): void } | null = null;
  return {
    begin(receive: (shortcut: string) => void): () => void {
      const session = { receive };
      active = session;
      return () => {
        if (active === session) active = null;
      };
    },
    dispatch(shortcut: string): boolean {
      if (!active) return false;
      active.receive(shortcut);
      return true;
    },
  };
}

export type BeginShortcutCapture = ReturnType<typeof createShortcutCapture>["begin"];
