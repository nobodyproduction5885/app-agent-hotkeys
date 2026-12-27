export interface ShortcutEventLike {
  state: string;
}

export interface KeyboardShortcutEventLike {
  key: string;
  code?: string;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
}

export interface ShortcutPluginLike {
  isRegistered(shortcut: string): Promise<boolean>;
  register(
    shortcut: string,
    handler: (event: ShortcutEventLike) => void | Promise<void>,
  ): Promise<void>;
  unregister(shortcut: string): Promise<void>;
}

export interface ShortcutBinding {
  shortcut: string;
  id?: string;
  handler(event: ShortcutEventLike): void | Promise<void>;
}

export interface ShortcutGroupRegistration {
  projectError: unknown | null;
  cleanup(): Promise<void>;
}

const modifierAliases = new Map<string, string>([
  ["alt", "alt"],
  ["cmd", "meta"],
  ["command", "meta"],
  ["commandorcontrol", "ctrl"],
  ["cmdorcontrol", "ctrl"],
  ["cmdorctrl", "ctrl"],
  ["control", "ctrl"],
  ["ctrl", "ctrl"],
  ["meta", "meta"],
  ["shift", "shift"],
  ["super", "meta"],
]);
const modifierOrder = ["ctrl", "alt", "shift", "meta"];

export function shortcutFailureMessage(cause: unknown): string {
  const detail = cause instanceof Error ? cause.message : String(cause);
  return `Global shortcut failed. Check for a collision or denied permission. ${detail}`;
}

export function normalizeShortcutIdentity(shortcut: string): string {
  if (!shortcut || shortcut !== shortcut.trim()) {
    throw new Error("Shortcut cannot be empty or contain surrounding whitespace.");
  }
  if (/\p{Cc}/u.test(shortcut)) {
    throw new Error("Shortcut cannot contain control characters.");
  }

  const tokens = shortcut.split("+");
  if (tokens.length < 2 || tokens.some((token) => !token || token !== token.trim())) {
    throw new Error(
      `Shortcut '${shortcut}' must contain at least one modifier and one key separated by '+'.`,
    );
  }

  const modifiers = new Set<string>();
  let key: string | null = null;
  for (const token of tokens) {
    if (!/^[A-Za-z0-9]+$/.test(token)) {
      throw new Error(`Shortcut '${shortcut}' contains unsupported token '${token}'.`);
    }

    const normalizedToken = token.toLowerCase();
    const modifier = modifierAliases.get(normalizedToken);
    if (modifier) {
      if (modifiers.has(modifier)) {
        throw new Error(`Shortcut '${shortcut}' repeats modifier '${token}'.`);
      }
      modifiers.add(modifier);
      continue;
    }

    if (key) {
      throw new Error(`Shortcut '${shortcut}' must contain exactly one non-modifier key.`);
    }
    key = normalizedToken;
  }

  if (!modifiers.size || !key) {
    throw new Error(`Shortcut '${shortcut}' must contain at least one modifier and one key.`);
  }

  const orderedModifiers = modifierOrder.filter((modifier) => modifiers.has(modifier));
  return [...orderedModifiers, key].join("+");
}

export function matchesKeyboardShortcut(
  shortcut: string,
  event: KeyboardShortcutEventLike,
): boolean {
  const parts = normalizeShortcutIdentity(shortcut).split("+");
  const key = parts.at(-1);
  const modifiers = new Set(parts.slice(0, -1));
  const eventKey = keyboardEventKey(event);

  return (
    eventKey === key &&
    event.ctrlKey === modifiers.has("ctrl") &&
    event.altKey === modifiers.has("alt") &&
    event.shiftKey === modifiers.has("shift") &&
    event.metaKey === modifiers.has("meta")
  );
}

export function validateShortcutBindings(bindings: ShortcutBinding[]): void {
  const assigned = new Map<string, ShortcutBinding>();
  for (const binding of bindings) {
    const identity = normalizeShortcutIdentity(binding.shortcut);
    const existing = assigned.get(identity);
    if (existing) {
      const existingName = existing.id ?? existing.shortcut;
      const currentName = binding.id ?? binding.shortcut;
      throw new Error(
        `Shortcut '${binding.shortcut}' is assigned to both '${existingName}' and '${currentName}'.`,
      );
    }
    assigned.set(identity, binding);
  }
}

export async function registerShortcutBindings(
  plugin: ShortcutPluginLike,
  bindings: ShortcutBinding[],
): Promise<() => Promise<void>> {
  validateShortcutBindings(bindings);
  const registered: string[] = [];

  try {
    for (const binding of bindings) {
      if (await plugin.isRegistered(binding.shortcut)) {
        await plugin.unregister(binding.shortcut);
      }
      await plugin.register(binding.shortcut, binding.handler);
      registered.push(binding.shortcut);
    }
  } catch (cause) {
    for (const shortcut of registered.reverse()) {
      try {
        await plugin.unregister(shortcut);
      } catch {
        // Preserve the original registration failure.
      }
    }
    throw cause;
  }

  return async () => {
    for (const shortcut of registered.reverse()) {
      try {
        await plugin.unregister(shortcut);
      } catch {
        // Another application may have claimed it during shutdown.
      }
    }
  };
}

export async function registerShortcutGroups(
  plugin: ShortcutPluginLike,
  coreBindings: ShortcutBinding[],
  projectBindings: ShortcutBinding[],
): Promise<ShortcutGroupRegistration> {
  validateShortcutBindings(coreBindings);
  validateShortcutBindings([...coreBindings, ...projectBindings]);

  const unregisterCore = await registerShortcutBindings(plugin, coreBindings);
  let unregisterProject: (() => Promise<void>) | null = null;
  let projectError: unknown | null = null;

  if (projectBindings.length) {
    try {
      unregisterProject = await registerShortcutBindings(plugin, projectBindings);
    } catch (cause) {
      projectError = cause;
    }
  }

  return {
    projectError,
    cleanup: async () => {
      await unregisterProject?.();
      await unregisterCore();
    },
  };
}

function keyboardEventKey(event: KeyboardShortcutEventLike): string {
  if (event.code?.startsWith("Key") && event.code.length === 4) {
    return event.code.slice(3).toLowerCase();
  }
  if (event.code?.startsWith("Digit") && event.code.length === 6) {
    return event.code.slice(5);
  }

  if (event.code && /^[A-Za-z0-9]+$/.test(event.code) && event.code !== "Unidentified") {
    return event.code.toLowerCase();
  }

  const key = event.key.toLowerCase();
  if (key === " ") return "space";
  if (key === "esc") return "escape";
  return key;
}
