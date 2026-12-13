import type { ResolvedTheme } from "@/theme";

export type TerminalTheme = {
  background: string;
  foreground: string;
  cursor: string;
  selectionBackground: string;
  black: string;
  red: string;
  green: string;
  yellow: string;
  blue: string;
  magenta: string;
  cyan: string;
  white: string;
  brightBlack: string;
  brightRed: string;
  brightGreen: string;
  brightYellow: string;
  brightBlue: string;
  brightMagenta: string;
  brightCyan: string;
  brightWhite: string;
};

export type ReadonlyTerminalOptions = {
  disableStdin: true;
  cursorBlink: false;
  cursorInactiveStyle: "none";
  scrollback: number;
  fontSize: number;
  fontFamily: string;
  theme: TerminalTheme;
};

export type ThemeDocumentRoot = {
  dataset?: { theme?: string };
  classList?: Pick<DOMTokenList, "contains">;
};

export const LIGHT_TERMINAL_THEME: TerminalTheme = {
  background: "#f5f7fa",
  foreground: "#0f172a",
  cursor: "#0f172a",
  selectionBackground: "#dbeafe",
  black: "#0f172a",
  red: "#dc2626",
  green: "#047857",
  yellow: "#b45309",
  blue: "#2563eb",
  magenta: "#7e22ce",
  cyan: "#0e7490",
  white: "#334155",
  brightBlack: "#64748b",
  brightRed: "#b91c1c",
  brightGreen: "#059669",
  brightYellow: "#a16207",
  brightBlue: "#1d4ed8",
  brightMagenta: "#9333ea",
  brightCyan: "#0891b2",
  brightWhite: "#0f172a",
};

export const DARK_TERMINAL_THEME: TerminalTheme = {
  background: "#0f1115",
  foreground: "#e6edf3",
  cursor: "#e6edf3",
  selectionBackground: "#1e3a5f",
  black: "#171b21",
  red: "#f87171",
  green: "#34d399",
  yellow: "#fbbf24",
  blue: "#60a5fa",
  magenta: "#c084fc",
  cyan: "#22d3ee",
  white: "#e6edf3",
  brightBlack: "#8b949e",
  brightRed: "#fca5a5",
  brightGreen: "#6ee7b7",
  brightYellow: "#fde047",
  brightBlue: "#93c5fd",
  brightMagenta: "#d8b4fe",
  brightCyan: "#67e8f9",
  brightWhite: "#f8fafc",
};

export function resolveReadonlyTerminalTheme(theme: ResolvedTheme): TerminalTheme {
  return theme === "dark" ? DARK_TERMINAL_THEME : LIGHT_TERMINAL_THEME;
}

export function readDocumentResolvedTheme(
  root: ThemeDocumentRoot | null | undefined = typeof document !== "undefined"
    ? document.documentElement
    : undefined,
): ResolvedTheme {
  if (!root) {
    return "light";
  }
  if (root.dataset?.theme === "dark") {
    return "dark";
  }
  if (root.dataset?.theme === "light") {
    return "light";
  }
  return root.classList?.contains("dark") ? "dark" : "light";
}

export function createReadonlyTerminalOptions(
  theme: ResolvedTheme = readDocumentResolvedTheme(),
): ReadonlyTerminalOptions {
  return {
    disableStdin: true,
    cursorBlink: false,
    cursorInactiveStyle: "none",
    scrollback: 5000,
    fontSize: 13,
    fontFamily: "Cascadia Mono, Cascadia Code, Consolas, Liberation Mono, monospace",
    theme: { ...resolveReadonlyTerminalTheme(theme) },
  };
}
