import { Activity, CircleStop, Cpu, Gauge, Play, TimerReset } from "lucide-react";
import type { ProjectSummary, ServiceSummary } from "../types";
import { formatRelativeTime } from "../lib/format";
import { EmptyState } from "./EmptyState";

interface ServicesViewProps {
  project: ProjectSummary | null;
  services: ServiceSummary[];
  busy: boolean;
  onStop(serviceKey: string): void;
}

export function ServicesView({ project, services, busy, onStop }: ServicesViewProps) {
  const visibleServices = project
    ? services.filter((service) => service.project_id === project.id)
    : services;

  return (
    <main className="view">
      <section className="view-heading view-heading--compact">
        <div>
          <h1>Managed services</h1>
          <p>
            Long-running development processes remain attached to Agent Hotkeys for status and
            whole-tree cancellation.
          </p>
        </div>
      </section>

      {visibleServices.length === 0 ? (
        <EmptyState
          icon={Activity}
          title="No managed services"
          description="Run an action with mode: service to start a process that can be monitored and stopped here."
        />
      ) : (
        <section className="service-list">
          {visibleServices.map((service) => (
            <article className="service-card" key={service.key}>
              <header>
                <span className="service-card__pulse" aria-hidden="true">
                  <Play size={14} fill="currentColor" />
                </span>
                <div>
                  <strong>{service.action_title}</strong>
                  <code>{service.action_id}</code>
                </div>
                <span className="service-state">running</span>
              </header>
              <dl>
                <div>
                  <dt>
                    <Cpu size={13} />
                    Process ID
                  </dt>
                  <dd>{service.pid ?? "Pending"}</dd>
                </div>
                <div>
                  <dt>
                    <TimerReset size={13} />
                    Started
                  </dt>
                  <dd>{formatRelativeTime(service.started_at)}</dd>
                </div>
                <div>
                  <dt>
                    <Gauge size={13} />
                    Project
                  </dt>
                  <dd>{service.project_title}</dd>
                </div>
              </dl>
              <footer>
                <code>{service.key}</code>
                <button
                  className="button button--danger button--small"
                  type="button"
                  onClick={() => onStop(service.key)}
                  disabled={busy}
                >
                  <CircleStop size={14} />
                  Stop service
                </button>
              </footer>
            </article>
          ))}
        </section>
      )}
    </main>
  );
}
