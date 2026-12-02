import { completionStatus } from "@codemirror/autocomplete";
import { type Extension, Prec, StateEffect, StateField } from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  keymap,
  ViewPlugin,
  type ViewUpdate,
  WidgetType,
} from "@codemirror/view";
import { completionState, inputState } from "./state";

export type GhostFetch = (prefix: string, suffix: string) => Promise<string>;

interface Ghost {
  pos: number;
  text: string;
}

const setGhost = StateEffect.define<Ghost | null>();

const ghostField = StateField.define<Ghost | null>({
  create: () => null,
  update(value, tr) {
    for (const e of tr.effects) if (e.is(setGhost)) return e.value;
    return tr.docChanged || tr.selection ? null : value;
  },
  provide: (f) =>
    EditorView.decorations.from(f, (g): DecorationSet =>
      g
        ? Decoration.set([Decoration.widget({ widget: new GhostWidget(g.text), side: 1 }).range(g.pos)])
        : Decoration.none,
    ),
});

class GhostWidget extends WidgetType {
  constructor(readonly text: string) {
    super();
  }
  eq(other: GhostWidget) {
    return other.text === this.text;
  }
  toDOM() {
    const el = document.createElement("span");
    el.className = "cm-ghost-text";
    el.textContent = this.text;
    return el;
  }
}

function aiEditBusy(view: EditorView) {
  return !!view.state.field(completionState, false) || !!view.state.field(inputState, false)?.show;
}

export function ghostTextExtension(fetch: GhostFetch, delay = 600): Extension {
  const plugin = ViewPlugin.fromClass(
    class {
      timer: ReturnType<typeof setTimeout> | null = null;
      requestId = 0;

      constructor(readonly view: EditorView) {}

      update(u: ViewUpdate) {
        if (!u.docChanged && !u.selectionSet) return;
        this.cancel();
        if (u.docChanged) this.timer = setTimeout(() => this.request(), delay);
      }

      cancel() {
        if (this.timer) clearTimeout(this.timer);
        this.timer = null;
        this.requestId++;
      }

      async request() {
        const { state } = this.view;
        const sel = state.selection.main;
        if (!sel.empty || aiEditBusy(this.view) || completionStatus(state) === "active") return;
        const prefix = state.sliceDoc(Math.max(0, sel.head - 4000), sel.head);
        if (!prefix.trim()) return;
        const suffix = state.sliceDoc(sel.head, Math.min(state.doc.length, sel.head + 1000));
        const id = ++this.requestId;
        try {
          const text = await fetch(prefix, suffix);
          if (id !== this.requestId || !text) return;
          this.view.dispatch({ effects: setGhost.of({ pos: sel.head, text }) });
        } catch (e) {
          console.warn("[Selekt] ghost completion failed:", e);
        }
      }

      destroy() {
        this.cancel();
      }
    },
  );

  return [
    ghostField,
    plugin,
    Prec.highest(
      keymap.of([
        {
          key: "Tab",
          run: (view) => {
            const g = view.state.field(ghostField);
            if (!g || completionStatus(view.state) === "active") return false;
            view.dispatch({
              changes: { from: g.pos, insert: g.text },
              selection: { anchor: g.pos + g.text.length },
            });
            return true;
          },
        },
        {
          key: "Escape",
          run: (view) => {
            if (!view.state.field(ghostField)) return false;
            view.dispatch({ effects: setGhost.of(null) });
            return true;
          },
        },
      ]),
    ),
    EditorView.baseTheme({
      ".cm-ghost-text": { color: "var(--color-text-4)", fontStyle: "italic", whiteSpace: "pre" },
    }),
  ];
}
