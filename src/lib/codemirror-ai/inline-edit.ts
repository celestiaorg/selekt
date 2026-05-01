import { type Extension, Prec, type Range, RangeSet, StateField } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, gutter, GutterMarker, keymap } from "@codemirror/view";
import { diffLines } from "diff";
import { acceptAiEdit, rejectAiEdit, showAiEditInput } from "./commands";
import {
  type AiOptions,
  completionState,
  defaultKeymaps,
  inputState,
  inputValueState,
  loadingState,
  optionsFacet,
  showInput,
} from "./state";
import { InputWidget, RemovedLinesWidget } from "./widgets";

class AddedLineMarker extends GutterMarker {
  toDOM() {
    const el = document.createElement("span");
    el.className = "cm-ai-gutter-add";
    el.textContent = "+";
    return el;
  }
}

const addedMarker = new AddedLineMarker();

export function aiExtension(options: AiOptions): Extension[] {
  if (!options.prompt) {
    throw new Error("prompt function is required");
  }

  const keymapConfig = { ...defaultKeymaps, ...options.keymaps };

  return [
    optionsFacet.of(options),
    inputState,
    inputValueState,
    completionState,
    loadingState,
    keymap.of([
      {
        key: keymapConfig.showInput,
        run: showAiEditInput,
      },
    ]),
    Prec.highest([
      keymap.of([
        { key: keymapConfig.acceptEdit, run: acceptAiEdit },
        { key: keymapConfig.rejectEdit, run: rejectAiEdit },
      ]),
    ]),
    lineShiftListener,
    inputPromptDecoration,
    diffDecoration,
    diffGutterMarkers,
    gutter({
      class: "cm-ai-diff-gutter-col",
      markers: (v) => v.state.field(diffGutterMarkers),
    }),
  ];
}

export const lineShiftListener = EditorView.updateListener.of((update) => {
  const inputStateValue = update.state.field(inputState);
  if (!inputStateValue.show || !update.docChanged) return;

  let { lineFrom, lineTo } = inputStateValue;
  let shifted = false;

  update.changes.iterChanges((fromA, _toA, fromB, toB) => {
    const changePosLine = update.state.doc.lineAt(fromA).number;

    if (changePosLine < lineFrom) {
      const linesAdded =
        update.state.doc.lineAt(toB).number - update.state.doc.lineAt(fromB).number;
      lineFrom += linesAdded;
      lineTo += linesAdded;
      shifted = true;
    } else if (changePosLine <= lineTo) {
      const linesAdded =
        update.state.doc.lineAt(toB).number - update.state.doc.lineAt(fromB).number;
      lineTo += linesAdded;
      shifted = true;
    }
  });

  if (shifted) {
    update.view.dispatch({
      effects: [showInput.of({ show: true, lineFrom, lineTo })],
    });
  }
});

export const inputPromptDecoration = StateField.define<DecorationSet>({
  create() {
    return Decoration.none;
  },
  update(_old, tr) {
    const inputStateValue = tr.state.field(inputState);
    const cs = tr.state.field(completionState);
    const options = tr.state.facet(optionsFacet);
    const decorations: Array<Range<Decoration>> = [];

    if (inputStateValue.show) {
      const lineStart = inputStateValue.lineFrom;
      const lineEnd = inputStateValue.lineTo;

      for (let line = lineStart; line <= lineEnd; line++) {
        const pos = tr.state.doc.line(line).from;
        decorations.push(Decoration.line({ class: "cm-ai-selection" }).range(pos));

        if (line === lineStart) {
          decorations.push(
            Decoration.widget({
              widget: new InputWidget(options.prompt),
              side: -1,
            }).range(pos),
          );
        }
      }
    }

    if (decorations.length === 0) return Decoration.none;
    decorations.sort((a, b) => a.from - b.from);
    return Decoration.set(decorations);
  },
  provide: (f) => EditorView.decorations.from(f),
});

function stripTrailingNewline(s: string): string {
  return s.endsWith("\n") ? s.slice(0, -1) : s;
}

export const diffDecoration = StateField.define<DecorationSet>({
  create() {
    return Decoration.none;
  },
  update(_oldState, tr) {
    const cs = tr.state.field(completionState);
    if (!cs) return Decoration.none;

    const options = tr.state.facet(optionsFacet);
    const changes = diffLines(cs.oldCode, cs.newCode);
    const decorations: Array<Range<Decoration>> = [];
    let newOffset = cs.from;

    const inputLine = tr.state.doc.lineAt(cs.from);
    decorations.push(
      Decoration.widget({
        widget: new InputWidget(options.prompt, true),
        block: true,
        side: -10000,
      }).range(inputLine.from),
    );

    for (let i = 0; i < changes.length; i++) {
      const part = changes[i];

      if (part.removed) {
        const removedLines = stripTrailingNewline(part.value).split("\n");

        const nextPart = changes[i + 1];
        const addedLines = nextPart?.added
          ? stripTrailingNewline(nextPart.value).split("\n")
          : [];

        const insertPos = Math.min(newOffset, cs.to);

        decorations.push(
          Decoration.widget({
            widget: new RemovedLinesWidget(removedLines, addedLines),
            block: true,
            side: -1,
          }).range(insertPos),
        );

        continue;
      }

      if (part.added) {
        const lines = part.value.split("\n");
        let pos = newOffset;
        for (let li = 0; li < lines.length; li++) {
          if (li > 0) pos += 1;
          if (lines[li].length > 0 && pos <= cs.to) {
            try {
              const lineObj = tr.state.doc.lineAt(pos);
              decorations.push(
                Decoration.line({ class: "cm-ai-new-code" }).range(lineObj.from),
              );
            } catch {
              // position out of range
            }
          }
          pos += lines[li].length;
        }
        newOffset += part.value.length;
        continue;
      }

      newOffset += part.value.length;
    }

    const startLine = tr.state.doc.lineAt(cs.from);
    const endLine = tr.state.doc.lineAt(Math.min(cs.to, tr.state.doc.length));
    for (let ln = startLine.number; ln <= endLine.number; ln++) {
      const pos = tr.state.doc.line(ln).from;
      decorations.push(
        Decoration.line({ class: "cm-ai-diff-region" }).range(pos),
      );
    }

    decorations.sort((a, b) => a.from - b.from || (a as any).startSide - (b as any).startSide);
    return Decoration.set(decorations, true);
  },
  provide: (f) => EditorView.decorations.from(f),
});

export const diffGutterMarkers = StateField.define<RangeSet<GutterMarker>>({
  create() {
    return RangeSet.empty;
  },
  update(_old, tr) {
    const cs = tr.state.field(completionState);
    if (!cs) return RangeSet.empty;

    const changes = diffLines(cs.oldCode, cs.newCode);
    const markers: Array<Range<GutterMarker>> = [];
    let newOffset = cs.from;

    for (const part of changes) {
      if (part.removed) continue;

      if (part.added) {
        const lines = part.value.split("\n");
        let pos = newOffset;
        for (let li = 0; li < lines.length; li++) {
          if (li > 0) pos += 1;
          if (lines[li].length > 0 && pos <= cs.to) {
            try {
              const lineObj = tr.state.doc.lineAt(pos);
              markers.push(addedMarker.range(lineObj.from));
            } catch {
              // out of range
            }
          }
          pos += lines[li].length;
        }
      }

      newOffset += part.value.length;
    }

    markers.sort((a, b) => a.from - b.from);
    return RangeSet.of(markers);
  },
});
