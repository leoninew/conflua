import {
  highlightEscapedText,
  type HighlightKeywordInput,
} from "@/domains/room/roomSearchHighlight";

export type CodeTokenKind =
  | "plain"
  | "comment"
  | "string"
  | "number"
  | "keyword"
  | "type"
  | "property"
  | "flag"
  | "diff-add"
  | "diff-del"
  | "diff-hunk";

export interface CodeHighlightOptions {
  highlightKeyword?: HighlightKeywordInput;
  escapeHtml: (raw: string) => string;
}

const LANGUAGE_ALIASES: Readonly<Record<string, string>> = {
  ts: "ts",
  typescript: "ts",
  tsx: "tsx",
  js: "js",
  javascript: "js",
  mjs: "js",
  cjs: "js",
  jsx: "jsx",
  py: "python",
  python: "python",
  go: "go",
  golang: "go",
  rs: "rust",
  rust: "rust",
  java: "java",
  kt: "kotlin",
  kotlin: "kotlin",
  c: "c",
  h: "c",
  cpp: "cpp",
  "c++": "cpp",
  cc: "cpp",
  cxx: "cpp",
  hpp: "cpp",
  sql: "sql",
  postgres: "sql",
  postgresql: "sql",
  mysql: "sql",
  sqlite: "sql",
  sh: "bash",
  bash: "bash",
  zsh: "bash",
  shell: "bash",
  shellscript: "bash",
  console: "bash",
  ps1: "powershell",
  pwsh: "powershell",
  powershell: "powershell",
  json: "json",
  jsonc: "json",
  yml: "yaml",
  yaml: "yaml",
  html: "html",
  htm: "html",
  vue: "html",
  xml: "xml",
  svg: "xml",
  css: "css",
  scss: "css",
  less: "css",
  diff: "diff",
  patch: "diff",
  md: "markdown",
  markdown: "markdown",
};

const JS_TS_KEYWORDS = new Set([
  "as",
  "async",
  "await",
  "break",
  "case",
  "catch",
  "class",
  "const",
  "continue",
  "debugger",
  "default",
  "delete",
  "do",
  "else",
  "enum",
  "export",
  "extends",
  "false",
  "finally",
  "for",
  "from",
  "function",
  "if",
  "implements",
  "import",
  "in",
  "instanceof",
  "interface",
  "let",
  "new",
  "null",
  "of",
  "package",
  "private",
  "protected",
  "public",
  "readonly",
  "return",
  "satisfies",
  "static",
  "super",
  "switch",
  "this",
  "throw",
  "true",
  "try",
  "type",
  "typeof",
  "undefined",
  "var",
  "void",
  "while",
  "with",
  "yield",
]);

const PYTHON_KEYWORDS = new Set([
  "and",
  "as",
  "assert",
  "async",
  "await",
  "break",
  "class",
  "continue",
  "def",
  "del",
  "elif",
  "else",
  "except",
  "False",
  "finally",
  "for",
  "from",
  "global",
  "if",
  "import",
  "in",
  "is",
  "lambda",
  "match",
  "case",
  "None",
  "nonlocal",
  "not",
  "or",
  "pass",
  "raise",
  "return",
  "True",
  "try",
  "while",
  "with",
  "yield",
]);

const GO_KEYWORDS = new Set([
  "break",
  "case",
  "chan",
  "const",
  "continue",
  "default",
  "defer",
  "else",
  "fallthrough",
  "false",
  "for",
  "func",
  "go",
  "goto",
  "if",
  "import",
  "interface",
  "iota",
  "map",
  "nil",
  "package",
  "range",
  "return",
  "select",
  "struct",
  "switch",
  "true",
  "type",
  "var",
]);

const RUST_KEYWORDS = new Set([
  "as",
  "async",
  "await",
  "break",
  "const",
  "continue",
  "crate",
  "dyn",
  "else",
  "enum",
  "extern",
  "false",
  "fn",
  "for",
  "if",
  "impl",
  "in",
  "let",
  "loop",
  "match",
  "mod",
  "move",
  "mut",
  "pub",
  "ref",
  "return",
  "self",
  "Self",
  "static",
  "struct",
  "super",
  "trait",
  "true",
  "type",
  "unsafe",
  "use",
  "where",
  "while",
]);

