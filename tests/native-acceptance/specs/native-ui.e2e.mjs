import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { resolve } from "node:path";
import {
  actionRuns,
  artifactLineCount,
  assertDelta,
  loadContext,
  recordJourney,
  snapshotCounts,
  waitForObserved,
} from "../lib/context.mjs";

const context = loadContext();
const appBinaryPath = process.env.AGENT_HOTKEYS_APP_BINARY
  ? resolve(process.env.AGENT_HOTKEYS_APP_BINARY)
  : null;
if (!appBinaryPath) throw new Error("AGENT_HOTKEYS_APP_BINARY is required.");
const shortcutHelper = resolve("tests/native-acceptance/helpers/send-shortcut.ps1");

function sendShortcut(shortcut, focus = false) {
  const args = ["-NoProfile", "-File", shortcutHelper, "-Shortcut", shortcut];
  if (focus) args.push("-FocusExecutable", appBinaryPath);
  if (shortcut === "Alt+F4") args.push("-CensusPath", context.processCensusPath);
  execFileSync("pwsh", args, { stdio: "inherit" });
}

async function closePaletteIfOpen() {
  const palette = $('[role="dialog"][aria-label="Run project action"]');
  if (await palette.isDisplayed().catch(() => false)) {
    await clickAndWait($('[aria-label="Close palette"]'));
    await palette.waitForDisplayed({ reverse: true });
  }
}

async function setPaletteShortcut(value) {
  await clickAndWait(navButton("Settings"));
  const field = $('//div[contains(@class,"shortcut-field")][.//label[normalize-space(.)="Open command palette"]]');
  const custom = field.$('.//button[contains(normalize-space(.),"Custom text")]');
  if (await custom.isExisting()) await clickAndWait(custom);
  const input = field.$("input");
  await input.waitForDisplayed();
  await input.setValue(value);
  await clickAndWait(buttonContaining("Save settings"));
  await browser.waitUntil(async () => (await $("button.palette-trigger kbd").getText()) === value, {
    timeout: 10000,
    timeoutMsg: "palette shortcut did not persist",
  });
}

function buttonContaining(text) {
  return $('//button[contains(normalize-space(.), "' + text + '")]');
}

function navButton(label) {
  return $('//nav[@aria-label="Application"]//button[.//span[normalize-space(.)="' + label + '"]]');
}

async function clickAndWait(element) {
  await element.waitForClickable();
  await element.click();
}

async function confirmationDialog() {
  return $('//section[@role="dialog" and .//h2[normalize-space(.)="Confirm local action"]]');
}

async function openConfirmationFromActions() {
  await clickAndWait(navButton("Actions"));
  const run = $('[aria-label="Run Confirmation lifecycle proof"]');
  await clickAndWait(run);
  const dialog = await confirmationDialog();
  await dialog.waitForDisplayed();
  return dialog;
}

async function openConfirmationFromPalette() {
  await clickAndWait($("button.palette-trigger"));
  const palette = $('[role="dialog"][aria-label="Run project action"]');
  await palette.waitForDisplayed();
  const input = $('[aria-label="Search project actions"]');
  await input.setValue("Confirmation lifecycle proof");
  const result = $('//div[contains(@class,"palette-results")]//button[.//strong[normalize-space(.)="Confirmation lifecycle proof"]]');
  await clickAndWait(result);
  const dialog = await confirmationDialog();
  await dialog.waitForDisplayed();
  return dialog;
}

