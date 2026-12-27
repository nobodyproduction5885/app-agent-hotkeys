import {
  Activity,
  ArrowRight,
  CheckCircle2,
  Clock3,
  FileCode2,
  History,
  Play,
  ShieldAlert,
  ShieldCheck,
  TerminalSquare,
} from "lucide-react";
import type {
  ActionSummary,
  AppView,
  ManifestInspection,
  ProjectSummary,
  RunRecord,
  ServiceSummary,
} from "../types";
import { formatDuration, formatRelativeTime } from "../lib/format";
import { EmptyState } from "./EmptyState";
import { StatusBadge } from "./StatusBadge";

interface OverviewViewProps {
  project: ProjectSummary | null;
  inspection: ManifestInspection | null;
  runs: RunRecord[];
  services: ServiceSummary[];
  onViewChange(view: AppView): void;
  onRun(action: ActionSummary): void;
  onReviewManifest(): void;
  onAddProject(): void;
}

export function OverviewView({
  project,
  inspection,
  runs,
  services,
  onViewChange,
  onRun,
  onReviewManifest,
  onAddProject,
}: OverviewViewProps) {
  if (!project) {
    return (
      <main className="view view--centered">
        <EmptyState
          icon={TerminalSquare}
          title="Register the first project"
          description="Agent Hotkeys runs only the local actions you explicitly define and approve."
          action={
            <button className="button button--primary" type="button" onClick={onAddProject}>
              Add project
            </button>
          }
        />
      </main>
    );
  }

  const projectRuns = runs.filter((run) => run.project_id === project.id);
  const projectServices = services.filter((service) => service.project_id === project.id);
  const latestRun = projectRuns[0] ?? null;
  const passedRuns = projectRuns.filter((run) => run.status === "passed").length;
  const completedRuns = projectRuns.filter((run) =>
    ["passed", "failed", "timed_out", "canceled", "blocked", "interrupted"].includes(run.status),
  ).length;
  const quickActions =
    inspection?.actions
      .filter((action) => action.agent_safe && !action.confirmation_required)
      .slice(0, 4) ?? [];

  return (
    <main className="view">
      <section className="view-heading">
        <div>
          <h1>{project.title}</h1>
          <p>
            Run approved local workflows without rediscovering terminals, directories, or
            application state.
          </p>
        </div>
        <button className="button button--primary" type="button" onClick={() => onViewChange("actions")}>
          <TerminalSquare size={16} />
          Browse all actions
        </button>
      </section>

      {!project.trusted ? (
        <section className="trust-banner">
          <span className="trust-banner__icon">
            <ShieldAlert size={21} />
          </span>
          <div>
            <strong>Manifest approval required</strong>
            <p>
              The local action definition is new or changed. No action can run until you review
              and approve its current hash.
            </p>
          </div>
          <button className="button button--warning" type="button" onClick={onReviewManifest}>
            Review manifest
          </button>
        </section>
      ) : null}

      <section className="metric-strip" aria-label="Project summary">
        <div className="metric">
          <span>
            <FileCode2 size={16} />
            Registered actions
          </span>
          <strong>{project.action_count}</strong>
          <small>{project.agent_safe_action_count} available to agents</small>
        </div>
        <div className="metric">
          <span>
            <Activity size={16} />
            Managed services
          </span>
          <strong>{projectServices.length}</strong>
          <small>{projectServices.length ? "Running under process control" : "No active services"}</small>
        </div>
        <div className="metric">
          <span>
            <CheckCircle2 size={16} />
            Completed runs
          </span>
          <strong>{completedRuns}</strong>
          <small>{passedRuns} passed in retained history</small>
        </div>
        <div className="metric">
          <span>
            {project.trusted ? <ShieldCheck size={16} /> : <ShieldAlert size={16} />}
            Manifest trust
          </span>
          <strong>{project.trusted ? "Approved" : "Blocked"}</strong>
          <small>{project.manifest_hash?.slice(0, 12) ?? "Manifest missing"}</small>
        </div>
      </section>

      <div className="overview-grid">
        <section className="surface quick-actions">
          <header className="surface__header">
            <div>
              <h2>Quick actions</h2>
              <p>Common safe operations for the active project.</p>
            </div>
            <button className="text-button" type="button" onClick={() => onViewChange("actions")}>
              View all <ArrowRight size={14} />
            </button>
          </header>
          {quickActions.length ? (
            <div className="quick-action-list">
              {quickActions.map((action) => (
                <button
                  key={action.id}
                  className="quick-action"
                  type="button"
                  onClick={() => onRun(action)}
                  disabled={!project.trusted}
                >
                  <span className="quick-action__icon">
                    <Play size={16} fill="currentColor" />
                  </span>
                  <span>
                    <strong>{action.title}</strong>
                    <small>{action.id}</small>
                  </span>
                  <ArrowRight size={16} />
                </button>
              ))}
            </div>
          ) : (
            <div className="inline-empty">No agent-safe actions are currently registered.</div>
          )}
        </section>

        <section className="surface recent-activity">
          <header className="surface__header">
            <div>
              <h2>Recent activity</h2>
              <p>Last run for this project.</p>
            </div>
            <button className="text-button" type="button" onClick={() => onViewChange("runs")}>
              History <ArrowRight size={14} />
            </button>
          </header>
          {latestRun ? (
            <div className="latest-run">
              <div className="latest-run__top">
                <div>
                  <strong>{latestRun.action_title}</strong>
                  <code>{latestRun.action_id}</code>
                </div>
                <StatusBadge status={latestRun.status} />
              </div>
              <pre>{latestRun.output || latestRun.message || "No output was recorded."}</pre>
              <dl className="run-facts">
                <div>
                  <dt>
                    <Clock3 size={13} /> Started
                  </dt>
                  <dd>{formatRelativeTime(latestRun.started_at)}</dd>
                </div>
                <div>
                  <dt>Duration</dt>
                  <dd>{formatDuration(latestRun.duration_ms)}</dd>
                </div>
                <div>
                  <dt>Caller</dt>
                  <dd>{latestRun.caller}</dd>
                </div>
              </dl>
            </div>
          ) : (
            <div className="inline-empty">
              <History size={18} />
              This project has no retained runs.
            </div>
          )}
        </section>
      </div>

      <section className="project-path">
        <div>
          <span>Project root</span>
          <code>{project.root}</code>
        </div>
        <div>
          <span>Manifest</span>
          <code>{project.manifest_path}</code>
        </div>
      </section>
    </main>
  );
}
