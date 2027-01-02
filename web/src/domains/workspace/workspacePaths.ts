import type { WorkspaceRoot, WorkspaceRootChanges } from "@/services/workspaceFilesApi";

export type WorkspaceTabViewKind =
  | "preview"
  | "source"
  | "diff"
  | "git-graph"
  | "commit-diff"
  | "commit-file"
  | "commit-compare-diff"
  | "stash-diff";

export const GIT_GRAPH_TAB_KEY = "__git-graph__";

const MARKDOWN_EXTENSIONS = new Set([".md", ".mdx", ".markdown"]);

const IMAGE_EXTENSIONS = new Set([
  ".png",
  ".jpg",
  ".jpeg",
  ".gif",
  ".webp",
  ".svg",
  ".ico",
  ".bmp",
  ".avif",
]);

const IMAGE_DISPLAY_NAMES: Readonly<Record<string, string>> = {
  ".png": "PNG",
  ".jpg": "JPEG",
  ".jpeg": "JPEG",
  ".gif": "GIF",
  ".webp": "WebP",
  ".svg": "SVG",
  ".ico": "ICO",
  ".bmp": "BMP",
  ".avif": "AVIF",
};

const EXTENSION_LANGUAGE_MAP: Readonly<Record<string, string>> = {
  ".ts": "typescript",
  ".mts": "typescript",
  ".cts": "typescript",
  ".tsx": "typescript",
  ".js": "javascript",
  ".mjs": "javascript",
  ".cjs": "javascript",
  ".jsx": "javascript",
  ".vue": "html",
  ".html": "html",
  ".htm": "html",
  ".xml": "xml",
  ".svg": "xml",
  ".css": "css",
  ".scss": "scss",
  ".less": "less",
  ".json": "json",
  ".jsonc": "json",
  ".yaml": "yaml",
  ".yml": "yaml",
  ".toml": "ini",
  ".ini": "ini",
  ".py": "python",
  ".pyi": "python",
  ".go": "go",
  ".rs": "rust",
  ".java": "java",
  ".kt": "kotlin",
  ".c": "c",
  ".h": "c",
  ".cpp": "cpp",
  ".cc": "cpp",
  ".cxx": "cpp",
  ".hpp": "cpp",
  ".cs": "csharp",
  ".sql": "sql",
  ".sh": "shell",
  ".bash": "shell",
  ".zsh": "shell",
  ".ps1": "powershell",
  ".psm1": "powershell",
  ".md": "markdown",
  ".mdx": "markdown",
  ".markdown": "markdown",
  ".txt": "plaintext",
  ".log": "plaintext",
};

const HINT_ALIAS_MAP: Readonly<Record<string, string>> = {
  ts: "typescript",
  tsx: "typescript",
  typescript: "typescript",
  js: "javascript",
  jsx: "javascript",
  javascript: "javascript",
  py: "python",
  python: "python",
  golang: "go",
  go: "go",
  rs: "rust",
  rust: "rust",
  sh: "shell",
  bash: "shell",
  zsh: "shell",
  shell: "shell",
  shellscript: "shell",
  ps1: "powershell",
  pwsh: "powershell",
  powershell: "powershell",
  yml: "yaml",
  yaml: "yaml",
  json: "json",
  jsonc: "json",
  html: "html",
  htm: "html",
  vue: "html",
  xml: "xml",
  svg: "xml",
  css: "css",
  scss: "scss",
  less: "less",
  sql: "sql",
  md: "markdown",
  markdown: "markdown",
  plaintext: "plaintext",
  text: "plaintext",
};

export function normalizeRelativePath(raw: string): string {
  const normalized = raw
    .replace(/\\/g, "/")
    .replace(/^(?:\.\/)+/, "")
    .replace(/^\/+/, "");
  return normalized;
}

export function fileBaseName(path: string): string {
  const normalized = normalizeRelativePath(path);
  const slashIndex = normalized.lastIndexOf("/");
  return slashIndex >= 0 ? normalized.slice(slashIndex + 1) : normalized;
}

export function fileParentDir(path: string): string {
  const normalized = normalizeRelativePath(path);
  const slashIndex = normalized.lastIndexOf("/");
  return slashIndex >= 0 ? normalized.slice(0, slashIndex) : "";
}

export function fileExtension(path: string): string {
  const name = fileBaseName(path).toLowerCase();
  const dotIndex = name.lastIndexOf(".");
  return dotIndex > 0 ? name.slice(dotIndex) : "";
}

export function isMarkdownPath(path: string): boolean {
  return MARKDOWN_EXTENSIONS.has(fileExtension(path));
}

