import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const root = mkdtempSync(join(tmpdir(), "agent-hotkeys-finalize-selftest-"));
const finalizer = resolve("tests/native-acceptance/finalize.mjs");

function executeCase(name, overrides, expectedExit, expectedResult) {
  const contextPath = join(root, name + "-context.json");
  const receiptPath = join(root, name + "-receipt.json");
  const evidencePath = join(root, name + "-finalization.json");
  const runId = "selftest-" + name;
  const targetSha = "synthetic-target";

  writeFileSync(contextPath, JSON.stringify({
    schemaVersion: 1,
    runId,
    targetSha,
    fixtureRoot: root,
    receiptPath,
    hostFinalizationPath: evidencePath,
    embeddedPort: 44042,
  }, null, 2));
  writeFileSync(receiptPath, JSON.stringify({
    schemaVersion: 1,
    journeys: {
      graceful_exit: { result: "NOT_RUN" },
    },
  }, null, 2));

  const evidence = {
    schemaVersion: 1,
    runId,
    targetSha,
    embeddedPort: 44042,
    normalQuitRequested: true,
    agentHotkeysProcesses: 0,
    ownedWebView2Processes: 0,
    fixtureOrServiceProcesses: 0,
    acceptanceDevelopmentProcesses: 0,
    developmentListeners: 0,
    port1420Listeners: 0,
    embeddedWebDriverListeners: 0,
    censusedOwnedProcessesAlive: 0,
    recordedActionChildrenAlive: 0,
    unrelatedSentinelSurvived: true,
    fixtureRemoved: true,
    applicationDataRemoved: true,
    ...overrides,
  };
  writeFileSync(evidencePath, JSON.stringify(evidence, null, 2));

  const child = spawnSync(process.execPath, [finalizer], {
    encoding: "utf8",
    cwd: resolve("."),
    env: { ...process.env, AGENT_HOTKEYS_ACCEPTANCE_CONTEXT: contextPath },
  });
  if (expectedExit === 0) {
    assert.equal(child.status, 0, name + ": finalizer should succeed: " + child.stderr);
  } else {
    assert.notEqual(child.status, 0, name + ": finalizer should exit nonzero.");
  }
  const receipt = JSON.parse(readFileSync(receiptPath, "utf8"));
  assert.equal(receipt.journeys.graceful_exit.result, expectedResult);
  assert.equal(receipt.journeys.graceful_exit.attempts.length, 1);
}

try {
  executeCase("clean", {}, 0, "PASS");
  executeCase("surviving-listener", { embeddedWebDriverListeners: 1 }, 1, "FAIL");
  executeCase("unrelated-killed", { unrelatedSentinelSurvived: false }, 1, "FAIL");
  console.log(JSON.stringify({
    result: "PASS",
    cleanFinalization: "PASS",
    survivingListenerRejected: true,
    unrelatedProcessLossRejected: true,
  }, null, 2));
} finally {
  rmSync(root, { recursive: true, force: true });
}
