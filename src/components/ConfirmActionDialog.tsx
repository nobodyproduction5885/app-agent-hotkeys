import { AlertTriangle, Bot, Play, Terminal, UserRound } from "lucide-react";
import type { ActionSummary } from "../types";
import { Modal } from "./Modal";

interface ConfirmActionDialogProps {
  action: ActionSummary | null;
  busy: boolean;
  onClose(): void;
  onConfirm(action: ActionSummary): Promise<void>;
}

export function ConfirmActionDialog({
  action,
  busy,
  onClose,
  onConfirm,
}: ConfirmActionDialogProps) {
  return (
    <Modal
      open={Boolean(action)}
      onClose={onClose}
      title="Confirm local action"
      description="This action was deliberately marked as requiring human confirmation."
      size="small"
      footer={
        <>
          <button className="button button--quiet" type="button" onClick={onClose}>
            Cancel
          </button>
          <button
            className="button button--danger"
            type="button"
            disabled={!action || busy}
            onClick={() => action && void onConfirm(action)}
          >
            <Play size={15} fill="currentColor" />
            Run confirmed action
          </button>
        </>
      }
    >
      {action ? (
        <div className="confirmation">
          <div className="confirmation__warning">
            <AlertTriangle size={20} />
            Review the exact approved invocation before continuing.
          </div>
          <div className="confirmation__identity">
            <strong>{action.title}</strong>
            <code>{action.id}</code>
          </div>
          <div className="confirmation__command">
            <Terminal size={15} />
            <code>
              {action.action_type === "command"
                ? `${action.program ?? ""} ${action.args.join(" ")}`
                : action.action_type === "open"
                  ? action.target
                  : action.steps.join(" → ")}
            </code>
          </div>
          <div className="confirmation__policy">
            {action.agent_safe ? <Bot size={14} /> : <UserRound size={14} />}
            {action.agent_safe ? "Available to agent callers" : "Human-only action"}
          </div>
        </div>
      ) : null}
    </Modal>
  );
}
