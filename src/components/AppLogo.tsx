import { Command } from "lucide-react";

export function AppLogo() {
  return (
    <div className="app-logo" aria-label="Agent Hotkeys">
      <span className="app-logo__mark" aria-hidden="true">
        <Command size={18} strokeWidth={2.2} />
      </span>
      <span>
        <strong>Agent Hotkeys</strong>
        <small>Local action control</small>
      </span>
    </div>
  );
}
