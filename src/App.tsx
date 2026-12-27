import { useCallback, useEffect, useRef, useState } from "react";
import type { ActionSummary, AppView, RunRecord, RunRequest } from "./types";
import { useAgentHotkeys } from "./hooks/useAgentHotkeys";
import { useDesktopShortcuts } from "./hooks/useDesktopShortcuts";
import { isTauriRuntime } from "./lib/runtime";
import { createShortcutCapture } from "./lib/shortcutRecording";
import { captureRunRequest, createConfirmationConsumer, isRunContextCurrent } from "./lib/invocationContext";
import { Sidebar } from "./components/Sidebar";
import { TopBar } from "./components/TopBar";
import { OverviewView } from "./components/OverviewView";
import { ActionsView } from "./components/ActionsView";
import { RunsView } from "./components/RunsView";
import { ServicesView } from "./components/ServicesView";
import { SettingsView } from "./components/SettingsView";
import { CommandPalette } from "./components/CommandPalette";
import { AddProjectDialog } from "./components/AddProjectDialog";
import { TrustReviewDialog } from "./components/TrustReviewDialog";
import { ConfirmActionDialog } from "./components/ConfirmActionDialog";
import { ErrorToast } from "./components/ErrorToast";
import { LoadingScreen } from "./components/LoadingScreen";
import { NativeAcceptanceBridge } from "./components/NativeAcceptanceBridge";

