<template>
  <div
    ref="scrollRef"
    class="ws-markdown-scroll"
    :class="{ 'is-mobile': mobile }"
    @click="onContentClick"
    @contextmenu="onContentContextMenu"
  >
    <div v-if="!content.trim()" class="ws-markdown-empty">
      {{ t("workspace.markdown.empty") }}
    </div>
    <!-- eslint-disable-next-line vue/no-v-html -->
    <article v-else class="ws-markdown-body markdown-surface" v-html="renderedHtml" />
  </div>
</template>

<script lang="ts">
  import MarkdownIt from "markdown-it";

  import { highlightCodeHtml, normalizeCodeLanguage } from "@/domains/room/codeHighlight";
  import { resolveRemoteApiUrl } from "@/services/remoteContext";
  import { buildWorkspaceRawUrl } from "@/services/workspaceFilesApi";
  import { isImagePath, resolveRelativeAssetPath } from "./workspacePaths";

  type MarkdownRenderEnv = {
    copyLabel: string;
    basePath: string;
    roomId: string;
    rootId: string;
  };

  const MAX_MARKDOWN_CACHE_ENTRIES = 24;
  const renderedHtmlCache = new Map<string, string>();

  function isExternalHref(href: string): boolean {
    return /^https?:\/\//i.test(href) || /^mailto:/i.test(href);
  }

  function isSafeHref(href: string): boolean {
    const trimmed = href.trim().toLowerCase();
    if (
      trimmed.startsWith("javascript:") ||
      trimmed.startsWith("data:") ||
      trimmed.startsWith("vbscript:")
    ) {
      return false;
    }
    return true;
  }

  const sharedMarkdown = new MarkdownIt({
    html: false,
    breaks: false,
    linkify: true,
    typographer: false,
  });

  sharedMarkdown.renderer.rules.link_open = (tokens, index, options, _env, self) => {
    const token = tokens[index];
    const rawHref = token.attrGet("href");
    const href = typeof rawHref === "string" ? rawHref : "";
    if (!isSafeHref(href)) {
      token.attrSet("href", "#");
    } else if (isExternalHref(href)) {
      token.attrSet("target", "_blank");
      token.attrSet("rel", "noopener noreferrer");
    } else {
      token.attrSet("data-ws-md-link", href);
    }
    return self.renderToken(tokens, index, options);
  };

  const defaultImageRule = sharedMarkdown.renderer.rules.image;
  sharedMarkdown.renderer.rules.image = (tokens, index, options, env, self) => {
    const token = tokens[index];
    const envData = env as MarkdownRenderEnv | undefined;
    const rawSrc = token.attrGet("src");
    const src = typeof rawSrc === "string" ? rawSrc.trim() : "";
    if (!src) {
      return "";
    }
    if (/^https?:\/\//i.test(src) || src.startsWith("/api/")) {
      token.attrSet("src", resolveRemoteApiUrl(src));
      if (/^https?:\/\//i.test(src)) {
        token.attrSet("referrerpolicy", "no-referrer");
      }
    } else if (
      /^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(src) ||
      src.startsWith("/") ||
      src.startsWith("\\")
    ) {
      token.attrSet("src", "");
    } else if (envData?.roomId && envData?.rootId) {
      const resolved = resolveRelativeAssetPath(envData.basePath, src);
      if (resolved && isImagePath(resolved)) {
        token.attrSet("src", buildWorkspaceRawUrl(envData.roomId, envData.rootId, resolved));
      } else {
        token.attrSet("src", "");
      }
    } else {
      token.attrSet("src", "");
    }
    token.attrSet("loading", "lazy");
    token.attrSet("decoding", "async");
    return defaultImageRule
      ? defaultImageRule(tokens, index, options, env, self)
      : self.renderToken(tokens, index, options);
  };

  sharedMarkdown.renderer.rules.fence = (tokens, index, options, env) => {
    const token = tokens[index];
    const envData = env as MarkdownRenderEnv | undefined;
    const info = token.info ? sharedMarkdown.utils.unescapeAll(token.info).trim() : "";
    const rawLang = info ? info.split(/\s+/, 1)[0] : "";
    const langName = normalizeCodeLanguage(rawLang);
    const highlighted = highlightCodeHtml(token.content, langName, {
      escapeHtml: sharedMarkdown.utils.escapeHtml,
    });
    const escapedLang = sharedMarkdown.utils.escapeHtml(langName || "text");
    const copyLabel = sharedMarkdown.utils.escapeHtml(envData?.copyLabel || "Copy");
    const classPrefix = options.langPrefix ?? "language-";
    const codeClass = langName
      ? ` class="${sharedMarkdown.utils.escapeHtml(classPrefix + langName)}"`
      : "";
    return (
      `<div class="ws-md-code-block" data-code-lang="${escapedLang}">` +
      `<div class="ws-md-code-header">` +
      `<span class="ws-md-code-lang">${escapedLang}</span>` +
      `<button type="button" class="ws-md-code-copy" data-ws-copy-code="true">${copyLabel}</button>` +
      `</div>` +
      `<pre><code${codeClass}>${highlighted}</code></pre>` +
      `</div>\n`
    );
  };

  function renderCachedWorkspaceMarkdown(
    cacheKey: string,
    content: string,
    env: MarkdownRenderEnv,
  ): string {
    const remotePrefix = resolveRemoteApiUrl("/api/_");
    const fullKey = `${cacheKey}\0${remotePrefix}\0${env.copyLabel}\0${env.roomId}\0${env.rootId}\0${env.basePath}\0${content}`;
    const cached = renderedHtmlCache.get(fullKey);
    if (cached !== undefined) {
      renderedHtmlCache.delete(fullKey);
      renderedHtmlCache.set(fullKey, cached);
      return cached;
    }
    const html = sharedMarkdown.render(content, env);
    renderedHtmlCache.set(fullKey, html);
    if (renderedHtmlCache.size > MAX_MARKDOWN_CACHE_ENTRIES) {
      const oldestKey = renderedHtmlCache.keys().next().value;
      if (oldestKey !== undefined) {
        renderedHtmlCache.delete(oldestKey);
      }
    }
    return html;
  }
