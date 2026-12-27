import type { RunStatus } from "../types";

export function formatDuration(durationMs: number | null): string {
  if (durationMs === null) {
    return "—";
  }
  if (durationMs < 1_000) {
    return `${durationMs} ms`;
  }
  const seconds = durationMs / 1_000;
  if (seconds < 60) {
    return `${seconds.toFixed(seconds < 10 ? 1 : 0)} s`;
  }
  const minutes = Math.floor(seconds / 60);
  const remaining = Math.round(seconds % 60);
  return `${minutes}m ${remaining}s`;
}

export function formatRelativeTime(value: string | null): string {
  if (!value) {
    return "Never";
  }
  const delta = Date.now() - new Date(value).getTime();
  if (delta < 0 || Number.isNaN(delta)) {
    return new Date(value).toLocaleString();
  }
  if (delta < 30_000) {
    return "Just now";
  }
  const minutes = Math.floor(delta / 60_000);
  if (minutes < 60) {
    return `${minutes}m ago`;
  }
  const hours = Math.floor(minutes / 60);
  if (hours < 24) {
    return `${hours}h ago`;
  }
  const days = Math.floor(hours / 24);
  if (days < 7) {
    return `${days}d ago`;
  }
  return new Date(value).toLocaleDateString();
}

export function statusLabel(status: RunStatus): string {
  return status.replaceAll("_", " ");
}

export function isActiveStatus(status: RunStatus): boolean {
  return ["queued", "running", "service_running", "canceling"].includes(status);
}

export function basename(path: string): string {
  const normalized = path.replaceAll("\\", "/").replace(/\/+$/, "");
  return normalized.split("/").at(-1) ?? path;
}

export function normalizeSearch(value: string): string {
  return value.trim().toLocaleLowerCase();
}
