import { AlertCircle, X } from "lucide-react";

export function ErrorToast({ message, onClose }: { message: string | null; onClose(): void }) {
  if (!message) return null;
  return (
    <div className="error-toast" role="alert">
      <AlertCircle size={18} />
      <span>{message}</span>
      <button type="button" onClick={onClose} aria-label="Dismiss error">
        <X size={16} />
      </button>
    </div>
  );
}
