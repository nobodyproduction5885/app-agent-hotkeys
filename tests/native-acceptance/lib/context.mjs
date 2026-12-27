import { existsSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";

const RESULTS = new Set(["PASS", "FAIL", "BLOCKED", "NOT_RUN"]);

export function loadContext() {
  const rawPath = process.env.AGENT_HOTKEYS_ACCEPTANCE_CONTEXT;
  if (!rawPath) throw new Error("AGENT_HOTKEYS_ACCEPTANCE_CONTEXT is required.");
  const path = resolve(rawPath);
  const context = JSON.parse(readFileSync(path, "utf8"));
  if (context.schemaVersion !== 1 || !context.targetSha || !context.fixtureRoot || !context.receiptPath) {
    throw new Error("Unsupported or incomplete acceptance context.");
  }
  return { ...context, contextPath: path };
}

export function readRuns(context) {
  if (!existsSync(context.runsPath)) return [];
  const text = readFileSync(context.runsPath, "utf8");
  if (!text.trim()) return [];
  const latestById = new Map();
  for (const [index, line] of text.split(/\r?\n/).entries()) {
    if (!line.trim()) continue;
    let record;
    try {
      record = JSON.parse(line);
    } catch (error) {
      throw new Error("Invalid runs.jsonl record " + (index + 1) + ": " + error, { cause: error });
    }
    if (!record || typeof record.id !== "string" || !record.id.trim() ||
        typeof record.action_id !== "string" || !record.action_id.trim()) {
      throw new Error("Invalid run identity at runs.jsonl record " + (index + 1));
    }
    // Storage appends evolving records for a run; the last complete snapshot per
    // run ID is authoritative. Counting journal lines would invent extra runs.
    latestById.set(record.id, record);
  }
  return [...latestById.values()];
}

export function actionRuns(context, actionId) {
  return readRuns(context).filter((run) => run.action_id === actionId);
}

export function artifactLineCount(path) {
  if (!existsSync(path)) return 0;
  return readFileSync(path, "utf8").split(/\r?\n/).filter((line) => line.trim()).length;
}

export async function waitForObserved(check, description, timeoutMs = 15000) {
  const deadline = Date.now() + timeoutMs;
  let last;
  while (Date.now() < deadline) {
    last = await check();
    if (last) return last;
    await new Promise((resolvePromise) => setTimeout(resolvePromise, 100));
  }
  throw new Error("Timed out waiting for " + description + (last ? ": " + JSON.stringify(last) : ""));
}

function writeJsonAtomic(path, value) {
  const temp = path + ".tmp";
  writeFileSync(temp, JSON.stringify(value, null, 2) + "\n", "utf8");
  renameSync(temp, path);
}

export function recordJourney(context, name, result, details = {}) {
  if (!RESULTS.has(result)) throw new Error("Invalid acceptance result: " + result);
  const receipt = JSON.parse(readFileSync(context.receiptPath, "utf8"));
  if (!receipt.journeys || !(name in receipt.journeys)) {
    throw new Error("Unknown acceptance journey: " + name);
  }

  const previous = receipt.journeys[name] ?? {};
  const previousAttempts = Array.isArray(previous.attempts)
    ? previous.attempts
    : previous.observedAt
      ? [{ ...previous, attempts: undefined }]
      : [];
  const attempt = {
    result,
    observedAt: new Date().toISOString(),
    ...details,
  };

  receipt.journeys[name] = {
    ...attempt,
    attempts: [...previousAttempts, attempt],
  };
  writeJsonAtomic(context.receiptPath, receipt);
}

export function snapshotCounts(context) {
  return {
    directRuns: actionRuns(context, "acceptance.direct").length,
    confirmationRuns: actionRuns(context, "acceptance.confirm").length,
    directArtifactLines: artifactLineCount(context.artifacts.direct),
    confirmationArtifactLines: artifactLineCount(context.artifacts.confirm),
  };
}

export function assertDelta(before, after, field, expected) {
  const delta = after[field] - before[field];
  if (delta !== expected) {
    throw new Error(field + " delta expected " + expected + "; observed " + delta);
  }
}

export function receiptDirectory(context) {
  return dirname(context.receiptPath);
}
