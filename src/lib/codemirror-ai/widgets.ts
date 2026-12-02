import { type EditorView, WidgetType } from "@codemirror/view";
import { diffChars } from "diff";
import { ce, formatKeymap } from "./utils";
import { acceptAiEdit, rejectAiEdit } from "./commands";
import {
  type CompleteFunction,
  type EditInstruction,
  completionState,
  defaultKeymaps,
  inputState,
  inputValueState,
  loadingState,
  optionsFacet,
  setInputFocus,
  setInputValue,
  setLoading,
  showCompletion,
  showInput,
} from "./state";

export class RemovedLinesWidget extends WidgetType {
  constructor(
    private removedLines: string[],
    private addedLines: string[],
  ) {
    super();
  }

  toDOM() {
    const container = ce("div", "cm-ai-removed-block");

    for (const oldLine of this.removedLines) {
      const lineEl = ce("div", "cm-ai-diff-line cm-ai-diff-line-removed");

      const contentEl = ce("span", "cm-ai-diff-content");

      const matchedNewLine = findBestMatch(oldLine, this.addedLines);

      if (matchedNewLine !== null) {
        const charDiffs = diffChars(oldLine, matchedNewLine);
        for (const cd of charDiffs) {
          if (cd.added) continue;
          const span = document.createElement("span");
          span.textContent = cd.value;
          if (cd.removed) {
            span.className = "cm-ai-diff-char-removed";
          }
          contentEl.appendChild(span);
        }
      } else {
        contentEl.textContent = oldLine;
        contentEl.classList.add("cm-ai-diff-char-removed");
      }

      lineEl.appendChild(contentEl);
      container.appendChild(lineEl);
    }

    return container;
  }

  eq(other: RemovedLinesWidget) {
    return (
      this.removedLines.join("\n") === other.removedLines.join("\n") &&
      this.addedLines.join("\n") === other.addedLines.join("\n")
    );
  }

  updateDOM() {
    return false;
  }
}

function findBestMatch(oldLine: string, candidates: string[]): string | null {
  if (candidates.length === 0) return null;

  let bestLine: string | null = null;
  let bestScore = 0;

  for (const candidate of candidates) {
    const aTrimmed = oldLine.trim();
    const bTrimmed = candidate.trim();
    if (aTrimmed.length === 0 && bTrimmed.length === 0) continue;
    if (aTrimmed.length === 0 || bTrimmed.length === 0) continue;

    const longer = aTrimmed.length > bTrimmed.length ? aTrimmed : bTrimmed;
    const shorter = aTrimmed.length > bTrimmed.length ? bTrimmed : aTrimmed;

    let matches = 0;
    for (let i = 0; i < shorter.length; i++) {
      if (shorter[i] === longer[i]) matches++;
    }
    const score = matches / longer.length;

    if (score > bestScore) {
      bestScore = score;
      bestLine = candidate;
    }
  }

  return bestScore > 0.4 ? bestLine : null;
}

export class InputWidget extends WidgetType {
  private abortController: AbortController | null = null;
  private dom: HTMLElement | null = null;
  private input: HTMLInputElement | null = null;
  private loadingContainer: HTMLDivElement | null = null;
  private helpInfo: HTMLDivElement | null = null;
  private inputContainer: HTMLDivElement | null = null;
  private form: HTMLFormElement | null = null;
  private view: EditorView | null = null;

  constructor(
    private complete: CompleteFunction,
    private isFollowup: boolean = false,
  ) {
    super();
  }

