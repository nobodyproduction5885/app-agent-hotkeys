import {
  Command,
  MonitorCog,
  Pause,
  Play,
  ShieldCheck,
  TriangleAlert,
} from "lucide-react";
import type { AppSettings, ProjectSummary } from "../types";
import { PauseBadge } from "./StatusBadge";

interface TopBarProps {
  project: ProjectSummary | null;
  settings: AppSettings;
  runtime: string;
  busy: boolean;
  onOpenPalette(): void;
  onSetPaused(paused: boolean): void;
  onReviewManifest(): void;
}

export function TopBar({
  project,
  settings,
  runtime,
  busy,
  onOpenPalette,
  onSetPaused,
  onReviewManifest,
}: TopBarProps) {
  return (
    <header className="topbar">
      <div className="topbar__context">
        {project ? (
          <>
            <div>
              <span>Active project</span>
              <strong>{project.title}</strong>
            </div>
            <button
              type="button"
              className={`trust-indicator${project.trusted ? " is-trusted" : " needs-review"}`}
              onClick={onReviewManifest}
            >
              {project.trusted ? <ShieldCheck size={15} /> : <TriangleAlert size={15} />}
              {project.trusted ? "Manifest approved" : "Review manifest"}
            </button>
          </>
        ) : (
          <div>
            <span>Active project</span>
            <strong>No project selected</strong>
          </div>
        )}
      </div>

      <div className="topbar__actions">
        <span className="runtime-indicator" title="Current runtime">
          <MonitorCog size={14} />
          {runtime === "tauri" ? "Native host" : "Browser demo"}
        </span>
        {settings.paused ? <PauseBadge /> : null}
        <button
          type="button"
          className="button button--quiet"
          onClick={() => onSetPaused(!settings.paused)}
          disabled={busy}
        >
          {settings.paused ? <Play size={15} /> : <Pause size={15} />}
          {settings.paused ? "Resume" : "Pause"}
        </button>
        <button
          type="button"
          className="palette-trigger"
          onClick={onOpenPalette}
          disabled={!project}
        >
          <Command size={16} />
          <span>Run action</span>
          <kbd>{settings.summon_shortcut}</kbd>
        </button>
      </div>
    </header>
  );
}
