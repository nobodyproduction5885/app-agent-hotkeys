import {
  Ban,
  CircleStop,
  Clock3,
  History,
  ScrollText,
  TerminalSquare,
  UserRound,
} from "lucide-react";
import type { ProjectSummary, RunRecord } from "../types";
import { formatDuration, formatRelativeTime, isActiveStatus } from "../lib/format";
import { EmptyState } from "./EmptyState";
import { StatusBadge } from "./StatusBadge";

interface RunsViewProps {
  project: ProjectSummary | null;
  runs: RunRecord[];
  selectedRun: RunRecord | null;
  busy: boolean;
  onSelectRun(runId: string): void;
  onCancelRun(runId: string): void;
  onClearHistory(): void;
}

export function RunsView({
  project,
  runs,
  selectedRun,
  busy,
  onSelectRun,
  onCancelRun,
  onClearHistory,
}: RunsViewProps) {
  const visibleRuns = project ? runs.filter((run) => run.project_id === project.id) : runs;
  const detail =
    selectedRun && visibleRuns.some((run) => run.id === selectedRun.id)
      ? selectedRun
      : visibleRuns[0] ?? null;

  return (
    <main className="view view--runs">
      <section className="view-heading view-heading--compact">
        <div>
          <h1>Run history</h1>
          <p>
            Inspect exact caller, manifest hash, process status, output, and validation result.
          </p>
        </div>
        <button
          className="button button--quiet"
          type="button"
          onClick={onClearHistory}
          disabled={busy || visibleRuns.some((run) => isActiveStatus(run.status))}
        >
          <Ban size={15} />
          Clear completed
        </button>
      </section>

      {visibleRuns.length === 0 ? (
        <EmptyState
          icon={History}
          title="No retained runs"
          description="Invoked actions will appear here with their output and final status."
        />
      ) : (
        <div className="run-layout">
          <section className="run-list surface" aria-label="Runs">
            {visibleRuns.map((run) => (
              <button
                key={run.id}
                type="button"
                className={`run-list-item${detail?.id === run.id ? " is-selected" : ""}`}
                onClick={() => onSelectRun(run.id)}
              >
                <span className="run-list-item__top">
                  <strong>{run.action_title}</strong>
                  <StatusBadge status={run.status} />
                </span>
                <code>{run.action_id}</code>
                <span className="run-list-item__meta">
                  <span>
                    <Clock3 size={12} />
                    {formatRelativeTime(run.started_at)}
                  </span>
                  <span>{formatDuration(run.duration_ms)}</span>
                </span>
              </button>
            ))}
          </section>

          {detail ? (
            <section className="run-detail surface">
              <header className="run-detail__header">
                <div>
                  <span className="section-kicker">{detail.project_title}</span>
                  <h2>{detail.action_title}</h2>
                  <code>{detail.action_id}</code>
                </div>
                <div className="run-detail__status">
                  <StatusBadge status={detail.status} />
                  {isActiveStatus(detail.status) ? (
                    <button
                      className="button button--danger button--small"
                      type="button"
                      onClick={() => onCancelRun(detail.id)}
                      disabled={busy}
                    >
                      <CircleStop size={14} />
                      Cancel
                    </button>
                  ) : null}
                </div>
              </header>

              <dl className="detail-grid">
                <div>
                  <dt>Run ID</dt>
                  <dd>{detail.id}</dd>
                </div>
                <div>
                  <dt>Caller</dt>
                  <dd>
                    <UserRound size={13} />
                    {detail.caller}
                  </dd>
                </div>
                <div>
                  <dt>Process ID</dt>
                  <dd>{detail.pid ?? "—"}</dd>
                </div>
                <div>
                  <dt>Exit code</dt>
                  <dd>{detail.exit_code ?? "—"}</dd>
                </div>
                <div>
                  <dt>Duration</dt>
                  <dd>{formatDuration(detail.duration_ms)}</dd>
                </div>
                <div>
                  <dt>Manifest</dt>
                  <dd title={detail.manifest_hash}>{detail.manifest_hash.slice(0, 14)}</dd>
                </div>
              </dl>

              <div className="output-panel">
                <header>
                  <span>
                    <TerminalSquare size={15} />
                    Captured output
                  </span>
                  {detail.output_truncated ? <small>Tail truncated to configured limit</small> : null}
                </header>
                <pre>{detail.output || detail.message || "No output was captured."}</pre>
              </div>

              {detail.message ? (
                <div className="run-message">
                  <ScrollText size={15} />
                  {detail.message}
                </div>
              ) : null}
            </section>
          ) : null}
        </div>
      )}
    </main>
  );
}
