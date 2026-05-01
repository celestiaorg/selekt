import { combineConfig, Facet, StateEffect, StateField } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";

export interface CreateEditOpts {
  prompt: string;
  editorView: EditorView;
  selection: string;
  codeBefore: string;
  codeAfter: string;
  signal?: AbortSignal;
}

export type CompleteFunction = (opts: CreateEditOpts) => Promise<string>;

export interface AiOptions {
  prompt: CompleteFunction;
  onError?: (error: Error) => void;
  logger?: typeof console;
  onAcceptEdit?: (opts: CreateEditOpts) => void;
  onRejectEdit?: (opts: CreateEditOpts) => void;
  inputDebounceTime?: number;
  keymaps?: {
    showInput?: string;
    acceptEdit?: string;
    rejectEdit?: string;
  };
}

export const defaultKeymaps = {
  showInput: "Mod-k",
  acceptEdit: "Mod-y",
  rejectEdit: "Mod-Shift-y",
};

const DEFAULT_DEBOUNCE_TIME = 300;

export const optionsFacet = Facet.define<AiOptions, AiOptions>({
  combine: (configs) =>
    combineConfig(
      configs,
      {
        onError: console.error,
        inputDebounceTime: DEFAULT_DEBOUNCE_TIME,
        keymaps: defaultKeymaps,
      },
      {
        // @ts-expect-error TS2774
        onError: (a, b) => a && b,
        inputDebounceTime: (a, b) => a && b,
        keymaps: (a, b) => a && b,
      },
    ),
});

export interface InputState {
  show: boolean;
  lineFrom: number;
  lineTo: number;
}

export interface InputValueState {
  shouldFocus: boolean;
  inputValue: string;
}

export interface EditInstruction {
  prompt: string;
  result: string;
}

export interface CompletionState {
  from: number;
  to: number;
  oldCode: string;
  newCode: string;
  codeBefore: string;
  codeAfter: string;
  history: EditInstruction[];
}

export const showInput = StateEffect.define<InputState>();

export const inputState = StateField.define<InputState>({
  create() {
    return { show: false, lineFrom: 0, lineTo: 0 };
  },
  update(value, tr) {
    for (const e of tr.effects) {
      if (e.is(showInput)) {
        return e.value;
      }
    }
    return value;
  },
});

export const setInputValue = StateEffect.define<string>();
export const setInputFocus = StateEffect.define<boolean>();

export const inputValueState = StateField.define<InputValueState>({
  create() {
    return { shouldFocus: false, inputValue: "" };
  },
  update(value, tr) {
    let updated = value;
    for (const e of tr.effects) {
      if (e.is(setInputValue)) {
        updated = { ...updated, inputValue: e.value };
      }
      if (e.is(setInputFocus)) {
        updated = { ...updated, shouldFocus: e.value };
      }
    }
    return updated;
  },
});

export const showCompletion = StateEffect.define<CompletionState | null>();

export const completionState = StateField.define<CompletionState | null>({
  create() {
    return null;
  },
  update(value, tr) {
    for (const e of tr.effects) {
      if (e.is(showCompletion)) {
        return e.value;
      }
    }
    return value;
  },
});

export const setLoading = StateEffect.define<boolean>();

export const loadingState = StateField.define<boolean>({
  create() {
    return false;
  },
  update(value, tr) {
    for (const e of tr.effects) {
      if (e.is(setLoading)) {
        return e.value;
      }
    }
    return value;
  },
});