export function isImagePath(path: string): boolean {
  return IMAGE_EXTENSIONS.has(fileExtension(path));
}

export function isSvgPath(path: string): boolean {
  return fileExtension(path) === ".svg";
}

export function isPreviewablePath(path: string): boolean {
  return isMarkdownPath(path) || isSvgPath(path);
}

function hasControlChars(text: string): boolean {
  for (let i = 0; i < text.length; i += 1) {
    if (text.charCodeAt(i) < 32) {
      return true;
    }
  }
  return false;
}

export function resolveRelativeAssetPath(baseFilePath: string, rawHref: string): string | null {
  const trimmed = rawHref.trim();
  if (!trimmed) {
    return null;
  }
  const withoutHash = trimmed.split("#", 1)[0];
  const withoutQuery = withoutHash.split("?", 1)[0].trim();
  if (!withoutQuery) {
    return null;
  }

  let decoded = withoutQuery;
  try {
    decoded = decodeURIComponent(withoutQuery);
  } catch {
    decoded = withoutQuery;
  }

  if (
    !decoded ||
    hasControlChars(decoded) ||
    /^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(decoded) ||
    decoded.startsWith("/") ||
    decoded.startsWith("\\")
  ) {
    return null;
  }

  const normalizedHref = decoded.replace(/\\/g, "/");
  const baseDir = fileParentDir(baseFilePath);
  const joined = baseDir ? `${baseDir}/${normalizedHref}` : normalizedHref;
  const segments: string[] = [];

  for (const part of joined.split("/")) {
    if (!part || part === ".") {
      continue;
    }
    if (part === "..") {
      if (segments.length === 0) {
        return null;
      }
      segments.pop();
    } else {
      segments.push(part);
    }
  }

  if (segments.length === 0 || segments.some((segment) => segment.toLowerCase() === ".git")) {
    return null;
  }
  return segments.join("/");
}

export function parseMarkdownLineFragment(href: string): { line: number; column?: number } | null {
  const hashIndex = href.indexOf("#");
  if (hashIndex < 0) {
    return null;
  }
  const fragment = href.slice(hashIndex + 1).trim();
  const match = /^L(\d+)(?:C(\d+))?(?:-L?\d+(?:C\d+)?)?$/i.exec(fragment);
  if (!match) {
    return null;
  }
  const line = Number(match[1]);
  const column = match[2] ? Number(match[2]) : undefined;
  if (!Number.isInteger(line) || line < 1 || line > 1_000_000) {
    return null;
  }
  if (column !== undefined && (!Number.isInteger(column) || column < 1 || column > 100_000)) {
    return null;
  }
  return column !== undefined ? { line, column } : { line };
}

export function inferLanguageFromPath(path: string, hint?: string | null): string {
  const normalizedHint = hint?.trim().toLowerCase();
  if (normalizedHint) {
    const mapped = HINT_ALIAS_MAP[normalizedHint];
    if (mapped) {
      return mapped;
    }
    if (Object.values(EXTENSION_LANGUAGE_MAP).includes(normalizedHint)) {
      return normalizedHint;
    }
  }
  const name = fileBaseName(path).toLowerCase();
  if (name === "dockerfile" || name.startsWith("dockerfile.")) {
    return "dockerfile";
  }
  if (name === "makefile" || name === "gnumakefile") {
    return "plaintext";
  }
  return EXTENSION_LANGUAGE_MAP[fileExtension(path)] ?? "plaintext";
}

const LANGUAGE_DISPLAY_NAMES: Readonly<Record<string, string>> = {
  typescript: "TypeScript",
  javascript: "JavaScript",
  python: "Python",
  markdown: "Markdown",
  json: "JSON",
  yaml: "YAML",
  html: "HTML",
  css: "CSS",
  scss: "SCSS",
  less: "Less",
  xml: "XML",
  sql: "SQL",
  ini: "INI",
  toml: "TOML",
  dotenv: "ENV",
  go: "Go",
  rust: "Rust",
  java: "Java",
  kotlin: "Kotlin",
  c: "C",
  cpp: "C++",
  csharp: "C#",
  shell: "Shell",
  powershell: "PowerShell",
  bat: "Batch",
  dockerfile: "Dockerfile",
  makefile: "Makefile",
  plaintext: "Plain Text",
};

