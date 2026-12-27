import { readdirSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const nativeRoot = join(root, "tests", "native-acceptance");

function collect(rootPath) {
  const result = [];
  for (const entry of readdirSync(rootPath, { withFileTypes: true })) {
    const path = join(rootPath, entry.name);
    if (entry.isDirectory()) result.push(...collect(path));
    else if (entry.isFile() && entry.name.endsWith(".mjs")) result.push(path);
  }
  return result.sort();
}

const files = collect(nativeRoot);
if (files.length < 5) throw new Error("Native harness file inventory is unexpectedly small.");

for (const file of files) {
  const check = spawnSync(process.execPath, ["--check", file], {
    encoding: "utf8",
    cwd: root,
  });
  if (check.status !== 0) {
    throw new Error("Node syntax FAILED for " + relative(root, file) + ": " +
      (check.stderr || check.stdout || "unknown parser failure"));
  }
}

for (const selftestFile of ["selftest.mjs", "finalize-selftest.mjs"]) {
  const selftest = spawnSync(
    process.execPath,
    [join(nativeRoot, selftestFile)],
    { encoding: "utf8", cwd: root },
  );
  if (selftest.status !== 0) {
    throw new Error(selftestFile + " FAILED: " +
      (selftest.stderr || selftest.stdout || "unknown failure"));
  }
}

console.log(JSON.stringify({
  result: "PASS",
  checkedNodeModules: files.length,
  expectedNegativeChildAndReceiptHistory: "PASS",
  hostFinalizationPositiveAndNegative: "PASS",
}, null, 2));
