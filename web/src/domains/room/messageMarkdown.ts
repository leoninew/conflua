import MarkdownIt from "markdown-it";
import { highlightCodeHtml, normalizeCodeLanguage } from "@/domains/room/codeHighlight";
import { skillAt } from "@/domains/room/inlineSkills";
import {
  highlightEscapedText,
  normalizeHighlightTerms,
  type HighlightKeywordInput,
} from "@/domains/room/roomSearchHighlight";
import { skillIcon } from "@/domains/room/skillIcon";
import { isDesktopShell, resolveRemoteApiUrl } from "@/services/remoteContext";
import type { CapabilityReference, SkillReference } from "@/services/roomApi";

type MessageEnvironment = {
  skills: Map<string, SkillReference>;
  skillDescriptions: ReadonlyMap<string, string>;
  renderedSkills: Set<string>;
  imageFailureText: string;
  highlightKeyword: readonly string[];
  copyCodeLabel: string;
  copyCodeAriaLabel: string;
};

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

markdown.renderer.rules.link_open = (tokens, index, options, _environment, renderer) => {
  if (isDesktopShell()) {
    tokens[index].attrSet("target", "_blank");
    tokens[index].attrSet("rel", "noopener noreferrer");
  }
  return renderer.renderToken(tokens, index, options);
};
const renderImage = markdown.renderer.rules.image!;
markdown.renderer.rules.image = (tokens, index, options, environment, renderer) => {
  const src = tokens[index].attrGet("src");
  if (typeof src === "string") {
    const resolved = resolveRemoteApiUrl(src);
    if (resolved !== src) {
      tokens[index].attrSet("src", resolved);
    }
  }
  tokens[index].attrSet("loading", "lazy");
  tokens[index].attrSet("decoding", "async");
  const image = renderImage(tokens, index, options, environment, renderer);
  const failure = markdown.utils.escapeHtml(
    (environment as MessageEnvironment | undefined)?.imageFailureText ??
      "Image could not be loaded",
  );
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
markdown.renderer.rules.code_inline = (tokens, index, _options, environment, renderer) => {
  const token = tokens[index];
  const env = environment as MessageEnvironment | undefined;
  const content = highlightEscapedText(
    token.content,
    env?.highlightKeyword ?? "",
    markdown.utils.escapeHtml,
  );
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

export function renderMessage(
  content: string,
  capabilities: readonly CapabilityReference[] = [],
  options: {
    imageFailureText?: string;
    skillDescriptions?: ReadonlyMap<string, string>;
    highlightKeyword?: HighlightKeywordInput;
    copyCodeLabel?: string;
    copyCodeAriaLabel?: string;
  } = {},
): { html: string; remainingCapabilities: CapabilityReference[] } {
  const skills = new Map(
    capabilities
      .filter((reference): reference is SkillReference => reference.type === "skill")
      .map((reference) => [reference.id, reference]),
  );
  const copyCodeLabel = options.copyCodeLabel ?? "Copy";
  const environment: MessageEnvironment = {
    skills,
    skillDescriptions: options.skillDescriptions ?? new Map(),
    renderedSkills: new Set(),
    imageFailureText: options.imageFailureText ?? "Image could not be loaded",
    highlightKeyword: normalizeHighlightTerms(options.highlightKeyword),
    copyCodeLabel,
    copyCodeAriaLabel: options.copyCodeAriaLabel ?? copyCodeLabel,
  };
  const html = markdown.render(content, environment);
  return {
    html,
    remainingCapabilities: capabilities.filter(
      (reference) => reference.type !== "skill" || !environment.renderedSkills.has(reference.id),
    ),
  };
}