</script>

<script setup lang="ts">
  import { computed, ref, watch } from "vue";

  import { openContextMenuFromEvent } from "@/services/contextMenu";
  import { copyText } from "@/utils/clipboard";
  import {
    buildWorkspaceMarkdownContextMenuItems,
    copyWorkspaceText,
    workspaceTextKeyLabel,
  } from "./workspaceContextMenu";
  import { useWorkspaceText } from "./workspaceI18n";

  const props = withDefaults(
    defineProps<{
      content: string;
      path?: string;
      roomId?: string;
      rootId?: string;
      cacheKey?: string;
      mobile?: boolean;
      canViewSource?: boolean;
      canRefresh?: boolean;
      canOpenLocalActions?: boolean;
      externalIdeLabel?: string;
    }>(),
    {
      path: undefined,
      roomId: undefined,
      rootId: undefined,
      cacheKey: undefined,
      mobile: false,
      canViewSource: false,
      canRefresh: false,
      canOpenLocalActions: false,
      externalIdeLabel: "",
    },
  );

  const emit = defineEmits<{
    (e: "navigate-link", href: string): void;
    (e: "preview-image", payload: { src: string; alt: string }): void;
    (e: "view-source"): void;
    (e: "refresh"): void;
    (e: "open-external"): void;
  }>();

  const t = useWorkspaceText();
  const scrollRef = ref<HTMLElement | null>(null);

  const renderedHtml = computed(() =>
    renderCachedWorkspaceMarkdown(props.cacheKey ?? props.path ?? "", props.content, {
      copyLabel: t("workspace.markdown.copyCode"),
      basePath: props.path ?? "",
      roomId: props.roomId?.trim() ?? "",
      rootId: props.rootId?.trim() ?? "",
    }),
  );

  watch(
    () => [props.cacheKey, props.roomId, props.rootId, props.path] as const,
    () => {
      if (scrollRef.value) {
        scrollRef.value.scrollTop = 0;
      }
    },
  );

  async function onContentClick(event: MouseEvent): Promise<void> {
    const target = event.target;
    if (!(target instanceof HTMLElement)) {
      return;
    }

    const copyBtn = target.closest<HTMLButtonElement>("button[data-ws-copy-code]");
    if (copyBtn) {
      const codeEl = copyBtn.closest(".ws-md-code-block")?.querySelector("pre > code");
      if (codeEl) {
        const text = codeEl.textContent ?? "";
        await copyText(text);
        const original = copyBtn.textContent;
        copyBtn.dataset.copied = "true";
        copyBtn.textContent = t("workspace.markdown.copiedCode");
        setTimeout(() => {
          copyBtn.dataset.copied = "false";
          copyBtn.textContent = original || t("workspace.markdown.copyCode");
        }, 1600);
      }
      return;
    }

    const link = target.closest<HTMLAnchorElement>("a[data-ws-md-link]");
    if (link) {
      const href = link.dataset.wsMdLink;
      if (href && !href.startsWith("#")) {
        event.preventDefault();
        emit("navigate-link", href);
      }
      return;
    }

    const img = target.closest<HTMLImageElement>("img");
    if (img) {
      const parentAnchor = img.closest("a[href]");
      if (parentAnchor) {
        return;
      }
      const src = (img.getAttribute("src") ?? "").trim();
      if (src) {
        event.preventDefault();
        emit("preview-image", {
          src,
          alt: (img.getAttribute("alt") ?? "").trim(),
        });
      }
    }
  }

  function normalizeEventTargetElement(target: EventTarget | null): Element | null {
    if (typeof Element !== "undefined" && target instanceof Element) {
      return target;
    }
    if (typeof Node !== "undefined" && target instanceof Node) {
      return target.parentElement;
    }
    return null;
  }

  function isSelectionInsideContainer(
    selection: Selection | null,
    container: HTMLElement | null,
  ): boolean {
    if (!selection) {
      return false;
    }
    if (!container || typeof container.contains !== "function") {
      return true;
    }
    const { anchorNode, focusNode } = selection;
    if (!anchorNode && !focusNode) {
      return false;
    }
    const anchorInside = anchorNode ? container.contains(anchorNode) : true;
    const focusInside = focusNode ? container.contains(focusNode) : true;
    return anchorInside && focusInside;
  }

  function onContentContextMenu(event: MouseEvent): void {
    if (props.mobile) {
      return;
    }
    const target = normalizeEventTargetElement(event.target);
    // Snapshot selection synchronously before the context menu opens and changes focus.
    const selection =
      typeof window !== "undefined" && typeof window.getSelection === "function"
        ? window.getSelection()
        : null;
    const selectedText = isSelectionInsideContainer(selection, scrollRef.value)
      ? (selection?.toString() ?? "")
      : "";
    const codeBlock = target?.closest<HTMLElement>(".ws-md-code-block") ?? null;
    const codeEl = codeBlock?.querySelector<HTMLElement>("pre > code") ?? null;
    const codeText = codeEl ? (codeEl.textContent ?? "") : null;
    const img = target?.closest<HTMLImageElement>("img") ?? null;
    const imageSrc = (img?.getAttribute("src") ?? "").trim();
    const imageAlt = (img?.getAttribute("alt") ?? "").trim();

    openContextMenuFromEvent(event, {
      ariaLabel: workspaceTextKeyLabel(t, "workspace.contextMenu.markdownLabel"),
      targetEl: selectedText.trim() ? null : (codeBlock ?? img ?? null),
      items: buildWorkspaceMarkdownContextMenuItems({
        selectedText,
        codeText,
        imageSrc,
        canViewSource: props.canViewSource,
        canRefresh: props.canRefresh,
        canOpenLocalActions: props.canOpenLocalActions,
        externalIdeLabel: props.externalIdeLabel,
        translate: t,
        onCopySelection: () => copyWorkspaceText(selectedText),
        onCopyCode: () => copyWorkspaceText(codeText ?? ""),
        onPreviewImage: () => {
          if (imageSrc) {
            emit("preview-image", { src: imageSrc, alt: imageAlt });
          }
        },
        onCopyImageUrl: () => copyWorkspaceText(imageSrc),
        onViewSource: () => emit("view-source"),
        onRefresh: () => emit("refresh"),
        onOpenExternalIde: () => emit("open-external"),
      }),
    });
  }