export function formatLanguageLabel(path: string, hint?: string | null): string {
  const name = fileBaseName(path).toLowerCase();
  const ext = fileExtension(path);
  const imageLabel = IMAGE_DISPLAY_NAMES[ext];
  if (imageLabel) {
    return imageLabel;
  }
  if (ext === ".vue") {
    return "Vue";
  }
  if (ext === ".toml") {
    return "TOML";
  }
  if (name === ".env" || name.startsWith(".env.")) {
    return "ENV";
  }
  if (name === "makefile" || name === "gnumakefile") {
    return "Makefile";
  }
  const lang = inferLanguageFromPath(path, hint);
  return LANGUAGE_DISPLAY_NAMES[lang] ?? lang.charAt(0).toUpperCase() + lang.slice(1);
}

export function makeTabKey(rootId: string, path: string, viewKind: WorkspaceTabViewKind): string {
  return `${rootId}\0${normalizeRelativePath(path)}\0${viewKind}`;
}

export function makeCommitDiffTabKey(
  rootId: string,
  commitSha: string,
  path: string,
  parentIndex?: number,
): string {
  const baseKey = `${rootId}\0${commitSha.trim()}\0${normalizeRelativePath(path)}\0commit-diff`;
  if (parentIndex !== undefined && Number.isInteger(parentIndex) && parentIndex > 0) {
    return `${baseKey}\0p${parentIndex}`;
  }
  return baseKey;
}

export function makeCommitFileTabKey(rootId: string, commitSha: string, path: string): string {
  return `${rootId}\0${commitSha.trim()}\0${normalizeRelativePath(path)}\0commit-file`;
}

export function makeCommitCompareDiffTabKey(
  rootId: string,
  baseSha: string,
  headKey: string,
  path: string,
): string {
  return `${rootId}\0${baseSha.trim()}\0${headKey.trim()}\0${normalizeRelativePath(path)}\0commit-compare-diff`;
}

export function makeStashDiffTabKey(rootId: string, stashIndex: number, path: string): string {
  const safeIndex = Number.isInteger(stashIndex) && stashIndex >= 0 ? stashIndex : 0;
  return `${rootId}\0stash@${safeIndex}\0${normalizeRelativePath(path)}\0stash-diff`;
}

export function makeDirKey(rootId: string, path: string): string {
  return `${rootId}\0${normalizeRelativePath(path)}`;
}

export function shortRootBadge(
  root:
    | Pick<WorkspaceRoot, "kind" | "label" | "channelName">
    | { kind: string; label: string; channelName?: string | null },
  mainFallbackLabel = "Main",
): string {
  if (root.kind === "main") {
    return mainFallbackLabel;
  }
  const raw = (root.channelName || root.label || "").trim();
  if (!raw) {
    return "WT";
  }
  return raw.length > 14 ? `${raw.slice(0, 12)}…` : raw;
}

export function formatFileSize(bytes: number | null | undefined): string {
  if (typeof bytes !== "number" || !Number.isFinite(bytes) || bytes < 0) {
    return "0 B";
  }
  if (bytes < 1024) {
    return `${Math.round(bytes)} B`;
  }
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1)} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function formatStatusLetter(status: string): string {
  const upper = status.trim().toUpperCase();
  if (!upper) {
    return "M";
  }
  if (upper === "?" || upper === "??" || upper === "UNTRACKED" || upper === "U") {
    return "U";
  }
  if (upper.startsWith("A")) {
    return "A";
  }
  if (upper.startsWith("D")) {
    return "D";
  }
  if (upper.startsWith("R")) {
    return "R";
  }
  if (upper.startsWith("C")) {
    return "C";
  }
  if (upper.startsWith("M")) {
    return "M";
  }
  return upper[0];
}

export function statusTone(
  status: string,
): "modified" | "added" | "deleted" | "renamed" | "untracked" {
  const letter = formatStatusLetter(status);
  if (letter === "A") {
    return "added";
  }
  if (letter === "D") {
    return "deleted";
  }
  if (letter === "R" || letter === "C") {
    return "renamed";
  }
  if (letter === "U") {
    return "untracked";
  }
  return "modified";
}

export function summarizeRootChanges(rootChanges: Pick<WorkspaceRootChanges, "files">): {
  count: number;
  insertions: number;
  deletions: number;
} {
  let insertions = 0;
  let deletions = 0;
  for (const file of rootChanges.files) {
    if (typeof file.insertions === "number" && Number.isFinite(file.insertions)) {
      insertions += file.insertions;
    }
    if (typeof file.deletions === "number" && Number.isFinite(file.deletions)) {
      deletions += file.deletions;
    }
  }
  return {
    count: rootChanges.files.length,
    insertions,
    deletions,
  };
}
