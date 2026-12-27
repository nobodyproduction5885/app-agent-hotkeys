import { Command, LoaderCircle } from "lucide-react";

export function LoadingScreen() {
  return (
    <div className="loading-screen">
      <span>
        <Command size={24} />
      </span>
      <strong>Agent Hotkeys</strong>
      <p>Loading local projects and action approvals…</p>
      <LoaderCircle size={20} className="spin" />
    </div>
  );
}