describe("Agent Hotkeys native acceptance", () => {
  it("registers the disposable project and approves the exact manifest hash", async () => {
    try {
      await clickAndWait(navButton("Settings"));
      const displayedDataDirectory = await $(".data-location code").getText();
      assert.equal(
        resolve(displayedDataDirectory).toLowerCase(),
        resolve(context.dataDirectory).toLowerCase(),
        "The real native host must use the isolated acceptance application data.",
      );
      await clickAndWait(navButton("Overview"));
      const add = $('//button[.//span[normalize-space(.)="Add project"]]');
      await clickAndWait(add);
      const modal = $('//section[@role="dialog" and .//h2[normalize-space(.)="Add local project"]]');
      await modal.waitForDisplayed();
      await $("#project-path").setValue(context.fixtureRoot);
      await clickAndWait($('//section[@role="dialog"]//button[contains(normalize-space(.),"Add project")]'));

      const review = $('//section[@role="dialog" and .//h2[normalize-space(.)="Review local action manifest"]]');
      await review.waitForDisplayed();
      const hash = await $('//dt[normalize-space(.)="Current hash"]/following-sibling::dd//code').getText();
      assert.equal(hash.trim().toLowerCase(), context.manifestHash.toLowerCase());
      assert.deepEqual(snapshotCounts(context), {
        directRuns: 0,
        confirmationRuns: 0,
        directArtifactLines: 0,
        confirmationArtifactLines: 0,
      });

      await clickAndWait(buttonContaining("Approve this hash"));
      await review.waitForDisplayed({ reverse: true });
      await $("button.trust-indicator").waitForDisplayed();
      assert.match(await $("button.trust-indicator").getText(), /Manifest approved/i);
      recordJourney(context, "registration_approval", "PASS", { manifestHash: context.manifestHash });
    } catch (error) {
      recordJourney(context, "registration_approval", "FAIL", { error: String(error) });
      throw error;
    }
  });

  it("rebinds the palette and proves real system-global direct/palette shortcuts", async () => {
    const baseline = snapshotCounts(context);
    try {
      await setPaletteShortcut("Ctrl+Alt+H");

      sendShortcut("Ctrl+Alt+9");
      await waitForObserved(() => {
        const after = snapshotCounts(context);
        return after.directRuns === baseline.directRuns + 1 &&
          after.directArtifactLines === baseline.directArtifactLines + 1
          ? after
          : null;
      }, "one direct global-shortcut run and artifact line");

      const afterDirect = snapshotCounts(context);
      assertDelta(baseline, afterDirect, "directRuns", 1);
      assertDelta(baseline, afterDirect, "directArtifactLines", 1);
      const direct = actionRuns(context, "acceptance.direct").at(-1);
      assert.equal(direct?.status, "passed");
      assert.equal(direct?.exit_code, 0);
      recordJourney(context, "direct_global_shortcut", "PASS", { before: baseline, after: afterDirect });

      sendShortcut("Ctrl+Alt+H");
      const palette = $('[role="dialog"][aria-label="Run project action"]');
      await palette.waitForDisplayed();
      recordJourney(context, "palette_global_shortcut", "PASS", {
        shortcut: "Ctrl+Alt+H",
        windowHandle: await browser.getWindowHandle(),
      });
      await closePaletteIfOpen();
    } catch (error) {
      recordJourney(context, "direct_global_shortcut", "FAIL", { error: String(error), observed: snapshotCounts(context) });
      recordJourney(context, "palette_global_shortcut", "FAIL", { error: String(error) });
      throw error;
    }
  });

  it("proves pre-confirm, cancel, and exactly-once Human confirmation", async () => {
    const baseline = snapshotCounts(context);
    try {
      let dialog = await openConfirmationFromActions();
      assert.deepEqual(snapshotCounts(context), baseline);

      await clickAndWait(dialog.$('.//button[contains(normalize-space(.),"Cancel")]'));
      await dialog.waitForDisplayed({ reverse: true });
      assert.deepEqual(snapshotCounts(context), baseline);

      dialog = await openConfirmationFromActions();
      await clickAndWait(dialog.$('.//button[contains(normalize-space(.),"Run confirmed action")]'));

      await waitForObserved(() => {
        const after = snapshotCounts(context);
        return after.confirmationRuns === baseline.confirmationRuns + 1 &&
          after.confirmationArtifactLines === baseline.confirmationArtifactLines + 1
          ? after
          : null;
      }, "one Human confirmation run and artifact line");

      const after = snapshotCounts(context);
      assertDelta(baseline, after, "confirmationRuns", 1);
      assertDelta(baseline, after, "confirmationArtifactLines", 1);
      const latest = actionRuns(context, "acceptance.confirm").at(-1);
      assert.equal(latest?.status, "passed");
      assert.equal(latest?.caller, "human");
      assert.equal(latest?.exit_code, 0);
      recordJourney(context, "confirmation_lifecycle", "PASS", { before: baseline, after });
    } catch (error) {
      recordJourney(context, "confirmation_lifecycle", "FAIL", { error: String(error), observed: snapshotCounts(context) });
      throw error;
    }
  });

  it("invalidates a pending Human request after Agent mode is saved, then accepts a fresh Agent request", async () => {
    const baseline = snapshotCounts(context);
    try {
      await clickAndWait(navButton("Settings"));
      const agentMode = $('//label[contains(@class,"toggle-row")][.//strong[normalize-space(.)="Agent mode"]]//input');
      assert.equal(await agentMode.isSelected(), false);
      await agentMode.click();

      let dialog = await openConfirmationFromPalette();
      assert.deepEqual(snapshotCounts(context), baseline);

      const saved = await browser.execute(() => {
        const button = Array.from(document.querySelectorAll("button"))
          .find((candidate) => candidate.textContent?.includes("Save settings"));
        if (!button) return false;
        button.click();
        return true;
      });
      assert.equal(saved, true);

      await dialog.waitForDisplayed({ reverse: true });
      assert.deepEqual(snapshotCounts(context), baseline);

      dialog = await openConfirmationFromPalette();
      await clickAndWait(dialog.$('.//button[contains(normalize-space(.),"Run confirmed action")]'));

      await waitForObserved(() => {
        const after = snapshotCounts(context);
        return after.confirmationRuns === baseline.confirmationRuns + 1 &&
          after.confirmationArtifactLines === baseline.confirmationArtifactLines + 1
          ? after
          : null;
      }, "one fresh Agent confirmation run and artifact line");

      const after = snapshotCounts(context);
      assertDelta(baseline, after, "confirmationRuns", 1);
      assertDelta(baseline, after, "confirmationArtifactLines", 1);
      const latest = actionRuns(context, "acceptance.confirm").at(-1);
      assert.equal(latest?.status, "passed");
      assert.equal(latest?.caller, "agent");
      assert.equal(latest?.exit_code, 0);
      recordJourney(context, "stale_confirmation", "PASS", { before: baseline, after, staleRequestExecuted: false });
    } catch (error) {
      recordJourney(context, "stale_confirmation", "FAIL", { error: String(error), observed: snapshotCounts(context) });
      throw error;
    }
  });

  it("closes to tray and reopens the same WebDriver window with the real global shortcut", async () => {
    try {
      await closePaletteIfOpen();
      const originalHandle = await browser.getWindowHandle();
      const runsBefore = snapshotCounts(context);

      sendShortcut("Alt+F4", true);
      await new Promise((resolvePromise) => setTimeout(resolvePromise, 500));
      assert.deepEqual(snapshotCounts(context), runsBefore);

      sendShortcut("Ctrl+Alt+H");
      const palette = $('[role="dialog"][aria-label="Run project action"]');
      await palette.waitForDisplayed();
      assert.equal(await browser.getWindowHandle(), originalHandle);
      assert.deepEqual(snapshotCounts(context), runsBefore);
      recordJourney(context, "tray_reopen", "PASS", {
        shortcut: "Ctrl+Alt+H",
        sameWindowHandle: true,
      });
      await closePaletteIfOpen();
    } catch (error) {
      recordJourney(context, "tray_reopen", "FAIL", { error: String(error) });
      throw error;
    }
  });

  it("requests the same production tray Quit path without claiming finalization", async () => {
    const requested = await browser.execute(() => {
      const bridge = window.__AGENT_HOTKEYS_ACCEPTANCE__;
      if (!bridge?.tray) return false;
      window.setTimeout(() => {
        void bridge.tray("quit");
      }, 0);
      return true;
    });
    assert.equal(requested, true);
    recordJourney(context, "graceful_exit", "NOT_RUN", {
      reason: "Production tray Quit handler requested; host-side zero-process/listener finalization is still required before PASS.",
      quitRequested: true,
    });
  });

  after(() => {
    const finalCounts = snapshotCounts(context);
    try {
      assert.deepEqual(finalCounts, {
        directRuns: 1,
        confirmationRuns: 2,
        directArtifactLines: 1,
        confirmationArtifactLines: 2,
      });
      assert.equal(actionRuns(context, "acceptance.direct").length, 1);
      assert.equal(actionRuns(context, "acceptance.confirm").length, 2);
      assert.equal(artifactLineCount(context.artifacts.direct), 1);
      assert.equal(artifactLineCount(context.artifacts.confirm), 2);
    } catch (error) {
      recordJourney(context, "stale_confirmation", "FAIL", {
        error: "Final exactly-once totals failed: " + String(error),
        observed: finalCounts,
      });
      throw error;
    }
  });
});
