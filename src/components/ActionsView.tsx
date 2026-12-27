import { useMemo, useState } from "react";
import {
  Bot,
  ChevronRight,
  FileCode2,
  FolderOpen,
  Keyboard,
  ListTree,
  LockKeyhole,
  Play,
  Search,
  Terminal,
  Timer,
  UserRound,
} from "lucide-react";
import type { ActionSummary, ManifestInspection, ProjectSummary } from "../types";
import { searchActions } from "../lib/actionSearch";
import { EmptyState } from "./EmptyState";

interface ActionsViewProps {
  project: ProjectSummary | null;
  inspection: ManifestInspection | null;
  agentMode: boolean;
  busy: boolean;
  onRun(action: ActionSummary): void;
  onReviewManifest(): void;
  onAddProject(): void;
}

type TypeFilter = "all" | "command" | "open" | "sequence";

const actionIcons = {
  command: Terminal,
  open: FolderOpen,
  sequence: ListTree,
} satisfies Record<ActionSummary["action_type"], typeof Terminal>;

export function ActionsView({
  project,
  inspection,
  agentMode,
  busy,
  onRun,
  onReviewManifest,
  onAddProject,
}: ActionsViewProps) {
  const [query, setQuery] = useState("");
  const [typeFilter, setTypeFilter] = useState<TypeFilter>("all");

  const filtered = useMemo(() => {
    const searched = searchActions(inspection?.actions ?? [], query, agentMode);
    return typeFilter === "all"
      ? searched
      : searched.filter((action) => action.action_type === typeFilter);
  }, [agentMode, inspection?.actions, query, typeFilter]);

  if (!project) {
    return (
      <main className="view view--centered">
        <EmptyState
          icon={FileCode2}
          title="No active project"
          description="Register or select a project to inspect its approved action vocabulary."
          action={
            <button className="button button--primary" type="button" onClick={onAddProject}>
              Add project
            </button>
          }
        />
      </main>
    );
  }

  return (
    <main className="view">
      <section className="view-heading view-heading--compact">
        <div>
          <h1>Project actions</h1>
          <p>
            {agentMode
              ? "Agent mode shows only actions explicitly marked safe for automated callers."
              : "Human mode shows the complete local action manifest."}
          </p>
        </div>
        <div className="mode-summary">
          {agentMode ? <Bot size={16} /> : <UserRound size={16} />}
          {agentMode ? "Agent mode" : "Human mode"}
        </div>
      </section>

      {!project.trusted ? (
        <section className="blocked-callout">
          <LockKeyhole size={20} />
          <div>
            <strong>Execution is blocked</strong>
            <p>Review and approve the current manifest before invoking any action.</p>
          </div>
          <button className="button button--warning" type="button" onClick={onReviewManifest}>
            Review manifest
          </button>
        </section>
      ) : null}

      <section className="action-toolbar">
        <label className="search-field">
          <Search size={17} />
          <input
            value={query}
            onChange={(event) => setQuery(event.currentTarget.value)}
            placeholder="Search id, title, alias, tag, description, or shortcut"
            aria-label="Search actions"
          />
          {query ? (
            <button type="button" onClick={() => setQuery("")}>
              Clear
            </button>
          ) : null}
        </label>
        <div className="segmented-control" aria-label="Action type">
          {(["all", "command", "open", "sequence"] as const).map((filter) => (
            <button
              key={filter}
              className={typeFilter === filter ? "is-active" : ""}
              type="button"
              onClick={() => setTypeFilter(filter)}
            >
              {filter}
            </button>
          ))}
        </div>
      </section>

      <section className="action-table surface">
        <header className="action-table__header">
          <span>Action</span>
          <span>Invocation</span>
          <span>Policy</span>
          <span />
        </header>
        {filtered.length ? (
          filtered.map((action) => {
            const Icon = actionIcons[action.action_type];
            return (
              <div className="action-row" key={action.id}>
                <div className="action-row__identity">
                  <span className={`action-type-icon action-type-icon--${action.action_type}`}>
                    <Icon size={17} />
                  </span>
                  <span>
                    <strong>{action.title}</strong>
                    <code>{action.id}</code>
                    {action.description ? <small>{action.description}</small> : null}
                  </span>
                </div>
                <div className="action-row__invocation">
                  {action.action_type === "command" ? (
                    <>
                      <code>
                        {action.program} {action.args.join(" ")}
                      </code>
                      <small>
                        {action.mode === "service" ? "Managed service" : "One-shot process"}
                        {action.timeout_seconds ? ` · ${action.timeout_seconds}s timeout` : ""}
                      </small>
                    </>
                  ) : action.action_type === "open" ? (
                    <>
                      <code>{action.target}</code>
                      <small>Open approved target</small>
                    </>
                  ) : (
                    <>
                      <code>{action.steps.join(" → ")}</code>
                      <small>{action.steps.length} ordered steps</small>
                    </>
                  )}
                </div>
                <div className="action-row__policy">
                  <span className={action.agent_safe ? "policy-chip is-safe" : "policy-chip"}>
                    {action.agent_safe ? <Bot size={13} /> : <UserRound size={13} />}
                    {action.agent_safe ? "Agent safe" : "Human only"}
                  </span>
                  {action.shortcut ? (
                    <span className="policy-chip" title="Direct shortcut for the active project">
                      <Keyboard size={13} />
                      {action.shortcut}
                    </span>
                  ) : null}
                  {action.confirmation_required ? (
                    <span className="policy-chip needs-confirmation">
                      <LockKeyhole size={13} />
                      Confirm
                    </span>
                  ) : null}
                  {action.timeout_seconds ? (
                    <span className="policy-chip">
                      <Timer size={13} />
                      {action.timeout_seconds}s
                    </span>
                  ) : null}
                </div>
                <button
                  className="run-row-button"
                  type="button"
                  onClick={() => onRun(action)}
                  disabled={busy || !project.trusted}
                  aria-label={`Run ${action.title}`}
                >
                  <Play size={15} fill="currentColor" />
                  Run
                  <ChevronRight size={14} />
                </button>
              </div>
            );
          })
        ) : (
          <div className="table-empty">
            No actions match the current search and policy filters.
          </div>
        )}
      </section>
    </main>
  );
}
