import { Check, Copy, FileKey2, ShieldAlert, ShieldCheck } from "lucide-react";
import type { ManifestInspection } from "../types";
import { Modal } from "./Modal";

interface TrustReviewDialogProps {
  open: boolean;
  inspection: ManifestInspection | null;
  busy: boolean;
  onClose(): void;
  onApprove(projectId: string, hash: string): Promise<void>;
  onReveal(path: string): Promise<void>;
}

export function TrustReviewDialog({
  open,
  inspection,
  busy,
  onClose,
  onApprove,
  onReveal,
}: TrustReviewDialogProps) {
  const approve = async () => {
    if (!inspection) return;
    await onApprove(inspection.project.id, inspection.manifest_hash);
    onClose();
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      title="Review local action manifest"
      description="Approval is tied to the exact SHA-256 hash shown below."
      size="large"
      footer={
        <>
          <button
            className="button button--quiet"
            type="button"
            disabled={!inspection}
            onClick={() => inspection && void onReveal(inspection.manifest_path)}
          >
            <FileKey2 size={15} />
            Reveal file
          </button>
          <span className="modal__footer-spacer" />
          <button className="button button--quiet" type="button" onClick={onClose}>
            Close
          </button>
          <button
            className="button button--primary"
            type="button"
            disabled={!inspection || inspection.trusted || busy}
            onClick={() => void approve()}
          >
            <Check size={15} />
            Approve this hash
          </button>
        </>
      }
    >
      {inspection ? (
        <div className="trust-review">
          <div className={`trust-summary${inspection.trusted ? " is-trusted" : ""}`}>
            {inspection.trusted ? <ShieldCheck size={20} /> : <ShieldAlert size={20} />}
            <div>
              <strong>
                {inspection.trusted ? "Current manifest is approved" : "Execution is blocked"}
              </strong>
              <p>
                {inspection.trusted
                  ? "The stored approval matches the current local file."
                  : "Review every action and direct shortcut before granting local execution access."}
              </p>
            </div>
          </div>

          <dl className="trust-facts">
            <div>
              <dt>Project</dt>
              <dd>{inspection.project.title}</dd>
            </div>
            <div>
              <dt>Action count</dt>
              <dd>{inspection.actions.length}</dd>
            </div>
            <div>
              <dt>Direct hotkeys</dt>
              <dd>{inspection.actions.filter((action) => action.shortcut).length}</dd>
            </div>
            <div>
              <dt>Agent-safe actions</dt>
              <dd>{inspection.actions.filter((action) => action.agent_safe).length}</dd>
            </div>
            <div className="trust-facts__wide">
              <dt>Manifest path</dt>
              <dd>{inspection.manifest_path}</dd>
            </div>
            <div className="trust-facts__wide">
              <dt>Current hash</dt>
              <dd>
                <code>{inspection.manifest_hash}</code>
                <button
                  type="button"
                  className="icon-button icon-button--small"
                  onClick={() => void navigator.clipboard.writeText(inspection.manifest_hash)}
                  aria-label="Copy manifest hash"
                >
                  <Copy size={13} />
                </button>
              </dd>
            </div>
            <div className="trust-facts__wide">
              <dt>Approved hash</dt>
              <dd>
                <code>{inspection.approved_hash ?? "No approval stored"}</code>
              </dd>
            </div>
          </dl>

          {inspection.warnings.length ? (
            <ul className="manifest-warnings">
              {inspection.warnings.map((warning) => (
                <li key={warning}>{warning}</li>
              ))}
            </ul>
          ) : null}

          <div className="manifest-code">
            <header>
              <span>.agent-hotkeys.local.yaml</span>
              <small>Local and ignored</small>
            </header>
            <pre>{inspection.raw_yaml}</pre>
          </div>
        </div>
      ) : (
        <div className="inline-empty">No readable manifest is available for review.</div>
      )}
    </Modal>
  );
}
