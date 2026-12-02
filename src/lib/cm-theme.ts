import { EditorView } from "@codemirror/view";
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { tags as t } from "@lezer/highlight";

/*
  Custom CodeMirror theme — Terminal Renaissance.
  Accent colors use CSS custom properties so the theme follows
  the user's chosen accent (see themes.ts / index.css).
*/

const C = {
  bg: "var(--color-inset)",
  text: "var(--color-text)",
  textDim: "var(--color-text-3)",
  selection: "var(--color-accent-selection)",
  cursor: "var(--color-accent)",

  accent: "var(--color-accent)",
  accentBright: "var(--color-accent-bright)",
  green: "#7dba6a",
  cyan: "#6db3c9",
  red: "#e8584d",
  magenta: "#c779b5",
  comment: "#5e5749",
  string: "#cfa45e",
  number: "#6db3c9",
  keyword: "var(--color-accent)",
  operator: "var(--color-text-2)",
  function: "var(--color-accent-bright)",
};

export const terminalRenaissanceTheme = EditorView.theme(
  {
    "&": {
      color: C.text,
      backgroundColor: C.bg,
    },
    ".cm-content": { caretColor: C.cursor },
    "&.cm-focused .cm-cursor": { borderLeftColor: C.cursor },
    "&.cm-focused .cm-selectionBackground, ::selection, .cm-selectionBackground": {
      backgroundColor: C.selection,
    },
    ".cm-gutters": {
      backgroundColor: C.bg,
      color: C.textDim,
      border: "none",
    },
    ".cm-activeLine": { backgroundColor: "var(--color-accent-faint)" },
    ".cm-activeLineGutter": { backgroundColor: "transparent", color: C.accent },
    ".cm-foldPlaceholder": {
      backgroundColor: "var(--color-accent-fold)",
      color: C.accent,
      border: "none",
      padding: "0 4px",
      borderRadius: "3px",
    },
    ".cm-matchingBracket, .cm-nonmatchingBracket": {
      backgroundColor: "var(--color-accent-selection)",
      color: C.accentBright,
      outline: "none",
    },
    ".cm-searchMatch": {
      backgroundColor: "rgba(155, 204, 74, 0.20)",
      outline: "1px solid rgba(155, 204, 74, 0.45)",
    },
    ".cm-searchMatch.cm-searchMatch-selected": {
      backgroundColor: "var(--color-accent-medium)",
    },
  },
  { dark: true },
);

const highlight = HighlightStyle.define([
  { tag: [t.keyword, t.controlKeyword, t.operatorKeyword], color: C.keyword, fontWeight: "600" },
  { tag: [t.name, t.deleted, t.character, t.macroName], color: C.text },
  { tag: [t.propertyName], color: C.cyan },
  { tag: [t.variableName], color: C.text },
  { tag: [t.function(t.variableName), t.function(t.propertyName)], color: C.function },
  { tag: [t.labelName], color: C.accent },
  { tag: [t.color, t.constant(t.name), t.standard(t.name)], color: C.cyan },
  { tag: [t.definition(t.name), t.separator], color: C.text },
  { tag: [t.brace, t.paren, t.squareBracket], color: C.operator },
  {
    tag: [t.typeName, t.className, t.number, t.changed, t.annotation, t.modifier, t.self, t.namespace],
    color: C.number,
  },
  {
    tag: [t.operator, t.special(t.string), t.escape, t.regexp, t.link],
    color: C.operator,
  },
  { tag: [t.meta, t.comment], color: C.comment, fontStyle: "italic" },
  { tag: t.strong, fontWeight: "bold", color: C.text },
  { tag: t.emphasis, fontStyle: "italic", color: C.text },
  { tag: t.strikethrough, textDecoration: "line-through" },
  { tag: t.link, color: C.cyan, textDecoration: "underline" },
  { tag: t.heading, fontWeight: "bold", color: C.accentBright },
  { tag: [t.atom, t.bool, t.special(t.variableName)], color: C.magenta },
  { tag: [t.processingInstruction, t.string, t.inserted], color: C.string },
  { tag: t.invalid, color: C.red },
  { tag: t.tagName, color: C.accent },
  { tag: t.attributeName, color: C.cyan },
  { tag: t.attributeValue, color: C.string },
]);

export const cmTheme = [terminalRenaissanceTheme, syntaxHighlighting(highlight)];