  toDOM(view: EditorView) {
    if (this.dom) return this.dom;

    this.view = view;
    const cs = view.state.field(completionState);
    const isFollowup = this.isFollowup;
    const inputValue = view.state.field(inputValueState);
    const isLoading = view.state.field(loadingState);
    const options = view.state.facet(optionsFacet);
    const keymaps = { ...defaultKeymaps, ...options.keymaps };

    const inputContainer = ce(
      "div",
      isFollowup ? "cm-ai-input-container cm-ai-input-followup" : "cm-ai-input-container",
    );
    this.inputContainer = inputContainer;
    this.dom = inputContainer;

    if (isFollowup && cs && cs.history.length > 0) {
      this.historyEl = ce("div", "cm-ai-followup-history");
      for (const entry of cs.history) {
        const itemEl = ce("div", "cm-ai-followup-item");
        itemEl.textContent = entry.prompt;
        this.historyEl.appendChild(itemEl);
      }
    }

    const form = ce("form", "cm-ai-input-form");
    this.form = form;
    form.setAttribute("role", "search");
    form.addEventListener("submit", (e) => e.preventDefault());

    const input = ce("input", "cm-ai-input");
    this.input = input;
    form.append(input);
    input.placeholder = isFollowup ? "Add a follow-up..." : "Editing instructions...";
    input.setAttribute("autocomplete", "off");
    input.setAttribute("spellcheck", "true");
    input.value = isFollowup ? "" : inputValue.inputValue;

    const loadingContainer = ce("div", "cm-ai-loading-container");
    this.loadingContainer = loadingContainer;

    const loadingIndicator = ce("div", "cm-ai-loading-indicator");
    loadingIndicator.setAttribute("role", "status");
    loadingIndicator.setAttribute("aria-live", "polite");
    loadingIndicator.textContent = "Generating";

    const cancelButton = ce("button", "cm-ai-cancel-button");
    cancelButton.textContent = "Cancel";
    cancelButton.addEventListener("click", () => {
      this.abortController?.abort();
      this.restoreFromLoading();
    });

    loadingContainer.append(cancelButton, loadingIndicator);
    loadingContainer.style.display = "none";

    const helpInfo = ce("div", "cm-ai-help-info");
    this.helpInfo = helpInfo;

    if (isFollowup) {
      const buttonsRow = ce("div", "cm-ai-diff-buttons-row");

      const rejectButton = ce("button", "cm-ai-diff-btn cm-ai-diff-btn-reject");
      rejectButton.innerHTML = `<span class="cm-ai-diff-hotkey">${formatKeymap(keymaps.rejectEdit)}</span> Reject`;
      rejectButton.addEventListener("click", (e) => {
        e.preventDefault();
        e.stopPropagation();
        view.focus();
        rejectAiEdit(view);
      });

      const acceptButton = ce("button", "cm-ai-diff-btn cm-ai-diff-btn-accept");
      acceptButton.innerHTML = `Accept <span class="cm-ai-diff-hotkey">${formatKeymap(keymaps.acceptEdit)}</span>`;
      acceptButton.addEventListener("click", (e) => {
        e.preventDefault();
        e.stopPropagation();
        view.focus();
        acceptAiEdit(view);
      });

      buttonsRow.append(rejectButton, acceptButton);
      helpInfo.appendChild(buttonsRow);
    } else {
      const helpInfoButton = helpInfo.appendChild(document.createElement("button"));
      helpInfoButton.className = "cm-ai-help-info-button";
      helpInfoButton.textContent = "Esc to close";
      helpInfoButton.addEventListener("click", this.onCancel);

      const generateButton = ce("button", "cm-ai-generate-button");
      generateButton.textContent = "⏎ Generate";
      generateButton.addEventListener("click", this.handleSubmit);

      renderHelpInfo(input.value);

      function renderHelpInfo(value: string) {
        helpInfo.replaceChildren(value ? generateButton : helpInfoButton);
      }

      input.addEventListener("input", () => {
        view.dispatch({ effects: setInputValue.of(input.value) });
        renderHelpInfo(input.value.trim());
      });
    }

    this.rebuildContainer(isLoading, isFollowup);

    requestAnimationFrame(() => {
      if (!isFollowup) {
        input.value = inputValue.inputValue;
      }
      input.focus();
    });

    input.addEventListener("keydown", this.onKeyDown);

    return inputContainer;
  }

  private historyEl: HTMLDivElement | null = null;
  private savedHelpContent: Node[] = [];

  private restoreFromLoading() {
    if (this.helpInfo && this.savedHelpContent.length > 0) {
      this.helpInfo.replaceChildren(...this.savedHelpContent);
    }
    if (this.loadingContainer) this.loadingContainer.style.display = "none";
    if (this.input) this.input.disabled = false;
  }

  private showLoading() {
    if (this.helpInfo) {
      this.savedHelpContent = Array.from(this.helpInfo.childNodes);
      this.helpInfo.replaceChildren(this.loadingContainer!);
      this.loadingContainer!.style.display = "";
    }
    if (this.input) this.input.disabled = true;
  }

