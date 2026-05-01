import { useEffect, useMemo, type ReactNode } from "react";
import { X, Copy, ArrowsOutSimple } from "@phosphor-icons/react";
import { toast } from "sonner";

interface CellDetailProps {
  value: string | null;
  column: string;
  typeName: string;
  onClose: () => void;
}

function tryFormatJson(raw: string): { formatted: string; isJson: boolean } {
  try {
    const parsed = JSON.parse(raw);
    return { formatted: JSON.stringify(parsed, null, 2), isJson: true };
  } catch {
    return { formatted: raw, isJson: false };
  }
}

const JSON_TOKEN_RE =
  /("(?:[^"\\]|\\.)*")(\s*:)?|(-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)|(\btrue\b|\bfalse\b)|(\bnull\b)|([[\]{}])|([,:])/g;

function highlightJson(text: string): ReactNode[] {
  const nodes: ReactNode[] = [];
  let last = 0;
  let match: RegExpExecArray | null;

  while ((match = JSON_TOKEN_RE.exec(text)) !== null) {
    if (match.index > last) {
      nodes.push(text.slice(last, match.index));
    }

    const [, str, colon, num, bool, nul, bracket, punct] = match;

    if (str) {
      if (colon) {
        nodes.push(
          <span key={match.index} style={{ color: "var(--color-syntax-key)" }}>
            {str}
          </span>
        );
        nodes.push(
          <span key={`${match.index}c`} style={{ color: "var(--color-syntax-punct)" }}>
            {colon}
          </span>
        );
      } else {
        nodes.push(
          <span key={match.index} style={{ color: "var(--color-syntax-string)" }}>
            {str}
          </span>
        );
      }
    } else if (num) {
      nodes.push(
        <span key={match.index} style={{ color: "var(--color-syntax-number)" }}>
          {num}
        </span>
      );
    } else if (bool) {
      nodes.push(
        <span key={match.index} style={{ color: "var(--color-syntax-bool)" }}>
          {bool}
        </span>
      );
    } else if (nul) {
      nodes.push(
        <span key={match.index} style={{ color: "var(--color-syntax-null)", fontStyle: "italic" }}>
          {nul}
        </span>
      );
    } else if (bracket) {
      nodes.push(
        <span key={match.index} style={{ color: "var(--color-syntax-bracket)" }}>
          {bracket}
        </span>
      );
    } else if (punct) {
      nodes.push(
        <span key={match.index} style={{ color: "var(--color-syntax-punct)" }}>
          {punct}
        </span>
      );
    }

    last = match.index + match[0].length;
  }

  if (last < text.length) {
    nodes.push(text.slice(last));
  }

  return nodes;
}

export function CellDetail({ value, column, typeName, onClose }: CellDetailProps) {
  const isNull = value === null;
  const display = useMemo(() => {
    if (isNull) return { formatted: "NULL", isJson: false };
    return tryFormatJson(value);
  }, [value, isNull]);

  const lines = display.formatted.split("\n");

  const highlightedLines = useMemo(() => {
    if (!display.isJson) return null;
    return lines.map((line) => highlightJson(line));
  }, [display, lines]);

  useEffect(() => {
    function handleKey(e: KeyboardEvent) {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    }
    window.addEventListener("keydown", handleKey, true);
    return () => window.removeEventListener("keydown", handleKey, true);
  }, [onClose]);

  function copy() {
    navigator.clipboard.writeText(value ?? "NULL");
    toast.success("Copied to clipboard");
  }

  return (
    <div className="h-full flex flex-col bg-inset border-t border-line animate-fade-in">
      {/* Header */}
      <div className="shrink-0 flex items-center gap-3 px-4 h-9 border-b border-line-soft bg-panel">
        <ArrowsOutSimple size={11} className="text-text-4 shrink-0" />
        <span className="font-semibold text-[12px] text-text truncate">
          {column}
        </span>
        <span className="font-mono text-[10px] text-text-3 lowercase shrink-0">
          {typeName}
        </span>
        {display.isJson && (
          <span className="text-[9px] tracking-wider uppercase text-info px-2 py-px rounded bg-info-soft border border-info/20 shrink-0">
            JSON
          </span>
        )}
        {isNull && (
          <span className="text-[9px] tracking-wider uppercase text-text-4 px-2 py-px rounded bg-panel-2 border border-line-soft shrink-0">
            NULL
          </span>
        )}

        <div className="ml-auto flex items-center gap-1.5 shrink-0">
          <span className="text-[10px] text-text-4 tabular tracking-wider mr-2">
            {lines.length === 1 ? `${value?.length ?? 4} chars` : `${lines.length} lines`}
          </span>
          <button
            onClick={copy}
            className="flex items-center gap-1.5 h-6 px-2.5 rounded text-text-3 hover:text-text hover:bg-hover transition-colors text-[10px] tracking-wider uppercase"
          >
            <Copy size={11} /> Copy
          </button>
          <button
            onClick={onClose}
            className="p-1 rounded text-text-3 hover:text-text hover:bg-hover transition-colors"
            title="Close (Esc)"
          >
            <X size={12} weight="bold" />
          </button>
        </div>
      </div>

      {/* Content */}
      <div className="flex-1 overflow-auto min-h-0">
        <div
          className="grid min-h-full"
          style={{
            gridTemplateColumns: "auto 1fr",
            gridTemplateRows: `repeat(${lines.length}, auto) 1fr`,
          }}
        >
          {lines.map((line, i) => (
            <div key={i} className="contents">
              <div className="sticky left-0 bg-inset border-r border-line-soft select-none z-[1] px-3 text-right font-mono text-[11px] text-text-4 tabular leading-[1.7] whitespace-nowrap">
                {i + 1}
              </div>
              <div
                className={`selectable px-4 font-mono text-[12px] leading-[1.7] whitespace-pre-wrap break-all ${
                  isNull ? "text-text-4 italic" : "text-text"
                }`}
              >
                {highlightedLines ? highlightedLines[i] : line}
                {line === "" && "\u00a0"}
              </div>
            </div>
          ))}
          <div className="sticky left-0 bg-inset border-r border-line-soft" />
          <div />
        </div>
      </div>
    </div>
  );
}
