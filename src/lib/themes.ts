export interface ThemeAccent {
  accent: string;
  accentBright: string;
  accentDeep: string;
  accentSoft: string;
  accentMedium: string;
  accentFaint: string;
  accentSelection: string;
  accentGlow: string;
  accentFold: string;
  syntaxKey: string;
  syntaxString: string;
  syntaxNumber: string;
  syntaxBool: string;
  syntaxNull: string;
  syntaxBracket: string;
  syntaxPunct: string;
}

export interface ThemeDefinition {
  id: string;
  name: string;
  description: string;
  colors: ThemeAccent;
}

// Accent palette (rainbow order):
//   rose     #d48a96   warm pink
//   copper   #d4956a   warm orange
//   amber    #f5b13d   bold yellow
//   sage     #8bba6a   muted green
//   teal     #5bbaa7   cool cyan
//   ice      #8ab4d6   steel blue
//   lavender #a890d4   soft purple
//   orchid   #d47ab5   soft magenta
//   slate    #a0998f   warm neutral gray

export const themes: ThemeDefinition[] = [
  {
    id: "rose",
    name: "Rose",
    description: "Warm pink, friendly and inviting",
    colors: {
      accent: "#d48a96",
      accentBright: "#e8acb6",
      accentDeep: "#b86674",
      accentSoft: "rgba(212, 138, 150, 0.10)",
      accentMedium: "rgba(212, 138, 150, 0.20)",
      accentFaint: "rgba(212, 138, 150, 0.04)",
      accentSelection: "rgba(212, 138, 150, 0.18)",
      accentGlow: "rgba(212, 138, 150, 0.45)",
      accentFold: "rgba(212, 138, 150, 0.12)",
      syntaxKey: "#7eb8c9",
      syntaxString: "#7dba6a",
      syntaxNumber: "#d4956a",
      syntaxBool: "#a890d4",
      syntaxNull: "#6b6452",
      syntaxBracket: "#a89e8a",
      syntaxPunct: "#6b6452",
    },
  },
  {
    id: "copper",
    name: "Copper",
    description: "Warm and earthy, softer glow",
    colors: {
      accent: "#d4956a",
      accentBright: "#e6b08e",
      accentDeep: "#b07248",
      accentSoft: "rgba(212, 149, 106, 0.10)",
      accentMedium: "rgba(212, 149, 106, 0.20)",
      accentFaint: "rgba(212, 149, 106, 0.04)",
      accentSelection: "rgba(212, 149, 106, 0.18)",
      accentGlow: "rgba(212, 149, 106, 0.45)",
      accentFold: "rgba(212, 149, 106, 0.12)",
      syntaxKey: "#7eb8c9",
      syntaxString: "#8dbf72",
      syntaxNumber: "#e8a862",
      syntaxBool: "#b894d0",
      syntaxNull: "#6b6452",
      syntaxBracket: "#a89e8a",
      syntaxPunct: "#6b6452",
    },
  },
  {
    id: "amber",
    name: "Amber",
    description: "Bold amber, warm glow",
    colors: {
      accent: "#f5b13d",
      accentBright: "#ffc857",
      accentDeep: "#c08818",
      accentSoft: "rgba(245, 177, 61, 0.10)",
      accentMedium: "rgba(245, 177, 61, 0.20)",
      accentFaint: "rgba(245, 177, 61, 0.04)",
      accentSelection: "rgba(245, 177, 61, 0.18)",
      accentGlow: "rgba(245, 177, 61, 0.45)",
      accentFold: "rgba(245, 177, 61, 0.12)",
      syntaxKey: "#6db3c9",
      syntaxString: "#7dba6a",
      syntaxNumber: "#d4956a",
      syntaxBool: "#c779b5",
      syntaxNull: "#6b6452",
      syntaxBracket: "#a89e8a",
      syntaxPunct: "#6b6452",
    },
  },
  {
    id: "sage",
    name: "Sage",
    description: "Soft muted green, natural and grounded",
    colors: {
      accent: "#8bba6a",
      accentBright: "#a8d48a",
      accentDeep: "#6a9a4a",
      accentSoft: "rgba(139, 186, 106, 0.10)",
      accentMedium: "rgba(139, 186, 106, 0.20)",
      accentFaint: "rgba(139, 186, 106, 0.04)",
      accentSelection: "rgba(139, 186, 106, 0.18)",
      accentGlow: "rgba(139, 186, 106, 0.45)",
      accentFold: "rgba(139, 186, 106, 0.12)",
      syntaxKey: "#6db3c9",
      syntaxString: "#d4b86a",
      syntaxNumber: "#d4956a",
      syntaxBool: "#c779b5",
      syntaxNull: "#6b6452",
      syntaxBracket: "#a89e8a",
      syntaxPunct: "#6b6452",
    },
  },
  {
    id: "teal",
    name: "Teal",
    description: "Cool and calming, high contrast",
    colors: {
      accent: "#5bbaa7",
      accentBright: "#7dd4c5",
      accentDeep: "#3a9484",
      accentSoft: "rgba(91, 186, 167, 0.10)",
      accentMedium: "rgba(91, 186, 167, 0.20)",
      accentFaint: "rgba(91, 186, 167, 0.04)",
      accentSelection: "rgba(91, 186, 167, 0.18)",
      accentGlow: "rgba(91, 186, 167, 0.45)",
      accentFold: "rgba(91, 186, 167, 0.12)",
      syntaxKey: "#8ab4d6",
      syntaxString: "#8dbf72",
      syntaxNumber: "#d4956a",
      syntaxBool: "#c98abf",
      syntaxNull: "#6b6452",
      syntaxBracket: "#a89e8a",
      syntaxPunct: "#6b6452",
    },
  },
  {
    id: "ice",
    name: "Ice",
    description: "Steel blue, clean and professional",
    colors: {
      accent: "#8ab4d6",
      accentBright: "#aed0ea",
      accentDeep: "#6490b4",
      accentSoft: "rgba(138, 180, 214, 0.10)",
      accentMedium: "rgba(138, 180, 214, 0.20)",
      accentFaint: "rgba(138, 180, 214, 0.04)",
      accentSelection: "rgba(138, 180, 214, 0.18)",
      accentGlow: "rgba(138, 180, 214, 0.45)",
      accentFold: "rgba(138, 180, 214, 0.12)",
      syntaxKey: "#5bbaa7",
      syntaxString: "#7dba6a",
      syntaxNumber: "#d4956a",
      syntaxBool: "#c779b5",
      syntaxNull: "#6b6452",
      syntaxBracket: "#a89e8a",
      syntaxPunct: "#6b6452",
    },
  },
  {
    id: "lavender",
    name: "Lavender",
    description: "Soft purple, modern and gentle",
    colors: {
      accent: "#a890d4",
      accentBright: "#c4b0ea",
      accentDeep: "#8568b8",
      accentSoft: "rgba(168, 144, 212, 0.10)",
      accentMedium: "rgba(168, 144, 212, 0.20)",
      accentFaint: "rgba(168, 144, 212, 0.04)",
      accentSelection: "rgba(168, 144, 212, 0.18)",
      accentGlow: "rgba(168, 144, 212, 0.45)",
      accentFold: "rgba(168, 144, 212, 0.12)",
      syntaxKey: "#6db3c9",
      syntaxString: "#7dba6a",
      syntaxNumber: "#d4956a",
      syntaxBool: "#d48a96",
      syntaxNull: "#6b6452",
      syntaxBracket: "#a89e8a",
      syntaxPunct: "#6b6452",
    },
  },
  {
    id: "orchid",
    name: "Orchid",
    description: "Soft magenta, vivid and expressive",
    colors: {
      accent: "#d47ab5",
      accentBright: "#e69ece",
      accentDeep: "#b45a96",
      accentSoft: "rgba(212, 122, 181, 0.10)",
      accentMedium: "rgba(212, 122, 181, 0.20)",
      accentFaint: "rgba(212, 122, 181, 0.04)",
      accentSelection: "rgba(212, 122, 181, 0.18)",
      accentGlow: "rgba(212, 122, 181, 0.45)",
      accentFold: "rgba(212, 122, 181, 0.12)",
      syntaxKey: "#6db3c9",
      syntaxString: "#7dba6a",
      syntaxNumber: "#d4956a",
      syntaxBool: "#8ab4d6",
      syntaxNull: "#6b6452",
      syntaxBracket: "#a89e8a",
      syntaxPunct: "#6b6452",
    },
  },
  {
    id: "slate",
    name: "Slate",
    description: "Warm neutral gray, understated and clean",
    colors: {
      accent: "#a0998f",
      accentBright: "#b8b2a8",
      accentDeep: "#847e74",
      accentSoft: "rgba(160, 153, 143, 0.10)",
      accentMedium: "rgba(160, 153, 143, 0.20)",
      accentFaint: "rgba(160, 153, 143, 0.04)",
      accentSelection: "rgba(160, 153, 143, 0.18)",
      accentGlow: "rgba(160, 153, 143, 0.45)",
      accentFold: "rgba(160, 153, 143, 0.12)",
      syntaxKey: "#5bbaa7",
      syntaxString: "#7dba6a",
      syntaxNumber: "#d4956a",
      syntaxBool: "#c779b5",
      syntaxNull: "#6b6452",
      syntaxBracket: "#a89e8a",
      syntaxPunct: "#6b6452",
    },
  },
];