  private rebuildContainer(loading: boolean, isFollowup: boolean) {
    if (!this.inputContainer || !this.form || !this.loadingContainer || !this.helpInfo) return;
    const children: Node[] = [];
    if (isFollowup && this.historyEl) {
      children.push(this.historyEl);
    }
    children.push(this.form);
    children.push(loading ? this.loadingContainer : this.helpInfo);
    this.inputContainer.replaceChildren(...children);
  }

  toggleLoading(loading: boolean) {
    this.rebuildContainer(loading, this.isFollowup);
  }

  onKeyDown = async (e: KeyboardEvent) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      await this.handleSubmit();
    } else if (e.key === "Escape") {
      this.onCancel();
    }
  };

  onCancel = () => {
    this.cleanup();
    const view = this.view;
    if (!view) return;
    const cs = view.state.field(completionState);
    if (cs) {
      rejectAiEdit(view);
    } else {
      view.dispatch({
        effects: [showInput.of({ show: false, lineFrom: 0, lineTo: 0 }), setLoading.of(false)],
      });
    }
    view.focus();
  };

  handleSubmit = async (e?: Event) => {
    const view = this.view;
    if (!view) return;
    const options = view.state.facet(optionsFacet);
    e?.stopPropagation();
    const { input } = this;
    if (!input) return;
    const prompt = input.value.trim();
    if (!prompt) return;

    const cs = view.state.field(completionState);

    if (cs) {
      this.showLoading();

      const fullHistory: EditInstruction[] = [...cs.history];
      let userMessage = `Original code:\n${cs.oldCode}\n\n`;
      for (const h of fullHistory) {
        userMessage += `Previous instruction: "${h.prompt}"\n`;
      }
      userMessage +=
        `\nCurrent edited version:\n${cs.newCode}\n\n` +
        `Follow-up instruction: ${prompt}\n\nReturn ONLY the replacement code.`;

      try {
        const result = await this.complete({
          prompt: userMessage,
          selection: cs.newCode,
          codeBefore: cs.codeBefore,
          codeAfter: cs.codeAfter,
          editorView: view,
        });

        if (!result || typeof result !== "string") {
          throw new Error("Invalid completion result");
        }

        this.dom = null;
        this.input = null;

        view.dispatch({
          changes: { from: cs.from, to: cs.to, insert: result },
          effects: [
            showCompletion.of({
              from: cs.from,
              to: cs.from + result.length,
              oldCode: cs.oldCode,
              newCode: result,
              codeBefore: cs.codeBefore,
              codeAfter: cs.codeAfter,
              history: [...fullHistory, { prompt, result }],
            }),
          ],
        });
      } catch (error) {
        options.onError?.(error as Error);
        this.restoreFromLoading();
      }
      return;
    }

    const state = view.state.field(inputState);
    if (!state.show) return;

    const fromLine = view.state.doc.line(state.lineFrom);
    const toLine = view.state.doc.line(state.lineTo);
    const fromPos = fromLine.from;
    const toPos = toLine.to;

    const oldCode = view.state.sliceDoc(fromPos, toPos);
    const codeBefore = view.state.sliceDoc(0, fromPos);
    const codeAfter = view.state.sliceDoc(toPos);

    this.abortController = new AbortController();
    this.showLoading();

    try {
      const result = await this.complete({
        prompt,
        selection: oldCode,
        codeBefore,
        codeAfter,
        editorView: view,
        signal: this.abortController.signal,
      });

      if (!view.state.field(inputState).show) return;

      if (!result || typeof result !== "string") {
        throw new Error("Invalid completion result");
      }

      view.dispatch({
        changes: { from: fromPos, to: toPos, insert: result },
        effects: [
          showInput.of({ show: false, lineFrom: 0, lineTo: 0 }),
          showCompletion.of({
            from: fromPos,
            to: fromPos + result.length,
            oldCode,
            newCode: result,
            codeBefore,
            codeAfter,
            history: [{ prompt, result }],
          }),
        ],
      });
    } catch (error) {
      if (error instanceof DOMException && error.name === "AbortError") {
        return;
      }
      options.onError?.(error as Error);
      this.restoreFromLoading();
    }
  };

  updateDOM(): boolean {
    return false;
  }

  private cleanup() {
    this.abortController?.abort();
    this.abortController = null;
    this.dom?.remove();
    this.input?.remove();
    this.dom = null;
    this.input = null;
  }

  destroy() {
    this.cleanup();
  }
}
