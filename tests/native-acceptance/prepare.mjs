import { createHash, randomUUID } from "node:crypto";
import { execFileSync } from "node:child_process";
import {
  cpSync,
  existsSync,
  mkdirSync,
  readFileSync,
  realpathSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

function parseArgs(argv) {
  const result = {};
  for (let index = 0; index < argv.length; index += 1) {
    const key = argv[index];
    if (!key.startsWith("--")) throw new Error("Unexpected argument: " + key);
    const value = argv[index + 1];
    if (!value || value.startsWith("--")) throw new Error("Missing value for " + key);
    result[key.slice(2)] = value;
    index += 1;
  }
  return result;
}

function git(cwd, ...args) {
  return execFileSync("git", ["-C", cwd, ...args], { encoding: "utf8" }).trim();
}

function sha256(text) {
  return createHash("sha256").update(text, "utf8").digest("hex");
}

function ensureCleanRepo(path, expectedSha, label) {
  const root = realpathSync(path);
  const actual = git(root, "rev-parse", "HEAD");
  if (actual !== expectedSha) {
    throw new Error(label + " HEAD mismatch. Expected " + expectedSha + "; found " + actual);
  }
  const status = git(root, "status", "--short");
  if (status) throw new Error(label + " worktree is not clean.");
  return root;
}

if (process.platform !== "win32") {
  throw new Error("Native Agent Hotkeys acceptance currently supports Windows only.");
}

const args = parseArgs(process.argv.slice(2));
if (!args.repo || !args["target-sha"]) {
  throw new Error("Usage: node prepare.mjs --repo <target-worktree> --target-sha <sha> [--run-id <id>]");
}

const harnessRoot = realpathSync(resolve(fileURLToPath(new URL("../..", import.meta.url))));
const harnessSha = git(harnessRoot, "rev-parse", "HEAD");
if (git(harnessRoot, "status", "--short")) {
  throw new Error("Harness worktree must be clean so its identity is reproducible.");
}

const targetRoot = ensureCleanRepo(resolve(args.repo), args["target-sha"], "Target");
if (targetRoot.toLowerCase() === harnessRoot.toLowerCase()) {
  throw new Error("Target worktree must be separate from the harness worktree.");
}
const suffix = (args["run-id"] ?? randomUUID().replaceAll("-", "").slice(0, 8)).toLowerCase();
if (!/^[a-z0-9][a-z0-9-]{2,40}$/.test(suffix)) throw new Error("Unsafe run id: " + suffix);

const runId = "native-acceptance-" + suffix;
const projectId = "agent-hotkeys-" + runId;
const fixtureRoot = join(targetRoot, "smoke-artifacts", runId);
const scriptsRoot = join(fixtureRoot, "scripts");
const artifactsRoot = join(fixtureRoot, "artifacts");
const tempRoot = join(tmpdir(), "agent-hotkeys-" + runId);
const identifier = "com.nobodyworld.agenthotkeys.acceptance." + suffix;
const embeddedPort = 44000 + (Number.parseInt(sha256(runId).slice(0, 8), 16) % 1000);
const localAppData = process.env.LOCALAPPDATA;
if (!localAppData) throw new Error("LOCALAPPDATA is unavailable.");
const dataDirectory = join(localAppData, identifier);

for (const path of [fixtureRoot, tempRoot, dataDirectory]) {
  if (existsSync(path)) throw new Error("Fresh acceptance path already exists: " + path);
}

mkdirSync(scriptsRoot, { recursive: true });
mkdirSync(artifactsRoot, { recursive: true });
mkdirSync(tempRoot, { recursive: true });

const fixtureRelative = relative(targetRoot, fixtureRoot).replaceAll("\\", "/");
try {
  execFileSync("git", ["-C", targetRoot, "check-ignore", "-q", "--", fixtureRelative]);
} catch {
  throw new Error("Fresh acceptance fixture must be Git-ignored: " + fixtureRelative);
}
const trackedFixtureEntries = git(targetRoot, "ls-files", "--", fixtureRelative);
if (trackedFixtureEntries) {
  throw new Error("Fresh acceptance fixture unexpectedly contains tracked entries.");
}

const fixtureSource = resolve(harnessRoot, "fixtures", "native-acceptance");
cpSync(join(fixtureSource, "scripts", "direct.ps1"), join(scriptsRoot, "direct.ps1"));
cpSync(join(fixtureSource, "scripts", "confirm.ps1"), join(scriptsRoot, "confirm.ps1"));

const template = readFileSync(join(fixtureSource, "manifest.template.yaml"), "utf8");
const manifestText = template
  .replaceAll("__PROJECT_ID__", projectId)
  .replaceAll("__RUN_ID__", runId);
const manifestPath = join(fixtureRoot, ".agent-hotkeys.local.yaml");
writeFileSync(manifestPath, manifestText, "utf8");

const normalizedManifest = manifestText.replaceAll("\r\n", "\n");
const manifestHash = sha256(normalizedManifest);
const tauriConfigPath = join(tempRoot, "tauri.acceptance.conf.json");
writeFileSync(
  tauriConfigPath,
  JSON.stringify(
    {
      identifier,
      app: {
        windows: [
          {
            label: "main",
            title: "Agent Hotkeys Native Acceptance " + suffix,
            width: 1320,
            height: 820,
            minWidth: 980,
            minHeight: 640,
            center: true,
            resizable: true,
            fullscreen: false,
            visible: true,
            decorations: true,
          },
        ],
      },
    },
    null,
    2,
  ) + "\n",
  "utf8",
);

const receiptPath = join(tempRoot, "receipt.json");
const contextPath = join(tempRoot, "context.json");
const context = {
  schemaVersion: 1,
  runId,
  projectId,
  targetRoot,
  targetSha: args["target-sha"],
  harnessRoot,
  harnessSha,
  fixtureRoot,
  manifestPath,
  manifestHash,
  artifacts: {
    direct: join(artifactsRoot, "direct.log"),
    confirm: join(artifactsRoot, "confirm.log"),
  },
  tauriConfigPath,
  identifier,
  embeddedPort,
  dataDirectory,
  statePath: join(dataDirectory, "state.json"),
  runsPath: join(dataDirectory, "runs.jsonl"),
  receiptPath,
  hostFinalizationPath: join(tempRoot, "host-finalization.json"),
  processCensusPath: join(tempRoot, "process-census-before-close.json"),
  directShortcut: "Ctrl+Alt+9",
};

writeFileSync(contextPath, JSON.stringify(context, null, 2) + "\n", "utf8");
writeFileSync(
  receiptPath,
  JSON.stringify(
    {
      schemaVersion: 1,
      runId,
      targetSha: context.targetSha,
      harnessSha,
      startedAt: new Date().toISOString(),
      journeys: {
        registration_approval: { result: "NOT_RUN" },
        confirmation_lifecycle: { result: "NOT_RUN" },
        stale_confirmation: { result: "NOT_RUN" },
        direct_global_shortcut: { result: "NOT_RUN", reason: "Win32 SendInput stimulus authored but not yet qualified on this target." },
        palette_global_shortcut: { result: "NOT_RUN", reason: "Win32 SendInput stimulus authored but not yet qualified on this target." },
        tray_reopen: { result: "NOT_RUN", reason: "Alt+F4 + global-shortcut reopen journey authored but not yet qualified on this target." },
        graceful_exit: { result: "NOT_RUN", reason: "Acceptance-only production tray Quit bridge authored; host finalization not yet qualified." },
      },
    },
    null,
    2,
  ) + "\n",
  "utf8",
);

console.log(JSON.stringify({ contextPath, receiptPath, runId, targetSha: context.targetSha, harnessSha, manifestHash, embeddedPort }, null, 2));