const JAVA_KOTLIN_KEYWORDS = new Set([
  "abstract",
  "as",
  "break",
  "case",
  "catch",
  "class",
  "companion",
  "const",
  "continue",
  "data",
  "default",
  "do",
  "else",
  "enum",
  "extends",
  "false",
  "final",
  "finally",
  "for",
  "fun",
  "if",
  "implements",
  "import",
  "in",
  "interface",
  "internal",
  "is",
  "lateinit",
  "new",
  "null",
  "object",
  "open",
  "override",
  "package",
  "private",
  "protected",
  "public",
  "return",
  "sealed",
  "static",
  "super",
  "suspend",
  "switch",
  "this",
  "throw",
  "throws",
  "true",
  "try",
  "val",
  "var",
  "void",
  "when",
  "while",
]);

const CPP_KEYWORDS = new Set([
  "alignas",
  "alignof",
  "auto",
  "break",
  "case",
  "catch",
  "class",
  "const",
  "constexpr",
  "continue",
  "default",
  "delete",
  "do",
  "else",
  "enum",
  "explicit",
  "extern",
  "false",
  "for",
  "friend",
  "goto",
  "if",
  "inline",
  "namespace",
  "new",
  "noexcept",
  "nullptr",
  "operator",
  "override",
  "private",
  "protected",
  "public",
  "return",
  "sizeof",
  "static",
  "struct",
  "switch",
  "template",
  "this",
  "throw",
  "true",
  "try",
  "typedef",
  "typename",
  "union",
  "using",
  "virtual",
  "void",
  "volatile",
  "while",
]);

const SQL_KEYWORDS = new Set([
  "ALL",
  "ALTER",
  "AND",
  "AS",
  "ASC",
  "BEGIN",
  "BETWEEN",
  "BY",
  "CASE",
  "COMMIT",
  "CREATE",
  "DELETE",
  "DESC",
  "DISTINCT",
  "DROP",
  "ELSE",
  "END",
  "EXISTS",
  "FALSE",
  "FOREIGN",
  "FROM",
  "GROUP",
  "HAVING",
  "IN",
  "INDEX",
  "INNER",
  "INSERT",
  "INTO",
  "IS",
  "JOIN",
  "KEY",
  "LEFT",
  "LIKE",
  "LIMIT",
  "NOT",
  "NULL",
  "OFFSET",
  "ON",
  "OR",
  "ORDER",
  "OUTER",
  "PRIMARY",
  "REFERENCES",
  "RETURNING",
  "RIGHT",
  "ROLLBACK",
  "SELECT",
  "SET",
  "TABLE",
  "THEN",
  "TRUE",
  "UNION",
  "UPDATE",
  "VALUES",
  "VIEW",
  "WHEN",
  "WHERE",
  "WITH",
]);

const SQL_TYPES = new Set([
  "BIGINT",
  "BLOB",
  "BOOL",
  "BOOLEAN",
  "CHAR",
  "DATE",
  "DATETIME",
  "DECIMAL",
  "DOUBLE",
  "FLOAT",
  "INT",
  "INTEGER",
  "JSON",
  "JSONB",
  "NUMERIC",
  "REAL",
  "SMALLINT",
  "TEXT",
  "TIMESTAMP",
  "UUID",
  "VARCHAR",
]);

const SHELL_KEYWORDS = new Set([
  "begin",
  "break",
  "case",
  "catch",
  "cd",
  "continue",
  "do",
  "done",
  "echo",
  "elif",
  "else",
  "end",
  "esac",
  "exit",
  "export",
  "fi",
  "finally",
  "for",
  "function",
  "if",
  "in",
  "local",
  "param",
  "process",
  "readonly",
  "return",
  "source",
  "sudo",
  "then",
  "throw",
  "try",
  "while",
]);

