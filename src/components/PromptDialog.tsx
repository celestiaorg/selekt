import { useState } from "react";

export function PromptDialog({
  title,
  placeholder,
  initial,
  submitLabel,
  onDone,
}: {
  title: string;
  placeholder: string;
  initial: string;
  submitLabel: string;
  onDone: (v: string | null) => void;
}) {
  const [value, setValue] = useState(initial);
  const submit = () => (value.trim() ? onDone(value.trim()) : undefined);
  return (
    <div className="fixed inset-0 z-[9999] flex items-center justify-center">
      <div className="absolute inset-0 bg-bg/70 backdrop-blur-sm" onClick={() => onDone(null)} />
      <form
        className="relative w-full max-w-[420px] rounded-lg border border-line bg-panel shadow-[0_24px_72px_rgba(0,0,0,0.55)] p-5 space-y-3 animate-scale-in"
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        <label className="block text-body-lg font-semibold text-text">
          {title}
          <input
            autoFocus
            value={value}
            onChange={(e) => setValue(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && onDone(null)}
            placeholder={placeholder}
            spellCheck={false}
            className="mt-2 w-full h-9 px-3 rounded border border-line-soft bg-inset text-body-lg font-normal text-text placeholder:text-text-4 focus:border-accent outline-none"
          />
        </label>
        <div className="flex justify-end gap-2">
          <button
            type="button"
            onClick={() => onDone(null)}
            className="h-8 px-3 rounded text-body text-text-3 hover:text-text hover:bg-hover"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={!value.trim()}
            className="h-8 px-4 rounded bg-accent text-bg text-body font-semibold disabled:opacity-30"
          >
            {submitLabel}
          </button>
        </div>
      </form>
    </div>
  );
}
