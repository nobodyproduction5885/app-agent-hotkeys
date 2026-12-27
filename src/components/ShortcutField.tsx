import { useCallback, useEffect, useId, useRef, useState } from "react";
import { removeShortcutToken, shortcutFromKey, type BeginShortcutCapture } from "../lib/shortcutRecording";

export interface ShortcutFieldProps {
  label: string;
  value: string;
  disabled?: boolean;
  onChange(value: string): void;
  beginCapture?: BeginShortcutCapture;
}

export function ShortcutField({ label, value, disabled, onChange, beginCapture }: ShortcutFieldProps) {
  const id = useId();
  const [custom, setCustom] = useState(false);
  const [recording, setRecording] = useState(false);
  const release = useRef<(() => void) | null>(null);

  const stopRecording = useCallback(() => {
    release.current?.();
    release.current = null;
    setRecording(false);
  }, []);

  useEffect(() => {
    window.addEventListener("blur", stopRecording);
    return () => {
      window.removeEventListener("blur", stopRecording);
      release.current?.();
    };
  }, [stopRecording]);

  return (
    <div className="field shortcut-field">
      <div className="shortcut-field__heading">
        <label id={id + "-label"} htmlFor={id}>{label}</label>
        <button
          className="button button--quiet button--small"
          type="button"
          disabled={disabled}
          onClick={() => {
            stopRecording();
            setCustom((current) => !current);
          }}
        >
          {custom ? "Record keys" : "Custom text"}
        </button>
      </div>
      {custom ? (
        <input
          id={id}
          value={value}
          disabled={disabled}
          spellCheck={false}
          autoComplete="off"
          aria-describedby={id + "-hint"}
          onChange={(event) => {
            const nextValue = event.currentTarget.value;
            onChange(nextValue);
          }}
        />
      ) : (
        <button
          id={id}
          className="shortcut-field__recorder"
          type="button"
          disabled={disabled}
          aria-labelledby={id + "-label"}
          aria-describedby={id + "-hint"}
          aria-pressed={recording}
          onClick={() => {
            release.current?.();
            release.current = beginCapture?.(onChange) ?? null;
            setRecording(true);
          }}
          onBlur={stopRecording}
          onKeyDown={(event) => {
            if (!recording) return;
            if (event.key === "Tab") {
              stopRecording();
              return;
            }
            event.preventDefault();
            event.stopPropagation();
            if (event.repeat || event.nativeEvent.isComposing) return;
            const plainKey = !event.ctrlKey && !event.altKey && !event.shiftKey && !event.metaKey;
            if (plainKey && event.key === "Escape") {
              stopRecording();
            } else if (plainKey && (event.key === "Backspace" || event.key === "Delete")) {
              onChange(removeShortcutToken(value));
            } else {
              const shortcut = shortcutFromKey(event);
              if (shortcut !== null) onChange(shortcut);
            }
          }}
        >
          <span className="shortcut-field__keys">
            {value ? value.split("+").filter(Boolean).map((key, index) => (
              <kbd key={index}>{key.length === 1 ? key.toUpperCase() : key}</kbd>
            )) : <span className="shortcut-field__empty">No keys</span>}
          </span>
          <span className="shortcut-field__record-label">{recording ? "Listening…" : "Record shortcut"}</span>
        </button>
      )}
      <span id={id + "-hint"} className="shortcut-field__hint">
        {custom
          ? "Edit characters, including + separators. Changes apply on Save settings."
          : recording
            ? "Press your shortcut. Backspace/Delete removes one key. Tab or Esc finishes."
            : "Click Record shortcut, then press the keys together. Changes apply on Save settings."}
      </span>
    </div>
  );
}
