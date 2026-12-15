import MarkdownIt from "markdown-it";

const activityMarkdown = new MarkdownIt({
  breaks: true,
  html: false,
  linkify: true,
});

const defaultLinkOpen =
  activityMarkdown.renderer.rules.link_open ??
  ((tokens, index, options, _env, self) => self.renderToken(tokens, index, options));

activityMarkdown.renderer.rules.link_open = (tokens, index, options, env, self) => {
  tokens[index].attrSet("target", "_blank");
  tokens[index].attrSet("rel", "noopener noreferrer");
  return defaultLinkOpen(tokens, index, options, env, self);
};

export function renderActivityMarkdown(content: string | null | undefined): string {
  if (!content) {
    return "";
  }
  const trimmed = content.trim();
  if (!trimmed) {
    return "";
  }
  return activityMarkdown.render(trimmed);
}
