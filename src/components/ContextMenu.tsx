import { useEffect } from "react";
import { createPortal } from "react-dom";

export interface ContextMenuProps {
  x: number;
  y: number;
  onClose: () => void;
  children: React.ReactNode;
}

export function ContextMenu({ x, y, onClose, children }: ContextMenuProps) {
  useEffect(() => {
    const raf = requestAnimationFrame(() => {
      window.addEventListener("mousedown", onClose);
      window.addEventListener("contextmenu", onClose);
    });
    return () => {
      cancelAnimationFrame(raf);
      window.removeEventListener("mousedown", onClose);
      window.removeEventListener("contextmenu", onClose);
    };
  }, [onClose]);

  return createPortal(
    <div
      className="fixed z-[9999] min-w-[200px] rounded border border-line bg-panel-2 shadow-[0_18px_44px_rgba(0,0,0,0.45)] overflow-hidden animate-scale-in py-1"
      style={{ left: x, top: y }}
      onMouseDown={(e) => e.stopPropagation()}
    >
      {children}
    </div>,
    document.body,
  );
}

export function CtxItem({
  children,
  onClick,
  icon,
  danger,
  accent,
}: {
  children: React.ReactNode;
  onClick: () => void;
  icon?: React.ReactNode;
  danger?: boolean;
  accent?: boolean;
}) {
  return (
    <button
      onClick={onClick}
      className={`w-full flex items-center gap-2.5 text-left px-3 h-8 text-[12.5px] hover:bg-hover transition-colors ${
        danger ? "text-bad" : accent ? "text-info" : "text-text"
      }`}
    >
      {icon && (
        <span className={danger ? "text-bad" : accent ? "text-info" : "text-text-3"}>
          {icon}
        </span>
      )}
      {children}
    </button>
  );
}

export function CtxSeparator() {
  return <div className="h-px bg-line-soft my-1" />;
}