export default function App() {
  const controller = useAgentHotkeys();
  const [view, setView] = useState<AppView>("overview");
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [addProjectOpen, setAddProjectOpen] = useState(false);
  const [trustReviewOpen, setTrustReviewOpen] = useState(false);
  const [pendingAction, setPendingAction] = useState<{
    action: ActionSummary;
    request: RunRequest;
  } | null>(null);
  const confirmationInFlight = useRef(false);
  const [consumeConfirmation] = useState(createConfirmationConsumer);
  const [shortcutCapture] = useState(createShortcutCapture);
  const refresh = controller.refresh;

  const openTrustReview = useCallback(async () => {
    setPendingAction(null);
    await refresh();
    setTrustReviewOpen(true);
  }, [refresh]);

  const requestRun = useCallback(
    async (action: ActionSummary): Promise<RunRecord | null> => {
      try {
        const request = captureRunRequest(action, controller.snapshot, controller.inspection);
        setPendingAction(null);
        if (action.confirmation_required) {
          setPaletteOpen(false);
          setPendingAction({ action, request });
          return null;
        }
        return await controller.runAction(request);
      } catch (cause) {
        controller.reportError(cause instanceof Error ? cause.message : String(cause));
        return null;
      }
    },
    [controller],
  );

  const runFromShortcut = useCallback(
    async (action: ActionSummary) => {
      setPaletteOpen(false);
      const run = await requestRun(action);
      if (run) {
        setView("runs");
      }
    },
    [requestRun],
  );

  const runConfirmed = useCallback(
    async (action: ActionSummary) => {
      if (!pendingAction || pendingAction.action.id !== action.id || confirmationInFlight.current) return;
      const request = consumeConfirmation(pendingAction.request);
      if (!request) return;
      confirmationInFlight.current = true;
      setPendingAction(null);
      try {
        // The captured project, hash, and caller are never replaced by current UI selection.
        await controller.runAction(request);
        setView("runs");
      } catch {
        // A rejected/failed request must be requested and reviewed again, not silently retargeted.
      } finally {
        confirmationInFlight.current = false;
      }
    },
    [consumeConfirmation, controller, pendingAction],
  );

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let disposed = false;
    let cleanup: (() => void) | undefined;
    void import("@tauri-apps/api/event").then(async ({ listen }) => {
      const unlisten = await listen("agent-hotkeys://open-palette", () => setPaletteOpen(true));
      if (disposed) unlisten();
      else cleanup = unlisten;
    }).catch(console.error);
    return () => {
      disposed = true;
      cleanup?.();
    };
  }, []);

  useDesktopShortcuts({
    settings: controller.snapshot.settings,
    recentRuns: controller.snapshot.recent_runs,
    project: controller.selectedProject,
    actions: controller.actions,
    onOpenPalette: () => setPaletteOpen(true),
    onCancelRun: (runId) => {
      void controller.cancelRun(runId);
    },
    onTogglePause: (paused) => {
      void controller.setPaused(paused);
    },
    onRunAction: runFromShortcut,
    onShortcutError: controller.reportError,
    captureShortcut: shortcutCapture.dispatch,
  });

  if (controller.loading) {
    return <LoadingScreen />;
  }

  const visiblePending = pendingAction && isRunContextCurrent(
    pendingAction.request, controller.snapshot, controller.inspection,
  ) ? pendingAction.action : null;
  if (pendingAction && !visiblePending) {
    // Once invalidated, a confirmation cannot reappear if old trust or selection returns.
    setPendingAction(null);
  }

  const viewContent = (() => {
    switch (view) {
      case "overview":
        return (
          <OverviewView
            project={controller.selectedProject}
            inspection={controller.inspection}
            runs={controller.snapshot.recent_runs}
            services={controller.snapshot.services}
            onViewChange={setView}
            onRun={(action) => void requestRun(action)}
            onReviewManifest={() => void openTrustReview()}
            onAddProject={() => setAddProjectOpen(true)}
          />
        );
      case "actions":
        return (
          <ActionsView
            project={controller.selectedProject}
            inspection={controller.inspection}
            agentMode={controller.snapshot.settings.agent_mode}
            busy={controller.busy}
            onRun={(action) => void requestRun(action)}
            onReviewManifest={() => void openTrustReview()}
            onAddProject={() => setAddProjectOpen(true)}
          />
        );
      case "runs":
        return (
          <RunsView
            project={controller.selectedProject}
            runs={controller.snapshot.recent_runs}
            selectedRun={controller.selectedRun}
            busy={controller.busy}
            onSelectRun={controller.selectRun}
            onCancelRun={(runId) => void controller.cancelRun(runId)}
            onClearHistory={() => void controller.clearRunHistory()}
          />
        );
      case "services":
        return (
          <ServicesView
            project={controller.selectedProject}
            services={controller.snapshot.services}
            busy={controller.busy}
            onStop={(serviceKey) => void controller.stopService(serviceKey)}
          />
        );
      case "settings":
        return (
          <SettingsView
            key={JSON.stringify(controller.snapshot.settings)}
            settings={controller.snapshot.settings}
            dataDirectory={controller.snapshot.data_directory}
            beginShortcutCapture={shortcutCapture.begin}
            busy={controller.busy}
            onSave={(settings) => {
              setPendingAction(null);
              void controller.updateSettings(settings);
            }}
            onClearHistory={() => void controller.clearRunHistory()}
          />
        );
    }
  })();

  return (
    <div className={`app app--${controller.snapshot.settings.theme}`}>
      {import.meta.env.VITE_AGENT_HOTKEYS_ACCEPTANCE === "1" ? <NativeAcceptanceBridge /> : null}
      <Sidebar
        projects={controller.snapshot.projects}
        selectedProjectId={controller.snapshot.selected_project_id}
        view={view}
        onViewChange={setView}
        onProjectSelect={(projectId) => {
          setPendingAction(null);
          void controller.selectProject(projectId);
          setView("overview");
        }}
        onProjectPin={(projectId, pinned) => void controller.pinProject(projectId, pinned)}
        onAddProject={() => setAddProjectOpen(true)}
      />

      <div className="workspace">
        <TopBar
          project={controller.selectedProject}
          settings={controller.snapshot.settings}
          runtime={controller.snapshot.runtime}
          busy={controller.busy}
          onOpenPalette={() => setPaletteOpen(true)}
          onSetPaused={(paused) => void controller.setPaused(paused)}
          onReviewManifest={() => void openTrustReview()}
        />
        {viewContent}
      </div>

      {paletteOpen ? (
        <CommandPalette
          open
          project={controller.selectedProject}
          actions={controller.actions}
          settings={controller.snapshot.settings}
          runs={controller.snapshot.recent_runs}
          onClose={() => setPaletteOpen(false)}
          onRun={requestRun}
          onCancel={controller.cancelRun}
          onReviewManifest={() => {
            setPaletteOpen(false);
            void openTrustReview();
          }}
        />
      ) : null}

      {addProjectOpen ? (
        <AddProjectDialog
          open
          busy={controller.busy}
          onClose={() => setAddProjectOpen(false)}
          onChooseFolder={controller.chooseProjectFolder}
          onAdd={async (path, generateIfMissing) => {
            await controller.addProject(path, generateIfMissing);
            setView("overview");
            await openTrustReview();
          }}
        />
      ) : null}

      <TrustReviewDialog
        open={trustReviewOpen}
        inspection={controller.inspection}
        busy={controller.busy}
        onClose={() => setTrustReviewOpen(false)}
        onApprove={controller.approveManifest}
        onReveal={controller.revealPath}
      />

      <ConfirmActionDialog
        action={visiblePending}
        busy={controller.busy}
        onClose={() => setPendingAction(null)}
        onConfirm={runConfirmed}
      />

      <ErrorToast message={controller.error} onClose={controller.clearError} />

      {controller.busy ? <div className="global-busy" aria-label="Working" /> : null}
    </div>
  );
}