const BUILTIN_TYPES = new Set([
  "any",
  "Array",
  "bool",
  "boolean",
  "byte",
  "char",
  "dict",
  "double",
  "Error",
  "f32",
  "f64",
  "float",
  "float32",
  "float64",
  "i16",
  "i32",
  "i64",
  "i8",
  "int",
  "int16",
  "int32",
  "int64",
  "int8",
  "list",
  "long",
  "Map",
  "never",
  "number",
  "Object",
  "Option",
  "Promise",
  "Record",
  "Result",
  "rune",
  "Set",
  "short",
  "size_t",
  "str",
  "string",
  "String",
  "tuple",
  "u16",
  "u32",
  "u64",
  "u8",
  "uint",
  "uint16",
  "uint32",
  "uint64",
  "uint8",
  "unknown",
  "unsigned",
  "usize",
  "Vec",
]);

/** Normalize common code-fence language tags into canonical short names. */
export function normalizeCodeLanguage(raw: string): string {
  const cleaned = raw.trim().toLowerCase();
  if (!cleaned) {
    return "";
  }
  const aliased = LANGUAGE_ALIASES[cleaned];
  if (aliased) {
    return aliased;
  }
  const safe = cleaned.replace(/[^a-z0-9_+-]/g, "").slice(0, 24);
  return safe;
}

function renderToken(text: string, kind: CodeTokenKind, options: CodeHighlightOptions): string {
  if (!text) {
    return "";
  }
  const highlighted = highlightEscapedText(
    text,
    options.highlightKeyword ?? "",
    options.escapeHtml,
  );
  if (kind === "plain") {
    return highlighted;
  }
  return `<span class="code-tok-${kind}">${highlighted}</span>`;
}

function scanQuoted(code: string, start: number, quote: string): number {
  let index = start + 1;
  while (index < code.length) {
    const ch = code[index];
    if (ch === "\\" && quote !== "`") {
      index += 2;
      continue;
    }
    if (ch === "\\" && quote === "`") {
      index += 2;
      continue;
    }
    if (ch === quote) {
      return index + 1;
    }
    if (ch === "\n" && quote !== "`") {
      return index;
    }
    index += 1;
  }
  return code.length;
}

function scanTripleQuoted(code: string, start: number, quote: string): number {
  const marker = quote.repeat(3);
  let index = start + 3;
  while (index < code.length) {
    if (code[index] === "\\") {
      index += 2;
      continue;
    }
    if (code.startsWith(marker, index)) {
      return index + 3;
    }
    index += 1;
  }
  return code.length;
}

function scanLineComment(code: string, start: number): number {
  const newline = code.indexOf("\n", start);
  return newline < 0 ? code.length : newline;
}

function scanBlockComment(code: string, start: number): number {
  const close = code.indexOf("*/", start + 2);
  return close < 0 ? code.length : close + 2;
}

const MAX_HIGHLIGHT_CODE_LENGTH = 40 * 1024;
const NUMBER_RE =
  /(?:0[xX][0-9a-fA-F_]+|0[bB][01_]+|0[oO][0-7_]+|\d[\d_]*(?:\.[\d_]+)?(?:[eE][+-]?\d+)?[nLuUfF]*)/y;
const SHELL_VAR_RE = /\$(?:\{[A-Za-z0-9_:]+\}|[A-Za-z_][A-Za-z0-9_:]*)/y;
const SHELL_FLAG_RE = /--?[A-Za-z0-9][A-Za-z0-9_-]*/y;
const MARKUP_TAG_RE = /<\/?([A-Za-z][A-Za-z0-9:.-]*)/y;
const MARKUP_ATTR_RE = /([A-Za-z_:][A-Za-z0-9_.:-]*)(?=\s*=)/y;
const CSS_AT_RE = /@[A-Za-z-]+/y;
const CSS_HEX_RE = /#[0-9a-fA-F]{3,8}\b/y;
const CSS_NUM_RE = /\d+(?:\.\d+)?(?:px|rem|em|vh|vw|dvh|dvw|%|ms|s|deg|fr)?/y;
const CSS_PROP_RE = /([a-z-]+)(?=\s*:)/y;

