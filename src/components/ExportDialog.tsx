import { useState } from "react";
import {
  X,
  UploadSimple,
  CircleNotch,
  FileText,
  FileCsv,
  CheckCircle,
  FileArrowUp,
} from "@phosphor-icons/react";
import { createPortal } from "react-dom";
import { exportQueryResults } from "@/lib/commands";
import { useStore } from "@/lib/store";
import { toast } from "sonner";
import { Select } from "./Select";

interface ExportDialogProps {
  /** Schema of the source table (when exporting a table). */
  schema?: string;
  /** Source table name (when exporting a table). */
  table?: string;
  /** Explicit SQL to export. Overrides schema/table when provided (e.g. query results). */
  sql?: string;
  /** Display label shown in the dialog header. */
  label?: string;
  onClose: () => void;
}

function qi(s: string) {
  return `"${s.replace(/"/g, '""')}"`;
}

export function ExportDialog({ schema, table, sql: sqlProp, label, onClose }: ExportDialogProps) {
  const connId = useStore((s) => s.activeConnectionId);
  const isSqlite = useStore((s) => s.activeConnection?.db_type === "sqlite");
  const [format, setFormat] = useState<"csv" | "json" | "sql">("csv");
  const [exporting, setExporting] = useState(false);
  const [result, setResult] = useState<string | null>(null);

  // CSV options
  const [delimiter, setDelimiter] = useState(",");
  const [includeHeader, setIncludeHeader] = useState(true);

  // JSON options
  const [prettyPrint, setPrettyPrint] = useState(true);

  const sourceLabel = label ?? (isSqlite ? table : `${schema}.${table}`);

  async function handleExport() {
    if (!connId) return;
    setExporting(true);
    setResult(null);
    try {
      const sql = sqlProp
        ?? `SELECT * FROM ${isSqlite ? qi(table ?? "") : `${qi(schema ?? "")}.${qi(table ?? "")}`}`;
      const exportFormat = format === "sql" ? "sql" : format;
      const res = await exportQueryResults(
        connId,
        sql,
        exportFormat,
        format === "csv" ? delimiter : undefined,
        format === "csv" ? includeHeader : undefined,
      );
      if (res.startsWith("Export cancelled")) {
        setResult(null);
      } else {
        setResult(res);
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      setExporting(false);
    }
  }

  return createPortal(
    <div className="fixed inset-0 z-50 flex items-center justify-center">
      <div className="absolute inset-0 bg-black/60" onClick={onClose} />
      <div className="relative bg-panel border border-line rounded-lg shadow-[0_32px_80px_rgba(0,0,0,0.5)] w-[480px] max-h-[85vh] overflow-auto animate-scale-in">
        {/* Header */}
        <div className="flex items-center justify-between px-5 py-4 border-b border-line-soft">
          <div>
            <h2 className="text-[14px] font-semibold text-text">Export Data</h2>
            <p className="text-small text-text-3 mt-0.5">
              from <span className="text-accent font-medium">{sourceLabel}</span>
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
          {/* Format */}
          <div>
            <label className="label-eyebrow text-text-3 mb-1.5 block">Format</label>
            <div className="grid grid-cols-3 gap-1.5">
              <button
                onClick={() => setFormat("csv")}
                className={`flex items-center justify-center gap-2 h-9 rounded text-tiny tracking-wider uppercase font-semibold transition-all border ${
                  format === "csv"
                    ? "bg-accent-soft text-accent border-accent/30"
                    : "bg-inset text-text-3 border-line-soft hover:border-line-strong hover:text-text"
                }`}
              >
                <FileCsv size={14} weight="duotone" />
                CSV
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
              <button
                onClick={() => setFormat("sql")}
                className={`flex items-center justify-center gap-2 h-9 rounded text-tiny tracking-wider uppercase font-semibold transition-all border ${
                  format === "sql"
                    ? "bg-accent-soft text-accent border-accent/30"
                    : "bg-inset text-text-3 border-line-soft hover:border-line-strong hover:text-text"
                }`}
              >
                <FileArrowUp size={14} weight="duotone" />
                SQL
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
                  onClick={() => setIncludeHeader(!includeHeader)}
                  className={`w-full h-9 rounded text-tiny tracking-wider uppercase font-semibold transition-all border ${
                    includeHeader
                      ? "bg-accent-soft text-accent border-accent/30"
                      : "bg-inset text-text-3 border-line-soft hover:border-line-strong"
                  }`}
                >
                  {includeHeader ? "Include header" : "No header"}
                </button>
              </div>
            </div>
          )}

          {/* JSON options */}
          {format === "json" && (
            <div>
              <label className="label-eyebrow text-text-3 mb-1.5 block">Formatting</label>
              <div className="grid grid-cols-2 gap-1.5">
                <button
                  onClick={() => setPrettyPrint(true)}
                  className={`h-8 rounded text-tiny tracking-wider uppercase font-semibold transition-all border ${
                    prettyPrint
                      ? "bg-accent-soft text-accent border-accent/30"
                      : "bg-inset text-text-3 border-line-soft hover:border-line-strong"
                  }`}
                >
                  Pretty Print
                </button>
                <button
                  onClick={() => setPrettyPrint(false)}
                  className={`h-8 rounded text-tiny tracking-wider uppercase font-semibold transition-all border ${
                    !prettyPrint
                      ? "bg-accent-soft text-accent border-accent/30"
                      : "bg-inset text-text-3 border-line-soft hover:border-line-strong"
                  }`}
                >
                  Compact
                </button>
              </div>
            </div>
          )}

          {/* SQL format note */}
          {format === "sql" && (
            <div className="px-3 py-2 rounded bg-info-soft border border-info/20 text-small text-info">
              Exports as INSERT statements that can be run to recreate the data.
            </div>
          )}

          {/* Result */}
          {result && (
            <div className="flex items-center gap-3 p-3 rounded border border-ok/25 bg-ok-soft animate-fade-in">
              <CheckCircle size={14} weight="fill" className="text-ok shrink-0" />
              <span className="text-small text-ok font-medium">{result}</span>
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
              onClick={handleExport}
              disabled={exporting}
              className="flex items-center gap-2 h-8 px-4 rounded bg-accent text-bg text-tiny font-bold tracking-wider uppercase transition-all disabled:opacity-25 disabled:cursor-not-allowed hover:bg-accent-bright"
            >
              {exporting ? (
                <CircleNotch size={12} className="animate-spin" />
              ) : (
                <UploadSimple size={12} weight="bold" />
              )}
              Export
            </button>
          )}
        </div>
      </div>
    </div>,
    document.body,
  );
}
