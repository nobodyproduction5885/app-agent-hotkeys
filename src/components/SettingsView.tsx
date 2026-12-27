import { useState } from "react";
import { Database, Keyboard, RotateCcw, Save, Shield, Trash2 } from "lucide-react";
import type { AppSettings } from "../types";
import { Toggle } from "./Toggle";
import { ShortcutField } from "./ShortcutField";
import { shortcutDraftError, type BeginShortcutCapture } from "../lib/shortcutRecording";

interface SettingsViewProps {
  settings: AppSettings;
  dataDirectory: string;
  busy: boolean;
  onSave(settings: AppSettings): void;
  onClearHistory(): void;
  beginShortcutCapture?: BeginShortcutCapture;
}

export function SettingsView({
  settings,
  dataDirectory,
  busy,
  onSave,
  onClearHistory,
  beginShortcutCapture,
}: SettingsViewProps) {
  const [draft, setDraft] = useState(settings);

  const changed = JSON.stringify(draft) !== JSON.stringify(settings);
  const shortcutError = shortcutDraftError(draft);

  return (
    <main className="view settings-view">
      <section className="view-heading view-heading--compact">
        <div>
          <h1>Settings</h1>
          <p>Configure local invocation behavior, safety mode, history, and Windows startup.</p>
        </div>
        <div className="settings-actions">
          <button
            className="button button--quiet"
            type="button"
            disabled={!changed || busy}
            onClick={() => setDraft(settings)}
          >
            <RotateCcw size={15} />
            Reset
          </button>
          <button
            className="button button--primary"
            type="button"
            disabled={!changed || busy || shortcutError !== null}
            onClick={() => { if (!shortcutError) onSave(draft); }}
          >
            <Save size={15} />
            Save settings
          </button>
        </div>
      </section>

      <div className="settings-grid">
        <section className="surface settings-section">
          <header>
            <span className="settings-section__icon">
              <Keyboard size={18} />
            </span>
            <div>
              <h2>Global shortcuts</h2>
              <p>Shortcuts are registered only while Agent Hotkeys is running.</p>
            </div>
          </header>
          <div className="field-grid">
            <ShortcutField
              label="Open command palette"
              value={draft.summon_shortcut}
              disabled={busy}
              beginCapture={beginShortcutCapture}
              onChange={(summon_shortcut) => setDraft((current) => ({ ...current, summon_shortcut }))}
            />
            <ShortcutField
              label="Cancel latest active run"
              value={draft.cancel_shortcut}
              disabled={busy}
              beginCapture={beginShortcutCapture}
              onChange={(cancel_shortcut) => setDraft((current) => ({ ...current, cancel_shortcut }))}
            />
            <ShortcutField
              label="Pause or resume execution"
              value={draft.pause_shortcut}
              disabled={busy}
              beginCapture={beginShortcutCapture}
              onChange={(pause_shortcut) => setDraft((current) => ({ ...current, pause_shortcut }))}
            />
          </div>
          {shortcutError && <p className="shortcut-draft-error" role="status">{shortcutError}</p>}
        </section>

        <section className="surface settings-section">
          <header>
            <span className="settings-section__icon">
              <Shield size={18} />
            </span>
            <div>
              <h2>Invocation policy</h2>
              <p>Control which local actions appear and how the app behaves in the background.</p>
            </div>
          </header>
          <div className="toggle-stack">
            <Toggle
              checked={draft.agent_mode}
              onChange={(agent_mode) => setDraft((current) => ({ ...current, agent_mode }))}
              label="Agent mode"
              description="Hide actions that are not explicitly marked agent_safe."
            />
            <Toggle
              checked={draft.start_at_login}
              onChange={(start_at_login) =>
                setDraft((current) => ({ ...current, start_at_login }))
              }
              label="Start at Windows login"
              description="Launch Agent Hotkeys for the signed-in user."
            />
            <Toggle
              checked={draft.minimize_to_tray}
              onChange={(minimize_to_tray) =>
                setDraft((current) => ({ ...current, minimize_to_tray }))
              }
              label="Close window to tray"
              description="Keep registered shortcuts and services active when the window closes."
            />
          </div>
        </section>

        <section className="surface settings-section">
          <header>
            <span className="settings-section__icon">
              <Database size={18} />
            </span>
            <div>
              <h2>Local records</h2>
              <p>History and output remain on this machine.</p>
            </div>
          </header>
          <div className="field-grid field-grid--two">
            <label className="field">
              <span>Output limit per run</span>
              <div className="input-with-unit">
                <input
                  type="number"
                  min={32}
                  max={4096}
                  value={Math.round(draft.output_limit_bytes / 1024)}
                  onChange={(event) => {
                    const output_limit_bytes = Number(event.currentTarget.value) * 1024;
                    setDraft((current) => ({ ...current, output_limit_bytes }));
                  }}
                />
                <span>KiB</span>
              </div>
            </label>
            <label className="field">
              <span>Retained runs</span>
              <input
                type="number"
                min={25}
                max={10_000}
                value={draft.history_limit}
                onChange={(event) => {
                  const history_limit = Number(event.currentTarget.value);
                  setDraft((current) => ({ ...current, history_limit }));
                }}
              />
            </label>
          </div>
          <div className="data-location">
            <span>Application data</span>
            <code>{dataDirectory || "Resolved by native host"}</code>
          </div>
          <button
            className="button button--danger button--small"
            type="button"
            onClick={onClearHistory}
            disabled={busy}
          >
            <Trash2 size={14} />
            Clear completed run history
          </button>
        </section>
      </div>
    </main>
  );
}
