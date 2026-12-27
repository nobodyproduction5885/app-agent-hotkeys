import { useEffect, type PropsWithChildren, type ReactNode } from "react";
import { X } from "lucide-react";

interface ModalProps extends PropsWithChildren {
  title: string;
  description?: string;
  open: boolean;
  onClose(): void;
  footer?: ReactNode;
  size?: "small" | "medium" | "large";
  initialFocusId?: string;
}

export function Modal({
  title,
  description,
  open,
  onClose,
  footer,
  size = "medium",
  initialFocusId,
  children,
}: ModalProps) {
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    const timeout = window.setTimeout(() => {
      if (initialFocusId) {
        document.getElementById(initialFocusId)?.focus();
      }
    }, 10);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.clearTimeout(timeout);
    };
  }, [initialFocusId, onClose, open]);

  if (!open) return null;

  return (
    <div className="modal-backdrop" role="presentation" onMouseDown={onClose}>
      <section
        className={`modal modal--${size}`}
        role="dialog"
        aria-modal="true"
        aria-labelledby="modal-title"
        onMouseDown={(event) => event.stopPropagation()}
      >
        <header className="modal__header">
          <div>
            <h2 id="modal-title">{title}</h2>
            {description ? <p>{description}</p> : null}
          </div>
          <button className="icon-button" type="button" onClick={onClose} aria-label="Close">
            <X size={18} />
          </button>
        </header>
        <div className="modal__body">{children}</div>
        {footer ? <footer className="modal__footer">{footer}</footer> : null}
      </section>
    </div>
  );
}
