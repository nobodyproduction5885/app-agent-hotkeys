import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import {
  actionRuns,
  assertDelta,
  loadContext,
  recordJourney,
  snapshotCounts,
} from "./lib/context.mjs";

const root = mkdtempSync(join(tmpdir(), "agent-hotkeys-native-harness-selftest-"));
const receiptPath = join(root, "receipt.json");
const contextPath = join(root, "context.json");
const runsPath = join(root, "runs.jsonl");
const directArtifact = join(root, "direct.log");
const confirmArtifact = join(root, "confirm.log");

try {
  writeFileSync(receiptPath, JSON.stringify({
    schemaVersion: 1,
    journeys: {
      registration_approval: { result: "NOT_RUN" },
      confirmation_lifecycle: { result: "NOT_RUN" },
      stale_confirmation: { result: "NOT_RUN" },
      direct_global_shortcut: { result: "NOT_RUN" },
      palette_global_shortcut: { result: "NOT_RUN" },
      tray_reopen: { result: "NOT_RUN" },
      graceful_exit: { result: "NOT_RUN" },
    },
  }, null, 2) + "\n");

  writeFileSync(contextPath, JSON.stringify({
    schemaVersion: 1,
    targetSha: "selftest-target",
    fixtureRoot: root,
    receiptPath,
    runsPath,
    artifacts: {
      direct: directArtifact,
      confirm: confirmArtifact,
    },
  }, null, 2) + "\n");

  process.env.AGENT_HOTKEYS_ACCEPTANCE_CONTEXT = contextPath;
  const context = loadContext();

  writeFileSync(runsPath, [
    JSON.stringify({ id: "direct-1", action_id: "acceptance.direct", status: "queued" }),
    JSON.stringify({ id: "direct-1", action_id: "acceptance.direct", status: "running" }),
    JSON.stringify({ id: "direct-1", action_id: "acceptance.direct", status: "passed" }),
    JSON.stringify({ id: "confirm-1", action_id: "acceptance.confirm", status: "queued" }),
    JSON.stringify({ id: "confirm-1", action_id: "acceptance.confirm", status: "passed" }),
  ].join("\n") + "\n");
  writeFileSync(directArtifact, "DIRECT_OK\n");
  writeFileSync(confirmArtifact, "CONFIRM_OK\n");

  assert.deepEqual(snapshotCounts(context), {
    directRuns: 1,
    confirmationRuns: 1,
    directArtifactLines: 1,
    confirmationArtifactLines: 1,
  });
  assert.equal(actionRuns(context, "acceptance.confirm").length, 1);
  assert.equal(actionRuns(context, "acceptance.direct")[0].status, "passed");
  assertDelta({ directRuns: 0 }, { directRuns: 1 }, "directRuns", 1);

  // Malformed persisted records fail closed and retain the JSON parser cause.
  const validJournal = readFileSync(runsPath, "utf8");
  writeFileSync(runsPath, "{ invalid json\n");
  assert.throws(
    () => actionRuns(context, "acceptance.direct"),
    (error) => error instanceof Error &&
      /Invalid runs\.jsonl record 1/.test(error.message) &&
      error.cause instanceof SyntaxError,
    "Invalid journal records must preserve their original parser error.",
  );
  writeFileSync(runsPath, validJournal);

  recordJourney(context, "registration_approval", "PASS", { selftest: "first" });
  recordJourney(context, "registration_approval", "FAIL", { selftest: "expected-history" });
  recordJourney(context, "registration_approval", "PASS", { selftest: "repaired" });
  const receipt = JSON.parse(readFileSync(receiptPath, "utf8"));
  assert.equal(receipt.journeys.registration_approval.result, "PASS");
  assert.deepEqual(
    receipt.journeys.registration_approval.attempts.map((attempt) => attempt.result),
    ["PASS", "FAIL", "PASS"],
  );

  const negative = spawnSync(
    process.execPath,
    [resolve("tests/native-acceptance/selftest-negative.mjs")],
    { encoding: "utf8" },
  );
  assert.notEqual(negative.status, 0, "Deliberately failing assertion child must exit nonzero.");
  assert.match(
    (negative.stderr ?? "") + (negative.stdout ?? ""),
    /delta expected 1; observed 0/,
  );

  console.log(JSON.stringify({
    result: "PASS",
    countAssertions: true,
    receiptMutation: true,
    retryHistoryPreserved: true,
    deliberateFailureExitCode: negative.status,
  }, null, 2));
} finally {
  rmSync(root, { recursive: true, force: true });
}