export const DEFAULT_THEME = "amber";

export function getTheme(id: string): ThemeDefinition {
  return themes.find((t) => t.id === id) ?? themes[0];
}

const VAR_MAP: Record<keyof ThemeAccent, string> = {
  accent: "--color-accent",
  accentBright: "--color-accent-bright",
  accentDeep: "--color-accent-deep",
  accentSoft: "--color-accent-soft",
  accentMedium: "--color-accent-medium",
  accentFaint: "--color-accent-faint",
  accentSelection: "--color-accent-selection",
  accentGlow: "--color-accent-glow",
  accentFold: "--color-accent-fold",
  syntaxKey: "--color-syntax-key",
  syntaxString: "--color-syntax-string",
  syntaxNumber: "--color-syntax-number",
  syntaxBool: "--color-syntax-bool",
  syntaxNull: "--color-syntax-null",
  syntaxBracket: "--color-syntax-bracket",
  syntaxPunct: "--color-syntax-punct",
};

export function applyTheme(id: string) {
  const theme = getTheme(id);
  const root = document.documentElement;
  root.setAttribute("data-theme", theme.id);
  for (const [key, cssVar] of Object.entries(VAR_MAP)) {
    root.style.setProperty(cssVar, theme.colors[key as keyof ThemeAccent]);
  }
}
