import {
  Ban,
  Check,
  CircleDashed,
  CircleStop,
  Clock3,
  LoaderCircle,
  Pause,
  Play,
  TriangleAlert,
  X,
} from "lucide-react";
import type { RunStatus } from "../types";
import { statusLabel } from "../lib/format";

const icons = {
  queued: Clock3,
  running: LoaderCircle,
  service_running: Play,
  passed: Check,
  failed: X,
  timed_out: Clock3,
  canceling: CircleDashed,
  canceled: CircleStop,
  blocked: Ban,
  interrupted: TriangleAlert,
} satisfies Record<RunStatus, typeof Check>;

export function StatusBadge({ status }: { status: RunStatus }) {
  const Icon = icons[status];
  return (
    <span className={`status-badge status-badge--${status}`}>
      <Icon
        size={13}
        strokeWidth={2.2}
        className={status === "running" || status === "canceling" ? "spin" : undefined}
      />
      {statusLabel(status)}
    </span>
  );
}

export function PauseBadge() {
  return (
    <span className="status-badge status-badge--paused">
      <Pause size={13} strokeWidth={2.2} />
      paused
    </span>
  );
}
