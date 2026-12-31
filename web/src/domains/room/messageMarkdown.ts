import MarkdownIt from "markdown-it";
import { highlightCodeHtml, normalizeCodeLanguage } from "@/domains/room/codeHighlight";
import { skillAt } from "@/domains/room/inlineSkills";
import {
  highlightEscapedText,
  normalizeHighlightTerms,
  type HighlightKeywordInput,
} from "@/domains/room/roomSearchHighlight";
import { skillIcon } from "@/domains/room/skillIcon";
import { isImagePath, resolveRelativeAssetPath } from "@/domains/workspace/workspacePaths";
import { isDesktopShell, resolveRemoteApiUrl } from "@/services/remoteContext";
import type { CapabilityReference, SkillReference } from "@/services/roomApi";
import { buildWorkspaceRawUrl } from "@/services/workspaceFilesApi";

export type WorkspaceFileReference = {
  path: string;
  line?: number;
  column?: number;
};

export type WorkspaceImageContext = {
  roomId: string;
  rootId: string;
};

type MessageEnvironment = {
  skills: Map<string, SkillReference>;
  skillDescriptions: ReadonlyMap<string, string>;
  renderedSkills: Set<string>;
  imageFailureText: string;
  highlightKeyword: readonly string[];
  copyCodeLabel: string;
  copyCodeAriaLabel: string;
  enableWorkspaceFileLinks: boolean;
  workspaceImageContext?: WorkspaceImageContext;
};

const KNOWN_FILE_EXTENSIONS = new Set([
  "ts",
  "mts",
  "cts",
  "tsx",
  "js",
  "mjs",
  "cjs",
  "jsx",
  "vue",
  "svelte",
  "html",
  "htm",
  "xml",
  "svg",
  "css",
  "scss",
  "less",
  "json",
  "jsonc",
  "yaml",
  "yml",
  "toml",
  "ini",
  "cfg",
  "conf",
  "env",
  "py",
  "pyi",
  "go",
  "rs",
  "java",
  "kt",
  "kts",
  "c",
  "h",
  "cpp",
  "cc",
  "cxx",
  "hpp",
  "cs",
  "fs",
  "rb",
  "php",
  "swift",
  "sql",
  "sh",
  "bash",
  "zsh",
  "ps1",
  "psm1",
  "bat",
  "cmd",
  "md",
  "mdx",
  "markdown",
  "txt",
  "log",
  "csv",
  "lock",
  "proto",
  "graphql",
  "gql",
  "tf",
]);

const KNOWN_EXTENSIONLESS_NAMES = new Set([
  "Makefile",
  "Dockerfile",
  "LICENSE",
  "README",
  "Procfile",
  "Gemfile",
]);

const FORBIDDEN_PATH_CHARS = /[\0<>\"'`*|;=()\[\]{}$%!~@&,]/;
const PROTOCOL_PREFIX = /^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//;
const WINDOWS_DRIVE_PREFIX = /^[a-zA-Z]:[\\/]/;

function hasControlChars(value: string): boolean {
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code < 32 || code === 127) {
      return true;
    }
  }
  return false;
}

export type ParseWorkspaceFileReferenceOptions = {
  allowBareFileName?: boolean;
  decodePercent?: boolean;
};

function hasUnsafePathPrefix(value: string): boolean {
  return (
    PROTOCOL_PREFIX.test(value) ||
    value.toLowerCase().startsWith("mailto:") ||
    value.startsWith("/") ||
    value.startsWith("\\") ||
    value.startsWith("#") ||
    value.startsWith("-") ||
    WINDOWS_DRIVE_PREFIX.test(value)
  );
}