function matchSticky(regex: RegExp, input: string, index: number): RegExpExecArray | null {
  regex.lastIndex = index;
  return regex.exec(input);
}

function scanNumber(code: string, start: number): number {
  const matched = matchSticky(NUMBER_RE, code, start);
  return matched ? start + matched[0].length : start + 1;
}

function isIdentStart(ch: string): boolean {
  return (ch >= "A" && ch <= "Z") || (ch >= "a" && ch <= "z") || ch === "_" || ch === "$";
}

function isIdentPart(ch: string): boolean {
  return isIdentStart(ch) || (ch >= "0" && ch <= "9");
}

function scanIdent(code: string, start: number): number {
  let index = start + 1;
  while (index < code.length && isIdentPart(code[index])) {
    index += 1;
  }
  return index;
}

function hasTrailingColon(code: string, afterIdent: number): boolean {
  let index = afterIdent;
  while (index < code.length && (code[index] === " " || code[index] === "\t")) {
    index += 1;
  }
  if (code[index] === ":") {
    return code[index + 1] !== ":";
  }
  return false;
}

function highlightDiff(code: string, options: CodeHighlightOptions): string {
  const lines = code.split("\n");
  return lines
    .map((line) => {
      if (line.startsWith("@@")) {
        return renderToken(line, "diff-hunk", options);
      }
      if (
        line.startsWith("diff --git") ||
        line.startsWith("index ") ||
        line.startsWith("+++") ||
        line.startsWith("---")
      ) {
        return renderToken(line, "comment", options);
      }
      if (line.startsWith("+")) {
        return renderToken(line, "diff-add", options);
      }
      if (line.startsWith("-")) {
        return renderToken(line, "diff-del", options);
      }
      return renderToken(line, "plain", options);
    })
    .join("\n");
}

function highlightJson(code: string, options: CodeHighlightOptions): string {
  const out: string[] = [];
  let plainStart = 0;
  let index = 0;

  const flushPlain = (end: number) => {
    if (end > plainStart) {
      out.push(renderToken(code.slice(plainStart, end), "plain", options));
    }
  };

  while (index < code.length) {
    const ch = code[index];
    if (ch === "/" && code[index + 1] === "/") {
      flushPlain(index);
      const end = scanLineComment(code, index);
      out.push(renderToken(code.slice(index, end), "comment", options));
      index = end;
      plainStart = end;
      continue;
    }
    if (ch === "/" && code[index + 1] === "*") {
      flushPlain(index);
      const end = scanBlockComment(code, index);
      out.push(renderToken(code.slice(index, end), "comment", options));
      index = end;
      plainStart = end;
      continue;
    }
    if (ch === '"') {
      flushPlain(index);
      const end = scanQuoted(code, index, '"');
      const kind: CodeTokenKind = hasTrailingColon(code, end) ? "property" : "string";
      out.push(renderToken(code.slice(index, end), kind, options));
      index = end;
      plainStart = end;
      continue;
    }
    if (
      (ch >= "0" && ch <= "9") ||
      (ch === "-" && code[index + 1] >= "0" && code[index + 1] <= "9")
    ) {
      const prev = index > 0 ? code[index - 1] : "";
      if (!prev || !isIdentPart(prev)) {
        flushPlain(index);
        const start = ch === "-" ? index + 1 : index;
        const numEnd = scanNumber(code, start);
        out.push(renderToken(code.slice(index, numEnd), "number", options));
        index = numEnd;
        plainStart = numEnd;
        continue;
      }
    }
    if (isIdentStart(ch)) {
      const end = scanIdent(code, index);
      const word = code.slice(index, end);
      if (word === "true" || word === "false" || word === "null") {
        flushPlain(index);
        out.push(renderToken(word, "keyword", options));
        index = end;
        plainStart = end;
        continue;
      }
      index = end;
      continue;
    }
    index += 1;
  }
  flushPlain(code.length);
  return out.join("");
}

