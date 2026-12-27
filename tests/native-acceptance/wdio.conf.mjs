import { existsSync, readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { dirname, join, resolve } from "node:path";
import { loadContext } from "./lib/context.mjs";

const context = loadContext();
const appBinaryPath = process.env.AGENT_HOTKEYS_APP_BINARY
  ? resolve(process.env.AGENT_HOTKEYS_APP_BINARY)
  : null;

if (!appBinaryPath || !existsSync(appBinaryPath)) {
  throw new Error("AGENT_HOTKEYS_APP_BINARY must point to the exact built target executable.");
}

const expectedBinaryPath = resolve(join(context.targetRoot, "src-tauri", "target", "debug", "agent-hotkeys.exe"));
if (!appBinaryPath || appBinaryPath.toLowerCase() !== expectedBinaryPath.toLowerCase()) {
  throw new Error("Acceptance binary is not the exact target-worktree debug executable.");
}
const buildIdentity = JSON.parse(readFileSync(join(dirname(context.contextPath), "built-target.json"), "utf8"));
if (buildIdentity.targetSha !== context.targetSha ||
    buildIdentity.harnessSha !== context.harnessSha ||
    resolve(buildIdentity.binaryPath).toLowerCase() !== appBinaryPath.toLowerCase() ||
    resolve(buildIdentity.tauriConfig) !== resolve(context.tauriConfigPath)) {
  throw new Error("Acceptance binary/build identity does not match the prepared context.");
}
const actualBinaryHash = createHash("sha256").update(readFileSync(appBinaryPath)).digest("hex");
if (actualBinaryHash.toLowerCase() !== String(buildIdentity.binarySha256).toLowerCase()) {
  throw new Error("Acceptance binary SHA-256 changed after the isolated build.");
}

export const config = {
  runner: "local",
  framework: "mocha",
  reporters: ["spec"],
  specs: [resolve("tests/native-acceptance/specs/**/*.e2e.mjs")],
  maxInstances: 1,
  logLevel: "info",
  waitforTimeout: 10000,
  connectionRetryTimeout: 120000,
  connectionRetryCount: 0,
  mochaOpts: {
    ui: "bdd",
    timeout: 120000,
  },
  services: [
    [
      "@wdio/tauri-service",
      {
        driverProvider: "embedded",
        embeddedPort: context.embeddedPort,
        appBinaryPath,
        appArgs: ["--native-acceptance-token", context.runId],
      },
    ],
  ],
  capabilities: [
    {
      browserName: "tauri",
      "wdio:enforceWebDriverClassic": true,
      "tauri:options": {
        application: appBinaryPath,
        args: ["--native-acceptance-token", context.runId],
      },
      "wdio:tauriServiceOptions": {
        appBinaryPath,
        appArgs: ["--native-acceptance-token", context.runId],
        driverProvider: "embedded",
        embeddedPort: context.embeddedPort,
      },
    },
  ],
  before: async () => {
    if (!existsSync(context.manifestPath)) {
      throw new Error("Prepared acceptance manifest disappeared before WebDriver started.");
    }
  },
};
