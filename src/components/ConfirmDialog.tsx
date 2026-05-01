import { useState, useEffect } from "react";
import { createPortal } from "react-dom";
import { Warning } from "@phosphor-icons/react";

export interface ConfirmDialogProps {
  title: string;
  message: string;
  confirmLabel: string;
  onConfirm: (cascade: boolean) => void;
  onCancel: () => void;
  showCascade?: boolean;
  items?: string[];
}

export function ConfirmDialog({
  title,
  message,
  confirmLabel,
  onConfirm,
  onCancel,
  showCascade,
  items,
}: ConfirmDialogProps) {
  const [cascade, setCascade] = useState(false);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onCancel();
    }
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [onCancel]);

  return createPortal(
    <div className="fixed inset-0 z-[9999] flex items-center justify-center">
      <div
        className="absolute inset-0 bg-bg/70 backdrop-blur-sm"
        onClick={onCancel}
      />
      <div className="relative w-full max-w-[380px] rounded-lg border border-line bg-panel shadow-[0_24px_72px_rgba(0,0,0,0.55)] overflow-hidden animate-scale-in">
        <div className="px-5 pt-5 pb-4 space-y-3">
          <div className="flex items-start gap-3">
            <div className="shrink-0 mt-0.5 w-8 h-8 rounded-full bg-bad/10 flex items-center justify-center">
              <Warning size={16} weight="bold" className="text-bad" />
            </div>
            <div className="min-w-0">
              <h3 className="text-[13px] font-semibold text-text">{title}</h3>
              <p className="mt-1 text-[12px] text-text-3 leading-relaxed">{message}</p>
              {items && items.length > 0 && (
                <ul className="mt-2 max-h-32 overflow-auto space-y-0.5">
                  {items.map((item) => (
                    <li key={item} className="text-[11.5px] font-mono text-text-2 truncate">
                      {item}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </div>

          {showCascade && (
            <label className="flex items-center gap-2.5 pl-11 cursor-pointer group">
              <input
                type="checkbox"
                checked={cascade}
                onChange={(e) => setCascade(e.target.checked)}
                className="accent-bad w-3.5 h-3.5 rounded cursor-pointer"
              />
              <span className="text-[12px] text-text-3 group-hover:text-text transition-colors select-none">
                CASCADE — also drop dependent objects
              </span>
            </label>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 px-5 py-3 border-t border-line-soft bg-inset">
          <button
            onClick={onCancel}
            className="h-7 px-3.5 rounded text-[12px] font-medium text-text-3 hover:text-text hover:bg-hover border border-line transition-colors"
          >
            Cancel
          </button>
          <button
            onClick={() => onConfirm(cascade)}
            className="h-7 px-3.5 rounded text-[12px] font-medium text-white bg-bad hover:bg-bad/80 transition-colors"
          >
            {confirmLabel}
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}
