import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { loadContext, recordJourney } from "./lib/context.mjs";

const context = loadContext();
const evidencePath = process.argv[2]
  ? resolve(process.argv[2])
  : context.hostFinalizationPath;

if (!evidencePath || !existsSync(evidencePath)) {
  throw new Error("Host-finalization evidence is required before graceful_exit can become PASS.");
}

const evidence = JSON.parse(readFileSync(evidencePath, "utf8"));
assert.equal(evidence.schemaVersion, 1, "Unsupported host-finalization schema.");
assert.equal(evidence.runId, context.runId, "Host-finalization runId does not match acceptance context.");
assert.equal(evidence.targetSha, context.targetSha, "Host-finalization target SHA does not match acceptance context.");
assert.equal(evidence.embeddedPort, context.embeddedPort, "Host-finalization embedded port does not match acceptance context.");

const zeroFields = [
  "agentHotkeysProcesses",
  "ownedWebView2Processes",
  "fixtureOrServiceProcesses",
  "acceptanceDevelopmentProcesses",
  "developmentListeners",
  "embeddedWebDriverListeners",
  "censusedOwnedProcessesAlive",
  "recordedActionChildrenAlive",
];

try {
  for (const field of zeroFields) {
    assert.equal(evidence[field], 0, field + " must be zero.");
  }
  assert.equal(evidence.normalQuitRequested, true, "Normal production tray Quit was not requested.");
  assert.equal(evidence.unrelatedSentinelSurvived, true, "Controlled unrelated process/listener did not survive.");
  assert.equal(evidence.fixtureRemoved, true, "Disposable fixture was not finalized.");
  assert.equal(evidence.applicationDataRemoved, true, "Isolated application data was not finalized.");

  recordJourney(context, "graceful_exit", "PASS", {
    evidencePath,
    finalization: Object.fromEntries([
      ...zeroFields.map((field) => [field, evidence[field]]),
      ["unrelatedSentinelSurvived", evidence.unrelatedSentinelSurvived],
      ["fixtureRemoved", evidence.fixtureRemoved],
      ["applicationDataRemoved", evidence.applicationDataRemoved],
    ]),
  });
} catch (error) {
  recordJourney(context, "graceful_exit", "FAIL", {
    evidencePath,
    error: String(error),
    observed: evidence,
  });
  throw error;
}

console.log(JSON.stringify({
  result: "PASS",
  runId: context.runId,
  targetSha: context.targetSha,
  receiptPath: context.receiptPath,
  hostFinalizationPath: evidencePath,
}, null, 2));
