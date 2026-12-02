import { useState } from "react";
import { X, DownloadSimple, CircleNotch, FileText, FileCsv, CheckCircle, WarningCircle } from "@phosphor-icons/react";
import { createPortal } from "react-dom";
import { open } from "@tauri-apps/plugin-dialog";
import { importData } from "@/lib/commands";
import { useStore } from "@/lib/store";
import { toast } from "sonner";
import { Select } from "./Select";
import type { ImportResult } from "@/lib/types";

interface ImportDialogProps {
  schema: string;
  table: string;
  onClose: () => void;
  onComplete: () => void;
}

export function ImportDialog({ schema, table, onClose, onComplete }: ImportDialogProps) {
  const connId = useStore((s) => s.activeConnectionId);
  const [filePath, setFilePath] = useState("");
  const [format, setFormat] = useState<"csv" | "json">("csv");
  const [hasHeader, setHasHeader] = useState(true);
  const [delimiter, setDelimiter] = useState(",");
  const [onConflict, setOnConflict] = useState<"error" | "skip">("error");
  const [importing, setImporting] = useState(false);
  const [result, setResult] = useState<ImportResult | null>(null);

  async function handleBrowse() {
    const selected = await open({
      title: "Select file to import",
      filters: [
        { name: "Data Files", extensions: ["csv", "json", "tsv", "txt"] },
        { name: "CSV", extensions: ["csv", "tsv", "txt"] },
        { name: "JSON", extensions: ["json"] },
        { name: "All Files", extensions: ["*"] },
      ],
    });
    if (selected && typeof selected === "string") {
      setFilePath(selected);
      if (selected.endsWith(".json")) setFormat("json");
      else setFormat("csv");
    }
  }

  async function handleImport() {
    if (!connId || !filePath) return;
    setImporting(true);
    setResult(null);
    try {
      const res = await importData(connId, {
        schema,
        table,
        file_path: filePath,
        format,
        has_header: hasHeader,
        delimiter: format === "csv" ? delimiter : undefined,
        on_conflict: onConflict,
      });
      setResult(res);
      if (res.rows_imported > 0) {
        toast.success(`Imported ${res.rows_imported} rows into ${table}`);
        onComplete();
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      setImporting(false);
    }
  }

  return createPortal(
    <div className="fixed inset-0 z-50 flex items-center justify-center">
      <div className="absolute inset-0 bg-black/60" onClick={onClose} />
      <div className="relative bg-panel border border-line rounded-lg shadow-[0_32px_80px_rgba(0,0,0,0.5)] w-[480px] max-h-[85vh] overflow-auto animate-scale-in">
        {/* Header */}
        <div className="flex items-center justify-between px-5 py-4 border-b border-line-soft">
          <div>
            <h2 className="text-[14px] font-semibold text-text">Import Data</h2>
            <p className="text-small text-text-3 mt-0.5">
              into{" "}
              <span className="text-accent font-medium">
                {schema}.{table}
              </span>
            </p>
          </div>
          <button
            onClick={onClose}
            className="p-1.5 rounded text-text-3 hover:text-text hover:bg-hover transition-colors"
          >
            <X size={14} weight="bold" />
          </button>
        </div>

        {/* Body */}
        <div className="px-5 py-4 space-y-4">
          {/* File selection */}
          <div>
            <label className="label-eyebrow text-text-3 mb-1.5 block">File</label>
            <div className="flex gap-2">
              <input
                value={filePath}
                onChange={(e) => setFilePath(e.target.value)}
                placeholder="Select a file..."
                className="flex-1 h-9 px-3 rounded bg-inset border border-line-soft font-mono text-body text-text placeholder:text-text-4 focus:border-accent transition-colors"
              />
              <button
                onClick={handleBrowse}
                className="shrink-0 flex items-center gap-1.5 h-9 px-3 rounded border border-line-soft bg-panel hover:bg-hover hover:border-line-strong text-text-2 hover:text-text text-tiny tracking-wider uppercase font-semibold transition-all"
              >
                Browse
              </button>
            </div>
          </div>

          {/* Format */}
          <div>
            <label className="label-eyebrow text-text-3 mb-1.5 block">Format</label>
            <div className="grid grid-cols-2 gap-1.5">
              <button
                onClick={() => setFormat("csv")}
                className={`flex items-center justify-center gap-2 h-9 rounded text-tiny tracking-wider uppercase font-semibold transition-all border ${
                  format === "csv"
                    ? "bg-accent-soft text-accent border-accent/30"
                    : "bg-inset text-text-3 border-line-soft hover:border-line-strong hover:text-text"
                }`}
              >
                <FileCsv size={14} weight="duotone" />
                CSV / TSV
              </button>
              <button
                onClick={() => setFormat("json")}
                className={`flex items-center justify-center gap-2 h-9 rounded text-tiny tracking-wider uppercase font-semibold transition-all border ${
                  format === "json"
                    ? "bg-accent-soft text-accent border-accent/30"
                    : "bg-inset text-text-3 border-line-soft hover:border-line-strong hover:text-text"
                }`}
              >
                <FileText size={14} weight="duotone" />
                JSON
              </button>
            </div>
          </div>

          {/* CSV options */}
          {format === "csv" && (
            <div className="grid grid-cols-2 gap-3">
              <div>
                <label className="label-eyebrow text-text-3 mb-1.5 block">Delimiter</label>
                <Select
                  value={delimiter}
                  onChange={setDelimiter}
                  options={[
                    { value: ",", label: "Comma (,)" },
                    { value: "\t", label: "Tab (\\t)" },
                    { value: ";", label: "Semicolon (;)" },
                    { value: "|", label: "Pipe (|)" },
                  ]}
                  className="w-full h-9 px-3 rounded bg-inset border border-line-soft text-body text-text focus:border-accent transition-colors"
                />
              </div>
              <div>
                <label className="label-eyebrow text-text-3 mb-1.5 block">Header Row</label>
                <button
                  onClick={() => setHasHeader(!hasHeader)}
                  className={`w-full h-9 rounded text-tiny tracking-wider uppercase font-semibold transition-all border ${
                    hasHeader
                      ? "bg-accent-soft text-accent border-accent/30"
                      : "bg-inset text-text-3 border-line-soft hover:border-line-strong"
                  }`}
                >
                  {hasHeader ? "First row is header" : "No header row"}
                </button>
              </div>
            </div>
          )}

          {/* Conflict handling */}
          <div>
            <label className="label-eyebrow text-text-3 mb-1.5 block">On Conflict</label>
            <div className="grid grid-cols-2 gap-1.5">
              <button
                onClick={() => setOnConflict("error")}
                className={`h-8 rounded text-tiny tracking-wider uppercase font-semibold transition-all border ${
                  onConflict === "error"
                    ? "bg-accent-soft text-accent border-accent/30"
                    : "bg-inset text-text-3 border-line-soft hover:border-line-strong"
                }`}
              >
                Raise Error
              </button>
              <button
                onClick={() => setOnConflict("skip")}
                className={`h-8 rounded text-tiny tracking-wider uppercase font-semibold transition-all border ${
                  onConflict === "skip"
                    ? "bg-accent-soft text-accent border-accent/30"
                    : "bg-inset text-text-3 border-line-soft hover:border-line-strong"
                }`}
              >
                Skip Duplicates
              </button>
            </div>
          </div>

          {/* Result */}
          {result && (
            <div
              className={`flex items-start gap-3 p-3 rounded border animate-fade-in ${
                result.errors.length > 0 ? "border-warning/25 bg-warning/5" : "border-ok/25 bg-ok-soft"
              }`}
            >
              {result.errors.length > 0 ? (
                <WarningCircle size={14} weight="fill" className="text-warning shrink-0 mt-0.5" />
              ) : (
                <CheckCircle size={14} weight="fill" className="text-ok shrink-0 mt-0.5" />
              )}
              <div className="min-w-0 text-small">
                <div className="font-semibold text-text mb-1">
                  {result.rows_imported} rows imported
                  {result.rows_skipped > 0 && `, ${result.rows_skipped} skipped`}
                </div>
                {result.errors.length > 0 && (
                  <div className="text-text-3 space-y-0.5 font-mono">
                    {result.errors.slice(0, 5).map((e, i) => (
                      <div key={i} className="truncate">
                        {e}
                      </div>
                    ))}
                    {result.errors.length > 5 && (
                      <div className="text-text-4">...and {result.errors.length - 5} more</div>
                    )}
                  </div>
                )}
              </div>
            </div>
          )}
        </div>

        {/* Footer */}
        <div className="flex justify-end gap-2 px-5 py-3 border-t border-line-soft">
          <button
            onClick={onClose}
            className="h-8 px-4 rounded border border-line-soft bg-panel hover:bg-hover text-text-2 text-tiny tracking-wider uppercase font-semibold transition-all"
          >
            {result ? "Close" : "Cancel"}
          </button>
          {!result && (
            <button
              onClick={handleImport}
              disabled={importing || !filePath}
              className="flex items-center gap-2 h-8 px-4 rounded bg-accent text-bg text-tiny font-bold tracking-wider uppercase transition-all disabled:opacity-25 disabled:cursor-not-allowed hover:bg-accent-bright"
            >
              {importing ? (
                <CircleNotch size={12} className="animate-spin" />
              ) : (
                <DownloadSimple size={12} weight="bold" />
              )}
              Import
            </button>
          )}
        </div>
      </div>
    </div>,
    document.body,
  );
}