function highlightYaml(code: string, options: CodeHighlightOptions): string {
  const lines = code.split("\n");
  return lines
    .map((line) => {
      const commentIdx = findYamlCommentIndex(line);
      const body = commentIdx >= 0 ? line.slice(0, commentIdx) : line;
      const comment = commentIdx >= 0 ? line.slice(commentIdx) : "";
      const keyMatch = /^(\s*(?:-\s+)?)([A-Za-z0-9_.-]+)(\s*:)(.*)$/.exec(body);
      let bodyHtml: string;
      if (keyMatch) {
        const [, prefix, prop, colon, rest] = keyMatch;
        bodyHtml =
          renderToken(prefix, "plain", options) +
          renderToken(prop, "property", options) +
          renderToken(colon, "plain", options) +
          highlightYamlValue(rest, options);
      } else {
        bodyHtml = highlightYamlValue(body, options);
      }
      return bodyHtml + (comment ? renderToken(comment, "comment", options) : "");
    })
    .join("\n");
}

function findYamlCommentIndex(line: string): number {
  let quote: string | null = null;
  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i];
    if (quote) {
      if (ch === "\\" && quote === '"') {
        i += 1;
      } else if (ch === quote) {
        quote = null;
      }
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
      continue;
    }
    if (ch === "#" && (i === 0 || /\s/.test(line[i - 1]))) {
      return i;
    }
  }
  return -1;
}

function highlightYamlValue(segment: string, options: CodeHighlightOptions): string {
  const trimmed = segment.trim();
  if (!trimmed) {
    return renderToken(segment, "plain", options);
  }
  const leadingSpace = segment.slice(0, segment.indexOf(trimmed));
  const trailingSpace = segment.slice(segment.indexOf(trimmed) + trimmed.length);
  let kind: CodeTokenKind = "plain";
  if (
    (trimmed.startsWith('"') && trimmed.endsWith('"') && trimmed.length >= 2) ||
    (trimmed.startsWith("'") && trimmed.endsWith("'") && trimmed.length >= 2)
  ) {
    kind = "string";
  } else if (/^(?:true|false|null|yes|no|~)$/i.test(trimmed)) {
    kind = "keyword";
  } else if (/^-?\d+(?:\.\d+)?$/.test(trimmed)) {
    kind = "number";
  }
  return (
    renderToken(leadingSpace, "plain", options) +
    renderToken(trimmed, kind, options) +
    renderToken(trailingSpace, "plain", options)
  );
}