</script>

<style scoped>
  .ws-markdown-scroll {
    flex: 1 1 0;
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
    padding: 28px 36px 48px;
    background: hsl(var(--card));
  }

  .ws-markdown-scroll.is-mobile {
    padding: 16px 14px 32px;
    -webkit-overflow-scrolling: touch;
  }

  .ws-markdown-scroll.is-mobile .ws-markdown-body :deep(table) {
    display: block;
    overflow-x: auto;
    max-width: 100%;
    -webkit-overflow-scrolling: touch;
  }

  .ws-markdown-scroll.is-mobile .ws-markdown-body :deep(img) {
    cursor: zoom-in;
  }

  .ws-markdown-empty {
    max-width: 820px;
    margin: 24px auto;
    padding: 24px;
    border: 1px dashed hsl(var(--border));
    border-radius: var(--radius-md);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    text-align: center;
  }

  .ws-markdown-body {
    max-width: 820px;
    margin: 0 auto;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: 1.7;
    overflow-wrap: break-word;
  }

  .ws-markdown-body :deep(h1) {
    margin: 0 0 16px;
    padding-bottom: 10px;
    border-bottom: 1px solid hsl(var(--border));
    font-size: 24px;
    line-height: 1.3;
    font-weight: 600;
  }

  .ws-markdown-body :deep(h2) {
    margin: 26px 0 12px;
    padding-bottom: 6px;
    border-bottom: 1px solid hsl(var(--border) / 0.65);
    font-size: 18px;
    line-height: 1.35;
    font-weight: 600;
  }

  .ws-markdown-body :deep(h3) {
    margin: 20px 0 8px;
    font-size: 15px;
    line-height: 1.4;
    font-weight: 600;
  }

  .ws-markdown-body :deep(p) {
    margin: 10px 0;
  }

  .ws-markdown-body :deep(ul),
  .ws-markdown-body :deep(ol) {
    margin: 10px 0;
    padding-left: 24px;
  }

  .ws-markdown-body :deep(li) {
    margin: 4px 0;
  }

  .ws-markdown-body :deep(blockquote) {
    margin: 14px 0;
    padding: 10px 14px;
    border-left: 3px solid hsl(var(--primary));
    border-radius: 0 var(--radius-xs) var(--radius-xs) 0;
    background: hsl(var(--primary) / 0.06);
    color: hsl(var(--foreground) / 0.9);
  }

  .ws-markdown-body :deep(blockquote > p) {
    margin: 0;
  }

  .ws-markdown-body :deep(a) {
    text-decoration: none;
  }

  .ws-markdown-body :deep(a:hover) {
    text-decoration: underline;
  }

  .ws-markdown-body :deep(img) {
    display: block;
    max-width: 100%;
    height: auto;
    margin: 12px 0;
    border-radius: var(--radius-sm);
  }

  .ws-markdown-body :deep(:not(pre) > code) {
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: 0.9em;
  }

  .ws-markdown-body :deep(:not(pre):not(a) > code) {
    padding: 2px 5px;
  }

  .ws-markdown-body :deep(table) {
    width: 100%;
    margin: 14px 0;
    border-collapse: collapse;
    font-size: var(--font-size-caption);
    line-height: 1.5;
  }

  .ws-markdown-body :deep(th),
  .ws-markdown-body :deep(td) {
    padding: 8px 12px;
    border: 1px solid hsl(var(--border));
    text-align: left;
    vertical-align: top;
  }

  .ws-markdown-body :deep(th) {
    background: hsl(var(--muted) / 0.65);
    font-weight: 600;
  }

  .ws-markdown-body :deep(hr) {
    margin: 22px 0;
  }

  .ws-markdown-body :deep(.ws-md-code-block) {
    margin: 14px 0;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.65);
    overflow: hidden;
  }

  .ws-markdown-body :deep(.ws-md-code-header) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 5px 12px;
    border-bottom: 1px solid hsl(var(--border) / 0.7);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
  }

  .ws-markdown-body :deep(.ws-md-code-lang) {
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    text-transform: lowercase;
  }

  .ws-markdown-body :deep(.ws-md-code-copy) {
    border: 0;
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    padding: 0;
  }

  .ws-markdown-body :deep(.ws-md-code-copy:hover) {
    color: hsl(var(--foreground));
    text-decoration: underline;
  }

  .ws-markdown-body :deep(.ws-md-code-copy[data-copied="true"]) {
    color: hsl(var(--success));
  }

  .ws-markdown-body :deep(.ws-md-code-block pre) {
    margin: 0;
    padding: 12px 14px;
    overflow-x: auto;
    background: transparent;
    line-height: 1.55;
  }

  .ws-markdown-body :deep(.ws-md-code-block pre code) {
    font-size: 13px;
  }
</style>
