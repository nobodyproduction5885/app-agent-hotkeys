import { useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import {
  Bot,
  Check,
  ChevronRight,
  CircleStop,
  Command,
  FileCode2,
  FolderOpen,
  Keyboard,
  ListTree,
  LoaderCircle,
  Play,
  Search,
  Terminal,
  UserRound,
  X,
} from "lucide-react";
import type {
  ActionSummary,
  AppSettings,
  ProjectSummary,
  RunRecord,
} from "../types";
import { searchActions } from "../lib/actionSearch";
import { formatDuration, isActiveStatus } from "../lib/format";
import { StatusBadge } from "./StatusBadge";

interface CommandPaletteProps {
  open: boolean;
  project: ProjectSummary | null;
  actions: ActionSummary[];
  settings: AppSettings;
  runs: RunRecord[];
  onClose(): void;
  onRun(action: ActionSummary): Promise<RunRecord | null>;
  onCancel(runId: string): Promise<void>;
  onReviewManifest(): void;
}

const actionIcons = {
  command: Terminal,
  open: FolderOpen,
  sequence: ListTree,
} satisfies Record<ActionSummary["action_type"], typeof Terminal>;

export function CommandPalette({
  open,
  project,
  actions,
  settings,
  runs,
  onClose,
  onRun,
  onCancel,
  onReviewManifest,
}: CommandPaletteProps) {
  const [query, setQuery] = useState("");
  const deferredQuery = useDeferredValue(query);
  const [index, setIndex] = useState(0);
  const [launchedRunId, setLaunchedRunId] = useState<string | null>(null);
  const [launching, setLaunching] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  const results = useMemo(
    () => searchActions(actions, deferredQuery, settings.agent_mode).slice(0, 12),
    [actions, deferredQuery, settings.agent_mode],
  );
  const launchedRun = launchedRunId
    ? runs.find((run) => run.id === launchedRunId) ?? null
    : null;

  useEffect(() => {
    if (!open) return;
    const timeout = window.setTimeout(() => inputRef.current?.focus(), 20);
    return () => window.clearTimeout(timeout);
  }, [open]);

  if (!open) return null;

  const execute = async (action: ActionSummary) => {
    setLaunching(true);
    try {
      const run = await onRun(action);
      if (run) {
        setLaunchedRunId(run.id);
      } else {
        onClose();
      }
    } finally {
      setLaunching(false);
    }
  };

  const onKeyDown = (event: React.KeyboardEvent) => {
    if (launchedRun) {
      if (event.key === "Escape" || event.key === "Enter") {
        event.preventDefault();
        onClose();
      }
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      onClose();
    } else if (event.key === "ArrowDown") {
      event.preventDefault();
      setIndex((current) => Math.min(current + 1, Math.max(results.length - 1, 0)));
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      setIndex((current) => Math.max(current - 1, 0));
    } else if (event.key === "Enter") {
      event.preventDefault();
      const action = results[index];
      if (action && project?.trusted && !launching) {
        void execute(action);
      }
    }
  };

  return (
    <div className="palette-backdrop" role="presentation" onMouseDown={onClose}>
      <section
        className="command-palette"
        role="dialog"
        aria-modal="true"
        aria-label="Run project action"
        onKeyDown={onKeyDown}
        onMouseDown={(event) => event.stopPropagation()}
      >
        <header className="command-palette__header">
          <div>
            <span>Project</span>
            <strong>{project?.title ?? "No project selected"}</strong>
          </div>
          <div className="command-palette__mode">
            {settings.agent_mode ? <Bot size={14} /> : <UserRound size={14} />}
            {settings.agent_mode ? "Agent-safe actions" : "All approved actions"}
          </div>
          <button className="icon-button" type="button" onClick={onClose} aria-label="Close palette">
            <X size={18} />
          </button>
        </header>

        {launchedRun ? (
          <div className="palette-result">
            <div className="palette-result__status">
              <span className={`palette-result__mark palette-result__mark--${launchedRun.status}`}>
                {isActiveStatus(launchedRun.status) ? (
                  <LoaderCircle size={30} className="spin" />
                ) : launchedRun.status === "passed" ? (
                  <Check size={30} />
                ) : (
                  <CircleStop size={30} />
                )}
              </span>
              <div>
                <StatusBadge status={launchedRun.status} />
                <h2>{launchedRun.action_title}</h2>
                <code>{launchedRun.action_id}</code>
              </div>
            </div>
            <pre>{launchedRun.output || launchedRun.message || "Waiting for process output…"}</pre>
            <dl>
              <div>
                <dt>Exit code</dt>
                <dd>{launchedRun.exit_code ?? "—"}</dd>
              </div>
              <div>
                <dt>Duration</dt>
                <dd>{formatDuration(launchedRun.duration_ms)}</dd>
              </div>
              <div>
                <dt>Run</dt>
                <dd>{launchedRun.id.slice(0, 18)}</dd>
              </div>
            </dl>
            <div className="palette-result__actions">
              {isActiveStatus(launchedRun.status) ? (
                <button
                  className="button button--danger"
                  type="button"
                  onClick={() => void onCancel(launchedRun.id)}
                >
                  <CircleStop size={15} />
                  Cancel
                </button>
              ) : null}
              <button className="button button--primary" type="button" onClick={onClose}>
                Done
              </button>
            </div>
          </div>
        ) : !project ? (
          <div className="palette-blocked">
            <FileCode2 size={24} />
            <strong>Select a project first</strong>
            <p>The command palette always runs against an explicit active project.</p>
          </div>
        ) : !project.trusted ? (
          <div className="palette-blocked">
            <FileCode2 size={24} />
            <strong>Manifest approval required</strong>
            <p>Actions remain unavailable until the current local YAML hash is approved.</p>
            <button className="button button--warning" type="button" onClick={onReviewManifest}>
              Review manifest
            </button>
          </div>
        ) : (
          <>
            <label className="palette-search">
              <Command size={19} />
              <input
                ref={inputRef}
                value={query}
                onChange={(event) => {
                  setQuery(event.currentTarget.value);
                  setIndex(0);
                }}
                placeholder="Type an action ID, title, alias, tag, or shortcut"
                aria-label="Search project actions"
              />
              <kbd>Esc</kbd>
            </label>
            <div className="palette-results">
              {results.length ? (
                results.map((action, resultIndex) => {
                  const Icon = actionIcons[action.action_type];
                  return (
                    <button
                      key={action.id}
                      type="button"
                      className={`palette-result-row${index === resultIndex ? " is-selected" : ""}`}
                      onMouseEnter={() => setIndex(resultIndex)}
                      onClick={() => void execute(action)}
                      disabled={launching}
                    >
                      <span className={`action-type-icon action-type-icon--${action.action_type}`}>
                        <Icon size={17} />
                      </span>
                      <span>
                        <strong>{action.title}</strong>
                        <code>{action.id}</code>
                      </span>
                      <span className="palette-result-row__meta">
                        {action.shortcut ? (
                          <>
                            <Keyboard size={12} />
                            <kbd>{action.shortcut}</kbd>
                          </>
                        ) : action.confirmation_required ? (
                          "Confirm"
                        ) : (
                          action.action_type
                        )}
                      </span>
                      <ChevronRight size={15} />
                    </button>
                  );
                })
              ) : (
                <div className="palette-no-results">
                  <Search size={20} />
                  No approved actions match “{query}”.
                </div>
              )}
            </div>
            <footer className="command-palette__footer">
              <span>
                <kbd>↑</kbd>
                <kbd>↓</kbd>
                Navigate
              </span>
              <span>
                <kbd>Enter</kbd>
                <Play size={12} fill="currentColor" />
                Run
              </span>
              <span>
                {results.length} of {settings.agent_mode ? "agent-safe" : "all"} actions
              </span>
            </footer>
          </>
        )}
      </section>
    </div>
  );
}