export function parseWorkspaceFileReference(
  raw: string,
  options: ParseWorkspaceFileReferenceOptions = {},
): WorkspaceFileReference | null {
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length > 240 || /\s/.test(trimmed)) {
    return null;
  }
  if (hasUnsafePathPrefix(trimmed)) {
    return null;
  }

  let candidate = trimmed;
  let line: number | undefined;
  let column: number | undefined;

  const hashLineMatch = /^([^#]+)#L(\d+)(?:C(\d+))?(?:-L?\d+(?:C\d+)?)?$/i.exec(candidate);
  if (hashLineMatch) {
    candidate = hashLineMatch[1];
    line = Number(hashLineMatch[2]);
    if (hashLineMatch[3]) {
      column = Number(hashLineMatch[3]);
    }
  } else {
    const colonLineMatch = /^(.+?):(\d+)(?::(\d+))?$/.exec(candidate);
    if (colonLineMatch) {
      candidate = colonLineMatch[1];
      line = Number(colonLineMatch[2]);
      if (colonLineMatch[3]) {
        column = Number(colonLineMatch[3]);
      }
    }
  }

  if (line !== undefined && (!Number.isInteger(line) || line < 1 || line > 1_000_000)) {
    return null;
  }
  if (column !== undefined && (!Number.isInteger(column) || column < 1 || column > 100_000)) {
    return null;
  }

  if (options.decodePercent) {
    try {
      candidate = decodeURIComponent(candidate);
    } catch {
      return null;
    }
    if (!candidate || candidate.length > 240 || hasUnsafePathPrefix(candidate)) {
      return null;
    }
  }

  if (hasControlChars(candidate) || FORBIDDEN_PATH_CHARS.test(candidate)) {
    return null;
  }

  const hasPathSeparator = candidate.includes("/") || candidate.includes("\\");
  if (!hasPathSeparator && !options.allowBareFileName) {
    return null;
  }

  const normalized = candidate.replace(/\\/g, "/").replace(/^(?:\.\/)+/, "");
  if (!normalized || normalized.endsWith("/") || normalized.includes(":")) {
    return null;
  }

  const segments = normalized.split("/");
  if (segments.some((seg) => !seg || seg === "." || seg === "..")) {
    return null;
  }
  if (segments.some((seg) => seg.toLowerCase() === ".git")) {
    return null;
  }

  const baseName = segments[segments.length - 1];
  const hasSlash = segments.length > 1;
  const dotIndex = baseName.lastIndexOf(".");
  if (dotIndex > 0) {
    const ext = baseName.slice(dotIndex + 1).toLowerCase();
    if (!KNOWN_FILE_EXTENSIONS.has(ext) && !(hasSlash && /^[a-z0-9]{1,8}$/.test(ext))) {
      return null;
    }
  } else if (!KNOWN_EXTENSIONLESS_NAMES.has(baseName)) {
    return null;
  }

  return {
    path: normalized,
    ...(line !== undefined ? { line } : {}),
    ...(column !== undefined ? { column } : {}),
  };
}

function buildWorkspaceAttrs(ref: WorkspaceFileReference): string {
  const pathAttr = `data-workspace-file-path="${markdown.utils.escapeHtml(ref.path)}"`;
  const lineAttr = ref.line !== undefined ? ` data-workspace-file-line="${ref.line}"` : "";
  const colAttr = ref.column !== undefined ? ` data-workspace-file-column="${ref.column}"` : "";
  return `${pathAttr}${lineAttr}${colAttr}`;
}

const markdown = new MarkdownIt({ breaks: true });

function renderCodeContainer(
  lang: string,
  codeHtml: string,
  codeAttrs: string,
  preAttrs: string,
  env?: MessageEnvironment,
): string {
  const escapedLang = markdown.utils.escapeHtml(lang);
  const copyLabel = markdown.utils.escapeHtml(env?.copyCodeLabel || "Copy");
  const copyAria = markdown.utils.escapeHtml(
    env?.copyCodeAriaLabel || env?.copyCodeLabel || "Copy",
  );
  return (
    `<div class="message-code-block" data-code-lang="${escapedLang}">` +
    `<div class="message-code-header">` +
    `<span class="message-code-lang">${escapedLang}</span>` +
    `<button type="button" class="message-code-copy" data-code-copy="true" aria-label="${copyAria}">` +
    `<span class="message-code-copy-label">${copyLabel}</span>` +
    `</button>` +
    `</div>` +
    `<pre${preAttrs}><code${codeAttrs}>${codeHtml}</code></pre>` +
    `</div>\n`
  );
}

markdown.renderer.rules.link_open = (tokens, index, options, environment, renderer) => {
  const token = tokens[index];
  const env = environment as MessageEnvironment | undefined;
  const rawHref = token.attrGet("href");
  const href = typeof rawHref === "string" ? rawHref : "";
  if (env?.enableWorkspaceFileLinks) {
    const fileRef = parseWorkspaceFileReference(href, {
      allowBareFileName: true,
      decodePercent: true,
    });
    if (fileRef) {
      token.attrJoin("class", "message-workspace-file-link");
      token.attrSet("data-workspace-file-path", fileRef.path);
      if (fileRef.line !== undefined) {
        token.attrSet("data-workspace-file-line", String(fileRef.line));
      }
      if (fileRef.column !== undefined) {
        token.attrSet("data-workspace-file-column", String(fileRef.column));
      }
      return renderer.renderToken(tokens, index, options);
    }
  }
  if (isDesktopShell()) {
    token.attrSet("target", "_blank");
    token.attrSet("rel", "noopener noreferrer");
  }
  return renderer.renderToken(tokens, index, options);
};
const renderImage = markdown.renderer.rules.image!;
markdown.renderer.rules.image = (tokens, index, options, environment, renderer) => {
  const env = environment as MessageEnvironment | undefined;
  const src = tokens[index].attrGet("src");
  if (typeof src === "string") {
    const trimmed = src.trim();
    if (trimmed.startsWith("/api/") || /^https?:\/\//i.test(trimmed)) {
      const resolved = resolveRemoteApiUrl(trimmed);
      if (resolved !== src) {
        tokens[index].attrSet("src", resolved);
      }
      if (/^https?:\/\//i.test(trimmed)) {
        tokens[index].attrSet("referrerpolicy", "no-referrer");
      }
    } else if (
      env?.workspaceImageContext &&
      !/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(trimmed) &&
      !trimmed.startsWith("/") &&
      !trimmed.startsWith("\\")
    ) {
      const relativePath = resolveRelativeAssetPath("", trimmed);
      if (relativePath && isImagePath(relativePath)) {
        const rawUrl = buildWorkspaceRawUrl(
          env.workspaceImageContext.roomId,
          env.workspaceImageContext.rootId,
          relativePath,
        );
        if (rawUrl) {
          tokens[index].attrSet("src", rawUrl);
        }
      }
    }
  }
  tokens[index].attrSet("loading", "lazy");
  tokens[index].attrSet("decoding", "async");
  const image = renderImage(tokens, index, options, environment, renderer);
  const failure = markdown.utils.escapeHtml(env?.imageFailureText ?? "Image could not be loaded");
  return `<span class="message-image-frame">${image}<span class="message-image-failure" hidden>${failure}</span></span>`;
};
markdown.inline.ruler.before("link", "skill_reference", (state, silent) => {
  if (state.src[state.pos] !== "[" || state.linkLevel > 0) {
    return false;
  }
  const reference = skillAt(state.src, state.pos);
  const environment = state.env as MessageEnvironment;
  const skill = reference && environment.skills.get(reference.id);
  if (!reference || !skill) {
    return false;
  }
  if (!silent) {
    const token = state.push("skill_reference", "span", 0);
    token.content = skill.name;
    token.attrSet("title", environment.skillDescriptions.get(reference.id)?.trim() || skill.name);
    environment.renderedSkills.add(reference.id);
  }
  state.pos = reference.end;
  return true;
});
markdown.renderer.rules.text = (tokens, index, _options, environment) => {
  const env = environment as MessageEnvironment | undefined;
  return highlightEscapedText(
    tokens[index].content,
    env?.highlightKeyword ?? "",
    markdown.utils.escapeHtml,
  );
};
function isInsideLink(tokens: readonly { type: string }[], index: number): boolean {
  let depth = 0;
  for (let i = index - 1; i >= 0; i -= 1) {
    const token = tokens[i]!;
    if (token.type === "link_close") {
      depth += 1;
    } else if (token.type === "link_open") {
      if (depth === 0) {
        return true;
      }
      depth -= 1;
    }
  }
  return false;
}

markdown.renderer.rules.code_inline = (tokens, index, _options, environment, renderer) => {
  const token = tokens[index];
  const env = environment as MessageEnvironment | undefined;
  const content = highlightEscapedText(
    token.content,
    env?.highlightKeyword ?? "",
    markdown.utils.escapeHtml,
  );
  if (env?.enableWorkspaceFileLinks && !isInsideLink(tokens, index)) {
    const fileRef = parseWorkspaceFileReference(token.content);
    if (fileRef) {
      return `<code class="message-workspace-file-link" role="button" tabindex="0" ${buildWorkspaceAttrs(fileRef)}>${content}</code>`;
    }
  }
  return `<code${renderer.renderAttrs(token)}>${content}</code>`;
};
markdown.renderer.rules.code_block = (tokens, index, _options, environment, renderer) => {
  const token = tokens[index];
  const env = environment as MessageEnvironment | undefined;
  const content = highlightEscapedText(
    token.content,
    env?.highlightKeyword ?? "",
    markdown.utils.escapeHtml,
  );
  return renderCodeContainer("", content, "", renderer.renderAttrs(token), env);
};
markdown.renderer.rules.fence = (tokens, index, options, environment, renderer) => {
  const token = tokens[index];
  const env = environment as MessageEnvironment | undefined;
  const info = token.info ? markdown.utils.unescapeAll(token.info).trim() : "";
  const rawLang = info ? info.split(/(\s+)/g)[0] : "";
  const langName = normalizeCodeLanguage(rawLang);
  const content = highlightCodeHtml(token.content, langName, {
    highlightKeyword: env?.highlightKeyword ?? "",
    escapeHtml: markdown.utils.escapeHtml,
  });
  const classPrefix = options.langPrefix ?? "language-";
  const attrs = langName
    ? ` class="${markdown.utils.escapeHtml(classPrefix + langName)}"`
    : renderer.renderAttrs(token);
  return renderCodeContainer(langName, content, attrs, "", env);
};
markdown.renderer.rules.skill_reference = (tokens, index) => {
  const name = markdown.utils.escapeHtml(tokens[index].content);
  const title = markdown.utils.escapeHtml(
    String(tokens[index].attrGet("title") ?? tokens[index].content),
  );
  return `<span class="message-skill-chip" title="${title}">${skillIcon}<span>${name}</span></span>`;
};

const MAX_RENDER_CACHE_SIZE = 400;
type RenderedMessage = { html: string; remainingCapabilities: CapabilityReference[] };
const renderMessageCache = new Map<string, RenderedMessage>();

export function clearRenderMessageCache(): void {
  renderMessageCache.clear();
}

function buildRenderCacheKey(
  content: string,
  capabilities: readonly CapabilityReference[],
  options: {
    imageFailureText: string;
    skillDescriptions: ReadonlyMap<string, string>;
    highlightKeyword: readonly string[];
    copyCodeLabel: string;
    copyCodeAriaLabel: string;
    enableWorkspaceFileLinks: boolean;
    workspaceImageContext?: WorkspaceImageContext;
  },
): string {
  let capabilitiesKey = "";
  for (let i = 0; i < capabilities.length; i += 1) {
    const cap = capabilities[i]!;
    const desc = cap.type === "skill" ? (options.skillDescriptions.get(cap.id)?.trim() ?? "") : "";
    capabilitiesKey += `${i > 0 ? "\u001f" : ""}${cap.type}:${cap.id}:${cap.name}:${desc}`;
  }
  const highlightKey = options.highlightKeyword.join("\u001f");
  const imageCtxKey = options.workspaceImageContext
    ? `${options.workspaceImageContext.roomId}\u001f${options.workspaceImageContext.rootId}`
    : "";
  const desktopFlag = isDesktopShell() ? "1" : "0";
  const remoteApiBase =
    Boolean(options.workspaceImageContext) ||
    content.includes("/api/") ||
    content.includes("http://") ||
    content.includes("https://")
      ? resolveRemoteApiUrl("/api/_")
      : "";
  return [
    content,
    capabilitiesKey,
    highlightKey,
    options.imageFailureText,
    options.copyCodeLabel,
    options.copyCodeAriaLabel,
    options.enableWorkspaceFileLinks ? "1" : "0",
    imageCtxKey,
    desktopFlag,
    remoteApiBase,
  ].join("\u001e");
}

function readCachedRender(key: string): RenderedMessage | undefined {
  const cached = renderMessageCache.get(key);
  if (!cached) {
    return undefined;
  }
  renderMessageCache.delete(key);
  renderMessageCache.set(key, cached);
  return cached;
}

function writeCachedRender(key: string, value: RenderedMessage): void {
  if (renderMessageCache.has(key)) {
    renderMessageCache.delete(key);
  } else if (renderMessageCache.size >= MAX_RENDER_CACHE_SIZE) {
    const oldestKey = renderMessageCache.keys().next().value;
    if (oldestKey !== undefined) {
      renderMessageCache.delete(oldestKey);
    }
  }
  renderMessageCache.set(key, value);
}

export function renderMessage(
  content: string,
  capabilities: readonly CapabilityReference[] = [],
  options: {
    imageFailureText?: string;
    skillDescriptions?: ReadonlyMap<string, string>;
    highlightKeyword?: HighlightKeywordInput;
    copyCodeLabel?: string;
    copyCodeAriaLabel?: string;
    enableWorkspaceFileLinks?: boolean;
    workspaceImageContext?: WorkspaceImageContext;
  } = {},
): RenderedMessage {
  const copyCodeLabel = options.copyCodeLabel ?? "Copy";
  const copyCodeAriaLabel = options.copyCodeAriaLabel ?? copyCodeLabel;
  const imageFailureText = options.imageFailureText ?? "Image could not be loaded";
  const skillDescriptions = options.skillDescriptions ?? new Map<string, string>();
  const highlightKeyword = normalizeHighlightTerms(options.highlightKeyword);
  const enableWorkspaceFileLinks = Boolean(options.enableWorkspaceFileLinks);

  const cacheKey = buildRenderCacheKey(content, capabilities, {
    imageFailureText,
    skillDescriptions,
    highlightKeyword,
    copyCodeLabel,
    copyCodeAriaLabel,
    enableWorkspaceFileLinks,
    workspaceImageContext: options.workspaceImageContext,
  });
  const cached = readCachedRender(cacheKey);
  if (cached) {
    return cached;
  }

  const skills = new Map(
    capabilities
      .filter((reference): reference is SkillReference => reference.type === "skill")
      .map((reference) => [reference.id, reference]),
  );
  const environment: MessageEnvironment = {
    skills,
    skillDescriptions,
    renderedSkills: new Set(),
    imageFailureText,
    highlightKeyword,
    copyCodeLabel,
    copyCodeAriaLabel,
    enableWorkspaceFileLinks,
    workspaceImageContext: options.workspaceImageContext,
  };
  const html = markdown.render(content, environment);
  const result: RenderedMessage = {
    html,
    remainingCapabilities: capabilities.filter(
      (reference) => reference.type !== "skill" || !environment.renderedSkills.has(reference.id),
    ),
  };
  writeCachedRender(cacheKey, result);
  return result;
}