function highlightShell(code: string, options: CodeHighlightOptions): string {
  const out: string[] = [];
  let plainStart = 0;
  let index = 0;

  const flushPlain = (end: number) => {
    if (end > plainStart) {
      out.push(renderToken(code.slice(plainStart, end), "plain", options));
    }
  };

  while (index < code.length) {
    const ch = code[index];
    if (ch === "#" && (index === 0 || /[\s;(]/.test(code[index - 1]))) {
      flushPlain(index);
      const end = scanLineComment(code, index);
      out.push(renderToken(code.slice(index, end), "comment", options));
      index = end;
      plainStart = end;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === "`") {
      flushPlain(index);
      const end = scanQuoted(code, index, ch);
      out.push(renderToken(code.slice(index, end), "string", options));
      index = end;
      plainStart = end;
      continue;
    }
    if (ch === "$") {
      const varMatch = matchSticky(SHELL_VAR_RE, code, index);
      if (varMatch) {
        flushPlain(index);
        out.push(renderToken(varMatch[0], "property", options));
        index += varMatch[0].length;
        plainStart = index;
        continue;
      }
    }
    if (ch === "-" && (index === 0 || /\s/.test(code[index - 1]))) {
      const flagMatch = matchSticky(SHELL_FLAG_RE, code, index);
      if (flagMatch) {
        flushPlain(index);
        out.push(renderToken(flagMatch[0], "flag", options));
        index += flagMatch[0].length;
        plainStart = index;
        continue;
      }
    }
    if (ch >= "0" && ch <= "9" && (index === 0 || !isIdentPart(code[index - 1]))) {
      flushPlain(index);
      const end = scanNumber(code, index);
      out.push(renderToken(code.slice(index, end), "number", options));
      index = end;
      plainStart = end;
      continue;
    }
    if (isIdentStart(ch)) {
      const end = scanIdent(code, index);
      const word = code.slice(index, end);
      if (SHELL_KEYWORDS.has(word) && (index === 0 || !isIdentPart(code[index - 1]))) {
        flushPlain(index);
        out.push(renderToken(word, "keyword", options));
        index = end;
        plainStart = end;
        continue;
      }
      index = end;
      continue;
    }
    index += 1;
  }
  flushPlain(code.length);
  return out.join("");
}

function highlightMarkup(code: string, options: CodeHighlightOptions): string {
  const out: string[] = [];
  let index = 0;
  let plainStart = 0;

  const flushPlain = (end: number) => {
    if (end > plainStart) {
      out.push(renderToken(code.slice(plainStart, end), "plain", options));
    }
  };

  while (index < code.length) {
    if (code.startsWith("<!--", index)) {
      flushPlain(index);
      const close = code.indexOf("-->", index + 4);
      const end = close < 0 ? code.length : close + 3;
      out.push(renderToken(code.slice(index, end), "comment", options));
      index = end;
      plainStart = end;
      continue;
    }
    if (code[index] === "<") {
      const tagMatch = matchSticky(MARKUP_TAG_RE, code, index);
      if (tagMatch) {
        flushPlain(index);
        const prefixLen = code[index + 1] === "/" ? 2 : 1;
        out.push(renderToken(code.slice(index, index + prefixLen), "plain", options));
        out.push(renderToken(tagMatch[1], "keyword", options));
        index += tagMatch[0].length;
        while (index < code.length && code[index] !== ">") {
          const ch = code[index];
          if (ch === '"' || ch === "'") {
            const strEnd = scanQuoted(code, index, ch);
            out.push(renderToken(code.slice(index, strEnd), "string", options));
            index = strEnd;
            continue;
          }
          const attrMatch = matchSticky(MARKUP_ATTR_RE, code, index);
          if (attrMatch && (index === 0 || /\s/.test(code[index - 1]))) {
            out.push(renderToken(attrMatch[1], "property", options));
            index += attrMatch[1].length;
            continue;
          }
          out.push(renderToken(ch, "plain", options));
          index += 1;
        }
        if (index < code.length && code[index] === ">") {
          out.push(renderToken(">", "plain", options));
          index += 1;
        }
        plainStart = index;
        continue;
      }
    }
    index += 1;
  }
  flushPlain(code.length);
  return out.join("");
}

function highlightCss(code: string, options: CodeHighlightOptions): string {
  const out: string[] = [];
  let index = 0;
  let plainStart = 0;

  const flushPlain = (end: number) => {
    if (end > plainStart) {
      out.push(renderToken(code.slice(plainStart, end), "plain", options));
    }
  };

  while (index < code.length) {
    const ch = code[index];
    if (ch === "/" && code[index + 1] === "*") {
      flushPlain(index);
      const end = scanBlockComment(code, index);
      out.push(renderToken(code.slice(index, end), "comment", options));
      index = end;
      plainStart = end;
      continue;
    }
    if (ch === '"' || ch === "'") {
      flushPlain(index);
      const end = scanQuoted(code, index, ch);
      out.push(renderToken(code.slice(index, end), "string", options));
      index = end;
      plainStart = end;
      continue;
    }
    if (ch === "@") {
      const atMatch = matchSticky(CSS_AT_RE, code, index);
      if (atMatch) {
        flushPlain(index);
        out.push(renderToken(atMatch[0], "keyword", options));
        index += atMatch[0].length;
        plainStart = index;
        continue;
      }
    }
    if (ch === "#") {
      const hexMatch = matchSticky(CSS_HEX_RE, code, index);
      if (hexMatch) {
        flushPlain(index);
        out.push(renderToken(hexMatch[0], "number", options));
        index += hexMatch[0].length;
        plainStart = index;
        continue;
      }
    }
    if (ch >= "0" && ch <= "9" && (index === 0 || !isIdentPart(code[index - 1]))) {
      const numMatch = matchSticky(CSS_NUM_RE, code, index);
      if (numMatch) {
        flushPlain(index);
        out.push(renderToken(numMatch[0], "number", options));
        index += numMatch[0].length;
        plainStart = index;
        continue;
      }
    }
    if ((ch >= "a" && ch <= "z") || ch === "-") {
      const propMatch = matchSticky(CSS_PROP_RE, code, index);
      if (propMatch && (index === 0 || /[\s{;]/.test(code[index - 1]))) {
        flushPlain(index);
        out.push(renderToken(propMatch[1], "property", options));
        index += propMatch[1].length;
        plainStart = index;
        continue;
      }
    }
    index += 1;
  }
  flushPlain(code.length);
  return out.join("");
}

function resolveKeywordsForLanguage(lang: string): ReadonlySet<string> | null {
  switch (lang) {
    case "ts":
    case "tsx":
    case "js":
    case "jsx":
      return JS_TS_KEYWORDS;
    case "python":
      return PYTHON_KEYWORDS;
    case "go":
      return GO_KEYWORDS;
    case "rust":
      return RUST_KEYWORDS;
    case "java":
    case "kotlin":
      return JAVA_KOTLIN_KEYWORDS;
    case "c":
    case "cpp":
      return CPP_KEYWORDS;
    default:
      return null;
  }
}

function highlightSql(code: string, options: CodeHighlightOptions): string {
  const out: string[] = [];
  let index = 0;
  let plainStart = 0;

  const flushPlain = (end: number) => {
    if (end > plainStart) {
      out.push(renderToken(code.slice(plainStart, end), "plain", options));
    }
  };

  while (index < code.length) {
    const ch = code[index];
    if (ch === "-" && code[index + 1] === "-") {
      flushPlain(index);
      const end = scanLineComment(code, index);
      out.push(renderToken(code.slice(index, end), "comment", options));
      index = end;
      plainStart = end;
      continue;
    }
    if (ch === "/" && code[index + 1] === "*") {
      flushPlain(index);
      const end = scanBlockComment(code, index);
      out.push(renderToken(code.slice(index, end), "comment", options));
      index = end;
      plainStart = end;
      continue;
    }
    if (ch === "'" || ch === '"') {
      flushPlain(index);
      const end = scanQuoted(code, index, ch);
      out.push(renderToken(code.slice(index, end), "string", options));
      index = end;
      plainStart = end;
      continue;
    }
    if (ch >= "0" && ch <= "9" && (index === 0 || !isIdentPart(code[index - 1]))) {
      flushPlain(index);
      const end = scanNumber(code, index);
      out.push(renderToken(code.slice(index, end), "number", options));
      index = end;
      plainStart = end;
      continue;
    }
    if (isIdentStart(ch)) {
      const end = scanIdent(code, index);
      const word = code.slice(index, end);
      const upper = word.toUpperCase();
      if (SQL_KEYWORDS.has(upper)) {
        flushPlain(index);
        out.push(renderToken(word, "keyword", options));
        index = end;
        plainStart = end;
        continue;
      }
      if (SQL_TYPES.has(upper)) {
        flushPlain(index);
        out.push(renderToken(word, "type", options));
        index = end;
        plainStart = end;
        continue;
      }
      index = end;
      continue;
    }
    index += 1;
  }
  flushPlain(code.length);
  return out.join("");
}

function highlightCodeFamily(code: string, lang: string, options: CodeHighlightOptions): string {
  const keywords = resolveKeywordsForLanguage(lang);
  if (!keywords) {
    return highlightEscapedText(code, options.highlightKeyword ?? "", options.escapeHtml);
  }
  const allowHashComments = lang === "python";
  const allowBacktickStrings =
    lang === "ts" || lang === "tsx" || lang === "js" || lang === "jsx" || lang === "go";
  const allowTripleQuotes = lang === "python";

  const out: string[] = [];
  let index = 0;
  let plainStart = 0;

  const flushPlain = (end: number) => {
    if (end > plainStart) {
      out.push(renderToken(code.slice(plainStart, end), "plain", options));
    }
  };

  while (index < code.length) {
    const ch = code[index];
    if (!allowHashComments && ch === "/" && code[index + 1] === "/") {
      flushPlain(index);
      const end = scanLineComment(code, index);
      out.push(renderToken(code.slice(index, end), "comment", options));
      index = end;
      plainStart = end;
      continue;
    }
    if (!allowHashComments && ch === "/" && code[index + 1] === "*") {
      flushPlain(index);
      const end = scanBlockComment(code, index);
      out.push(renderToken(code.slice(index, end), "comment", options));
      index = end;
      plainStart = end;
      continue;
    }
    if (allowHashComments && ch === "#") {
      flushPlain(index);
      const end = scanLineComment(code, index);
      out.push(renderToken(code.slice(index, end), "comment", options));
      index = end;
      plainStart = end;
      continue;
    }
    if (
      allowTripleQuotes &&
      (ch === '"' || ch === "'") &&
      code[index + 1] === ch &&
      code[index + 2] === ch
    ) {
      flushPlain(index);
      const end = scanTripleQuoted(code, index, ch);
      out.push(renderToken(code.slice(index, end), "string", options));
      index = end;
      plainStart = end;
      continue;
    }
    if (ch === '"' || ch === "'" || (allowBacktickStrings && ch === "`")) {
      flushPlain(index);
      const end = scanQuoted(code, index, ch);
      out.push(renderToken(code.slice(index, end), "string", options));
      index = end;
      plainStart = end;
      continue;
    }
    if (ch >= "0" && ch <= "9" && (index === 0 || !isIdentPart(code[index - 1]))) {
      flushPlain(index);
      const end = scanNumber(code, index);
      out.push(renderToken(code.slice(index, end), "number", options));
      index = end;
      plainStart = end;
      continue;
    }
    if (isIdentStart(ch)) {
      const end = scanIdent(code, index);
      const word = code.slice(index, end);
      let kind: CodeTokenKind = "plain";
      if (keywords.has(word)) {
        kind = "keyword";
      } else if (BUILTIN_TYPES.has(word) || /^[A-Z][A-Za-z0-9]*$/.test(word)) {
        kind = "type";
      } else if (index > 0 && code[index - 1] === ".") {
        kind = "property";
      }
      if (kind !== "plain") {
        flushPlain(index);
        out.push(renderToken(word, kind, options));
        index = end;
        plainStart = end;
        continue;
      }
      index = end;
      continue;
    }
    index += 1;
  }
  flushPlain(code.length);
  return out.join("");
}

/**
 * Highlight code into safe HTML spans while applying orthogonal search-keyword `<mark>` highlighting
 * per plaintext token before wrapping in `<span class="code-tok-*">`.
 */
export function highlightCodeHtml(
  code: string,
  lang: string,
  options: CodeHighlightOptions,
): string {
  const normalized = normalizeCodeLanguage(lang);
  if (!normalized || code.length > MAX_HIGHLIGHT_CODE_LENGTH) {
    return highlightEscapedText(code, options.highlightKeyword ?? "", options.escapeHtml);
  }
  switch (normalized) {
    case "diff":
      return highlightDiff(code, options);
    case "json":
      return highlightJson(code, options);
    case "yaml":
      return highlightYaml(code, options);
    case "bash":
    case "powershell":
      return highlightShell(code, options);
    case "html":
    case "xml":
      return highlightMarkup(code, options);
    case "css":
      return highlightCss(code, options);
    case "sql":
      return highlightSql(code, options);
    default:
      return highlightCodeFamily(code, normalized, options);
  }
}
