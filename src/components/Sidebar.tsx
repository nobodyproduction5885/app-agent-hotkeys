import {
  Activity,
  FolderKanban,
  History,
  LayoutDashboard,
  Pin,
  Plus,
  Settings,
  ShieldAlert,
  ShieldCheck,
  TerminalSquare,
} from "lucide-react";
import type { AppView, ProjectSummary } from "../types";
import { AppLogo } from "./AppLogo";

interface SidebarProps {
  projects: ProjectSummary[];
  selectedProjectId: string | null;
  view: AppView;
  onViewChange(view: AppView): void;
  onProjectSelect(projectId: string): void;
  onProjectPin(projectId: string, pinned: boolean): void;
  onAddProject(): void;
}

const navigation = [
  { id: "overview", label: "Overview", icon: LayoutDashboard },
  { id: "actions", label: "Actions", icon: TerminalSquare },
  { id: "runs", label: "Run history", icon: History },
  { id: "services", label: "Services", icon: Activity },
  { id: "settings", label: "Settings", icon: Settings },
] satisfies Array<{ id: AppView; label: string; icon: typeof LayoutDashboard }>;

export function Sidebar({
  projects,
  selectedProjectId,
  view,
  onViewChange,
  onProjectSelect,
  onProjectPin,
  onAddProject,
}: SidebarProps) {
  return (
    <aside className="sidebar">
      <div className="sidebar__brand">
        <AppLogo />
      </div>

      <nav className="sidebar__nav" aria-label="Application">
        {navigation.map(({ id, label, icon: Icon }) => (
          <button
            key={id}
            type="button"
            className={`nav-item${view === id ? " is-active" : ""}`}
            onClick={() => onViewChange(id)}
          >
            <Icon size={17} />
            <span>{label}</span>
          </button>
        ))}
      </nav>

      <div className="sidebar__projects">
        <div className="section-label">
          <span>Projects</span>
          <button type="button" className="icon-button icon-button--small" onClick={onAddProject}>
            <Plus size={15} />
            <span className="sr-only">Add project</span>
          </button>
        </div>

        <div className="project-list">
          {projects.length === 0 ? (
            <p className="project-list__empty">No local projects registered.</p>
          ) : (
            projects.map((project) => {
              const selected = project.id === selectedProjectId;
              const TrustIcon = project.trusted ? ShieldCheck : ShieldAlert;
              return (
                <div
                  className={`project-item${selected ? " is-selected" : ""}`}
                  key={project.id}
                >
                  <button
                    type="button"
                    className="project-item__main"
                    onClick={() => onProjectSelect(project.id)}
                  >
                    <span className="project-item__icon">
                      <FolderKanban size={16} />
                    </span>
                    <span className="project-item__copy">
                      <strong>{project.title}</strong>
                      <small>
                        <TrustIcon size={12} />
                        {project.trusted
                          ? `${project.action_count} actions`
                          : "Review required"}
                      </small>
                    </span>
                  </button>
                  <button
                    type="button"
                    className={`project-item__pin${project.pinned ? " is-pinned" : ""}`}
                    aria-label={project.pinned ? "Unpin project" : "Pin project"}
                    onClick={() => onProjectPin(project.id, !project.pinned)}
                  >
                    <Pin size={13} fill={project.pinned ? "currentColor" : "none"} />
                  </button>
                </div>
              );
            })
          )}
        </div>
      </div>
    </aside>
  );
}
