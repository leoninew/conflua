import MarkdownIt from "markdown-it";

const changelogMarkdown = new MarkdownIt({
  breaks: true,
  linkify: true,
});

const defaultLinkOpen =
  changelogMarkdown.renderer.rules.link_open ??
  ((tokens, index, options, _env, self) => self.renderToken(tokens, index, options));

changelogMarkdown.renderer.rules.link_open = (tokens, index, options, env, self) => {
  tokens[index].attrSet("target", "_blank");
  tokens[index].attrSet("rel", "noopener noreferrer");
  return defaultLinkOpen(tokens, index, options, env, self);
};

export function renderChangelogMarkdown(content: string | null | undefined): string {
  const trimmed = content?.trim();
  if (!trimmed) {
    return "";
  }
  return changelogMarkdown.render(trimmed);
}
