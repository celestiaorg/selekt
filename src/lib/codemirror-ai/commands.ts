import { EditorSelection } from "@codemirror/state";
import type { Command, EditorView } from "@codemirror/view";
import {
  completionState,
  setInputFocus,
  setInputValue,
  setLoading,
  showCompletion,
  showInput,
} from "./state";

export const showAiEditInput: Command = (view: EditorView) => {
  const { state } = view;
  const selection = state.selection.main;
  const doc = state.doc;

  if (selection.empty) {
    const line = doc.lineAt(selection.from);
    const safeLineNum = Math.max(1, Math.min(line.number, doc.lines));
    view.dispatch({
      effects: [
        showInput.of({ show: true, lineFrom: safeLineNum, lineTo: safeLineNum }),
        setInputFocus.of(true),
        setInputValue.of(""),
      ],
      selection: EditorSelection.cursor(line.from),
    });
    return true;
  }

  const fromLine = doc.lineAt(selection.from);
  const toLine = doc.lineAt(selection.to);

  const selectionText = state.sliceDoc(fromLine.from, toLine.to);
  if (selectionText.trim().length < 1) {
    const line = doc.lineAt(selection.from);
    const safeLineNum = Math.max(1, Math.min(line.number, doc.lines));
    view.dispatch({
      effects: [
        showInput.of({ show: true, lineFrom: safeLineNum, lineTo: safeLineNum }),
        setInputFocus.of(true),
        setInputValue.of(""),
      ],
      selection: EditorSelection.cursor(line.from),
    });
    return true;
  }

  const safeLineFrom = Math.max(1, Math.min(fromLine.number, doc.lines));
  const safeLineTo = Math.max(1, Math.min(toLine.number, doc.lines));

  view.dispatch({
    effects: [
      showInput.of({
        show: true,
        lineFrom: safeLineFrom,
        lineTo: safeLineTo,
      }),
      setInputFocus.of(true),
      setInputValue.of(""),
    ],
    selection: EditorSelection.cursor(fromLine.from),
  });
  return true;
};

export const closeAiEditInput: Command = (view: EditorView) => {
  view.dispatch({
    effects: [
      showInput.of({ show: false, lineFrom: 0, lineTo: 0 }),
      setInputFocus.of(false),
      setInputValue.of(""),
      setLoading.of(false),
    ],
  });
  return true;
};

export const acceptAiEdit: Command = (view: EditorView) => {
  const completionStateValue = view.state.field(completionState);
  if (completionStateValue) {
    view.dispatch({
      effects: [
        showCompletion.of(null),
        showInput.of({ show: false, lineFrom: 0, lineTo: 0 }),
        setInputFocus.of(false),
        setInputValue.of(""),
        setLoading.of(false),
      ],
    });
    return true;
  }
  return false;
};

export const rejectAiEdit: Command = (view: EditorView) => {
  const completionStateValue = view.state.field(completionState);
  if (completionStateValue) {
    view.dispatch({
      changes: {
        from: completionStateValue.from,
        to: completionStateValue.to,
        insert: completionStateValue.oldCode,
      },
      effects: [
        showCompletion.of(null),
        showInput.of({ show: false, lineFrom: 0, lineTo: 0 }),
        setInputFocus.of(false),
        setInputValue.of(""),
        setLoading.of(false),
      ],
    });
    return true;
  }
  return false;
};
