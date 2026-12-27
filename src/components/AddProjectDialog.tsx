import { useState } from "react";
import { FolderOpen, Plus } from "lucide-react";
import { Modal } from "./Modal";

interface AddProjectDialogProps {
  open: boolean;
  busy: boolean;
  onClose(): void;
  onChooseFolder(): Promise<string | null>;
  onAdd(path: string, generateIfMissing: boolean): Promise<void>;
}

export function AddProjectDialog({
  open,
  busy,
  onClose,
  onChooseFolder,
  onAdd,
}: AddProjectDialogProps) {
  const [path, setPath] = useState("");
  const [generate, setGenerate] = useState(true);

  const submit = async () => {
    if (!path.trim()) return;
    await onAdd(path.trim(), generate);
    onClose();
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      title="Add local project"
      description="Choose a repository or project folder. Nothing is uploaded."
      initialFocusId="project-path"
      footer={
        <>
          <button className="button button--quiet" type="button" onClick={onClose}>
            Cancel
          </button>
          <button
            className="button button--primary"
            type="button"
            disabled={!path.trim() || busy}
            onClick={() => void submit()}
          >
            <Plus size={15} />
            Add project
          </button>
        </>
      }
    >
      <label className="field">
        <span>Project folder</span>
        <div className="path-picker">
          <input
            id="project-path"
            value={path}
            onChange={(event) => setPath(event.currentTarget.value)}
            placeholder="C:\Samples\Demo\Projects\project"
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                void submit();
              }
            }}
          />
          <button
            className="button button--quiet"
            type="button"
            onClick={() =>
              void onChooseFolder().then((selected) => {
                if (selected) setPath(selected);
              })
            }
          >
            <FolderOpen size={15} />
            Browse
          </button>
        </div>
      </label>
      <label className="check-row">
        <input
          type="checkbox"
          checked={generate}
          onChange={(event) => setGenerate(event.currentTarget.checked)}
        />
        <span>
          <strong>Generate a starter manifest when missing</strong>
          <small>
            Detect Node, Python, Rust, Tauri, or Unity metadata and create a local YAML file for
            review.
          </small>
        </span>
      </label>
      <div className="information-box">
        Agent Hotkeys also attempts to add <code>.agent-hotkeys.local.yaml</code> to the
        repository’s local <code>.git/info/exclude</code> file.
      </div>
    </Modal>
  );
}
