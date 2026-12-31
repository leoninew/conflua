import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, describe, expect, it } from "vitest";

import { parseWorkspaceFileReference, renderMessage } from "@/domains/room/messageMarkdown";
import { resetRemoteContextForTest, selectDesktopPeer } from "@/services/remoteContext";
import { desktopPeer } from "../../fixtures/desktopPeer";

describe("messageMarkdown", () => {
  afterEach(() => {
    resetRemoteContextForTest();
  });
  it("wraps fenced code blocks with language header and copy button", () => {
    const rendered = renderMessage("```typescript\nconst ok = true;\n```", [], {
      copyCodeLabel: "复制",
      copyCodeAriaLabel: "复制代码块",
    });

    expect(rendered.html).toContain('<div class="message-code-block" data-code-lang="ts">');
    expect(rendered.html).toContain('<div class="message-code-header">');
    expect(rendered.html).toContain('<span class="message-code-lang">ts</span>');
    expect(rendered.html).toContain(
      '<button type="button" class="message-code-copy" data-code-copy="true" aria-label="复制代码块">',
    );
    expect(rendered.html).toContain('<span class="message-code-copy-label">复制</span>');
    expect(rendered.html).toContain('<pre><code class="language-ts">');
    expect(rendered.html).toContain('<span class="code-tok-keyword">const</span>');
  });

  it("renders empty language label while keeping copy button for unlabeled fence and indented code blocks", () => {
    const fenceRendered = renderMessage("```\nplain text\n```");
    expect(fenceRendered.html).toContain('<div class="message-code-block" data-code-lang="">');
    expect(fenceRendered.html).toContain('<span class="message-code-lang"></span>');
    expect(fenceRendered.html).toContain('data-code-copy="true"');
    expect(fenceRendered.html).toContain("<pre><code>plain text\n</code></pre>");

    const indentedRendered = renderMessage("    const x = 1;");
    expect(indentedRendered.html).toContain('<div class="message-code-block" data-code-lang="">');
    expect(indentedRendered.html).toContain('<span class="message-code-lang"></span>');
    expect(indentedRendered.html).toContain('data-code-copy="true"');
    expect(indentedRendered.html).toContain("<pre><code>const x = 1;\n</code></pre>");
  });

  it("escapes copy labels and language tags safely", () => {
    const rendered = renderMessage("```ts\nconst a = 1;\n```", [], {
      copyCodeLabel: "<Copy>",
      copyCodeAriaLabel: '"Copy"',
    });

    expect(rendered.html).toContain('aria-label="&quot;Copy&quot;"');
    expect(rendered.html).toContain('<span class="message-code-copy-label">&lt;Copy&gt;</span>');
  });

  it("parses safe workspace-relative paths and rejects URLs, traversal, and commands", () => {
    expect(parseWorkspaceFileReference("docs/plan/20261225-workspace-file-workbench.md")).toEqual({
      path: "docs/plan/20261225-workspace-file-workbench.md",
    });
    expect(parseWorkspaceFileReference("src/conflua/middleware.py:42")).toEqual({
      path: "src/conflua/middleware.py",
      line: 42,
    });
    expect(parseWorkspaceFileReference("src/conflua/middleware.py:42:7")).toEqual({
      path: "src/conflua/middleware.py",
      line: 42,
      column: 7,
    });
    expect(parseWorkspaceFileReference("web/src/App.vue#L10-L20")).toEqual({
      path: "web/src/App.vue",
      line: 10,
    });
    expect(parseWorkspaceFileReference("./Makefile")).toEqual({ path: "Makefile" });
    expect(parseWorkspaceFileReference("PipelineMksBindingSection.vue")).toBeNull();
    expect(parseWorkspaceFileReference("README.md")).toBeNull();
    expect(parseWorkspaceFileReference("Makefile")).toBeNull();
    expect(parseWorkspaceFileReference("README.md", { allowBareFileName: true })).toEqual({
      path: "README.md",
    });
    expect(
      parseWorkspaceFileReference("docs/%E8%AE%BE%E8%AE%A1%20%E6%96%87%E6%A1%A3.md#L12C4", {
        allowBareFileName: true,
        decodePercent: true,
      }),
    ).toEqual({
      path: "docs/设计 文档.md",
      line: 12,
      column: 4,
    });
    expect(
      parseWorkspaceFileReference("%2e%2e/secret.env", {
        allowBareFileName: true,
        decodePercent: true,
      }),
    ).toBeNull();
    expect(
      parseWorkspaceFileReference("%2fetc/passwd", {
        allowBareFileName: true,
        decodePercent: true,
      }),
    ).toBeNull();

    expect(parseWorkspaceFileReference("https://example.com/a.ts")).toBeNull();
    expect(parseWorkspaceFileReference("mailto:a@b.com")).toBeNull();
    expect(parseWorkspaceFileReference("../secret.env")).toBeNull();
    expect(parseWorkspaceFileReference(".git/config")).toBeNull();
    expect(parseWorkspaceFileReference("nested/.git/config")).toBeNull();
    expect(parseWorkspaceFileReference("/etc/passwd")).toBeNull();
    expect(parseWorkspaceFileReference("C:/Windows/win.ini")).toBeNull();
    expect(parseWorkspaceFileReference("pnpm run test")).toBeNull();

    const enabled = renderMessage(
      "See `src/foo.py:12`, `PipelineMksBindingSection.vue`, [plan](docs/a.md#L5), [中文](docs/设计文档.md#L8) and [readme](README.md)",
      [],
      {
        enableWorkspaceFileLinks: true,
      },
    );
    expect(enabled.html).toContain('data-workspace-file-path="src/foo.py"');
    expect(enabled.html).toContain('data-workspace-file-line="12"');
    expect(enabled.html).toContain("<code>PipelineMksBindingSection.vue</code>");
    expect(enabled.html).not.toContain('data-workspace-file-path="PipelineMksBindingSection.vue"');
    expect(enabled.html).toContain('data-workspace-file-path="docs/a.md"');
    expect(enabled.html).toContain('data-workspace-file-line="5"');
    expect(enabled.html).toContain('data-workspace-file-path="docs/设计文档.md"');
    expect(enabled.html).toContain('data-workspace-file-line="8"');
    expect(enabled.html).toContain('data-workspace-file-path="README.md"');

    const disabled = renderMessage("See `src/foo.py:12`", [], {
      enableWorkspaceFileLinks: false,
    });
    expect(disabled.html).not.toContain("data-workspace-file-path");
  });

  it("does not nest workspace file link attributes on inline code inside markdown links", () => {
    const rendered = renderMessage(
      "See [`RELEASE.md`](RELEASE.md), [`docs/a.md`](docs/a.md), [`docs/ext.md`](https://example.com) and `src/b.ts:9`",
      [],
      { enableWorkspaceFileLinks: true },
    );

    expect(rendered.html).toContain(
      '<a href="RELEASE.md" class="message-workspace-file-link" data-workspace-file-path="RELEASE.md"><code>RELEASE.md</code></a>',
    );
    expect(rendered.html).toContain(
      '<a href="docs/a.md" class="message-workspace-file-link" data-workspace-file-path="docs/a.md"><code>docs/a.md</code></a>',
    );
    expect(rendered.html).toContain('<a href="https://example.com"><code>docs/ext.md</code></a>');
    expect(rendered.html).toContain(
      '<code class="message-workspace-file-link" role="button" tabindex="0" data-workspace-file-path="src/b.ts" data-workspace-file-line="9">src/b.ts:9</code>',
    );
    expect(rendered.html).not.toContain(
      '<code class="message-workspace-file-link" role="button" tabindex="0" data-workspace-file-path="docs/a.md"',
    );
    expect(rendered.html).not.toContain('data-workspace-file-path="docs/ext.md"');
  });

  it("renders message document links without borders or tinted pill boxes while keeping shared markdown, syntax highlight, text-link, and safe-area contracts", () => {
    const styleEntryCss = readFileSync(resolve(process.cwd(), "src/style.css"), "utf-8");
    const markdownCss = readFileSync(resolve(process.cwd(), "src/styles/markdown.css"), "utf-8");
    const controlsCss = readFileSync(resolve(process.cwd(), "src/styles/controls.css"), "utf-8");
    const roomConvCss = readFileSync(
      resolve(process.cwd(), "src/domains/room/room-conversation.css"),
      "utf-8",
    );
    const roomRespCss = readFileSync(
      resolve(process.cwd(), "src/domains/room/room-responsive.css"),
      "utf-8",
    );
    const roomDetailsCss = readFileSync(
      resolve(process.cwd(), "src/domains/room/room-details.css"),
      "utf-8",
    );
    const messageRowVue = readFileSync(
      resolve(process.cwd(), "src/domains/room/MessageRow.vue"),
      "utf-8",
    );
    const assistantBlockVue = readFileSync(
      resolve(process.cwd(), "src/domains/room/terminal/ActivityAssistantBlock.vue"),
      "utf-8",
    );
    const reasoningRowVue = readFileSync(
      resolve(process.cwd(), "src/domains/room/terminal/ActivityReasoningRow.vue"),
      "utf-8",
    );
    const wsMarkdownVue = readFileSync(
      resolve(process.cwd(), "src/domains/workspace/WorkspaceMarkdownView.vue"),
      "utf-8",
    );
    const aboutInfoVue = readFileSync(
      resolve(process.cwd(), "src/components/AboutInfoContent.vue"),
      "utf-8",
    );
    const mobileViewerVue = readFileSync(
      resolve(process.cwd(), "src/domains/workspace/MobileWorkspaceViewer.vue"),
      "utf-8",
    );
    const mobileBrowserVue = readFileSync(
      resolve(process.cwd(), "src/domains/workspace/MobileWorkspaceBrowser.vue"),
      "utf-8",
    );
    const lightboxVue = readFileSync(
      resolve(process.cwd(), "src/components/ImageLightbox.vue"),
      "utf-8",
    );

    // Shared markdown & syntax highlight stylesheet is imported globally
    expect(styleEntryCss).toContain('@import "./styles/markdown.css";');
    expect(markdownCss).toMatch(
      /\.markdown-surface\s+:not\(pre\)\s*>\s*code\s*\{[^}]*padding:\s*1px\s+4px;[^}]*background:\s*hsl\(var\(--muted\)\);/,
    );
    expect(markdownCss).toMatch(
      /\.markdown-surface\s+a:focus-visible\s*\{[^}]*outline:\s*2px\s+solid\s+hsl\(var\(--primary\)\);/,
    );
    expect(markdownCss).toMatch(
      /\.markdown-surface\s+a\s+code\s*\{[^}]*padding:\s*0;[^}]*background:\s*transparent;/,
    );
    expect(markdownCss).toContain(".code-tok-keyword");
    expect(markdownCss).toContain(".dark .code-tok-keyword");

    // All 4 Markdown surfaces opt into the shared base and do not duplicate syntax tokens
    expect(messageRowVue).toContain('class="message-content markdown-surface"');
    expect(assistantBlockVue).toContain('class="activity-markdown markdown-surface"');
    expect(reasoningRowVue).toContain('class="activity-markdown markdown-surface is-reasoning"');
    expect(wsMarkdownVue).toContain('class="ws-markdown-body markdown-surface"');
    expect(aboutInfoVue).toContain('class="about-changelog-body markdown-surface"');
    expect(roomConvCss).not.toContain(".code-tok-");
    expect(wsMarkdownVue).not.toContain(".code-tok-");
    expect(mobileViewerVue).not.toContain(".code-tok-");

    // Message workspace file links stay borderless with clear underline & focus-visible rings
    expect(roomConvCss).toMatch(
      /\.message-content\s+\.message-workspace-file-link\s*\{[^}]*padding:\s*0;[^}]*border:\s*0;[^}]*background:\s*transparent;/,
    );
    expect(roomConvCss).toMatch(
      /\.message-content\s+\.message-workspace-file-link\s*\{[^}]*text-decoration:\s*underline;/,
    );
    expect(roomConvCss).toMatch(
      /\.message-content\s+\.message-workspace-file-link:focus-visible\s*\{[^}]*outline:\s*2px\s+solid\s+hsl\(var\(--primary\)\);/,
    );
    expect(roomConvCss).not.toMatch(/\.message-workspace-file-link:hover\s*\{[^}]*border-color:/);

    // Shared borderless text-link primitives live in controls.css with focus & touch targets
    expect(controlsCss).toMatch(/\.text-link:focus-visible\s*\{[^}]*outline:\s*2px\s+solid/);
    expect(controlsCss).toMatch(/\.remote-text-link\s*\{[^}]*min-height:\s*38px/);

    // Layer 2 safe-area boundaries: no duplicate insets inside .room-workbench; fullscreen overlays keep theirs
    expect(roomRespCss).toMatch(
      /\.mobile-tab-scroll\[data-state="active"\]\s*\{[^}]*padding-bottom:\s*12px;/,
    );
    expect(mobileBrowserVue).toMatch(/\.mwb-scroll\s*\{[^}]*padding-bottom:\s*16px;/);
    expect(roomConvCss).not.toContain("safe-area-inset");
    expect(roomDetailsCss).toContain("env(safe-area-inset-top)");
    expect(mobileViewerVue).toContain("env(safe-area-inset-top)");
    expect(lightboxVue).toContain("env(safe-area-inset-top)");
  });

  it("shares badge primitives, removes redundant badge borders, and de-boxes idle activity rows", () => {
    const controlsCss = readFileSync(resolve(process.cwd(), "src/styles/controls.css"), "utf-8");
    const editorStageVue = readFileSync(
      resolve(process.cwd(), "src/domains/workspace/WorkspaceEditorStage.vue"),
      "utf-8",
    );
    const mobileViewerVue = readFileSync(
      resolve(process.cwd(), "src/domains/workspace/MobileWorkspaceViewer.vue"),
      "utf-8",
    );
    const mobileBrowserVue = readFileSync(
      resolve(process.cwd(), "src/domains/workspace/MobileWorkspaceBrowser.vue"),
      "utf-8",
    );
    const changesListVue = readFileSync(
      resolve(process.cwd(), "src/domains/workspace/WorkspaceChangesList.vue"),
      "utf-8",
    );
    const settingsNavVue = readFileSync(
      resolve(process.cwd(), "src/domains/settings/SettingsNav.vue"),
      "utf-8",
    );
    const settingsPageVue = readFileSync(
      resolve(process.cwd(), "src/domains/settings/SettingsPage.vue"),
      "utf-8",
    );
    const mobileRoomPickerVue = readFileSync(
      resolve(process.cwd(), "src/domains/room/MobileRoomPicker.vue"),
      "utf-8",
    );
    const roomOverviewItemVue = readFileSync(
      resolve(process.cwd(), "src/domains/room/RoomOverviewItem.vue"),
      "utf-8",
    );
    const memberIdentityVue = readFileSync(
      resolve(process.cwd(), "src/domains/room/MemberIdentity.vue"),
      "utf-8",
    );
    const memberActivityCss = readFileSync(
      resolve(process.cwd(), "src/domains/room/member-activity.css"),
      "utf-8",
    );

    // Shared badge variants and diff stat pills live in controls.css
    expect(controlsCss).toContain(".status-badge-sm");
    expect(controlsCss).toContain(".status-badge-pill");
    expect(controlsCss).toContain(".status-badge-count");
    expect(controlsCss).toContain(".ws-stat-pill.is-add");
    expect(controlsCss).toContain(".ws-stat-pill.is-del");

    // Duplicate pill/badge rules removed from component SFCs
    expect(editorStageVue).not.toContain(".ws-stat-pill {");
    expect(editorStageVue).not.toContain(".ws-tab-root-pill {");
    expect(mobileViewerVue).not.toContain(".ws-stat-pill {");
    expect(mobileBrowserVue).not.toContain(".mwb-root-pill {");
    expect(mobileBrowserVue).not.toContain(".mwb-kind-badge {");
    expect(changesListVue).not.toContain(".ws-group-badge {");
    expect(settingsNavVue).not.toContain(".settings-index-badge {");
    expect(settingsPageVue).not.toContain(".settings-mobile-tab-badge {");
    expect(mobileRoomPickerVue).not.toContain(".mobile-project-collapsed-badge {");
    expect(roomOverviewItemVue).not.toContain(".project-overview-collapsed-badge {");

    // External member badge reuses borderless .status-badge[data-tone="info"]
    expect(memberIdentityVue).toContain('class="status-badge member-external-badge"');
    expect(memberIdentityVue).toContain('data-tone="info"');
    expect(memberIdentityVue).not.toMatch(/\.member-external-badge\s*\{[^}]*border:/);

    // Activity reasoning/step rows soften idle full border while keeping running/failed & focus cues
    expect(memberActivityCss).toMatch(
      /\.activity-reasoning-row\s*\{[^}]*border:\s*1px\s+solid\s+transparent;[^}]*border-inline-start:\s*2px\s+solid\s+hsl\(var\(--border\)\);/,
    );
    expect(memberActivityCss).toMatch(
      /\.activity-step-row\s*\{[^}]*border:\s*1px\s+solid\s+transparent;[^}]*border-inline-start:\s*2px\s+solid\s+hsl\(var\(--border\)\);/,
    );
    expect(memberActivityCss).toMatch(
      /\.activity-step-row\.is-running\s*\{[^}]*border-color:\s*hsl\(var\(--primary\)\s*\/\s*0\.4\);/,
    );
    expect(memberActivityCss).toMatch(
      /\.activity-step-row\.is-failed\s*\{[^}]*border-color:\s*hsl\(var\(--destructive\)\s*\/\s*0\.5\);/,
    );
    expect(memberActivityCss).toMatch(
      /\.member-activity-drawer\s+\.activity-row-trigger:focus-visible\s*\{[^}]*outline:\s*2px\s+solid\s+hsl\(var\(--primary\)\);/,
    );
  });

  it("rewrites workspace-relative images in messages to workspace/raw across local and remote targets", () => {
    const rendered = renderMessage(
      [
        "![shot](docs/assets/demo.png)",
        "![ext](https://cdn.example.com/a.webp)",
        "![uploaded](/api/rooms/r1/images/img-1.png)",
        "![escape](../outside.png)",
        "![git](.git/logo.png)",
        "![notimg](docs/plan.md)",
      ].join("\n"),
      [],
      {
        workspaceImageContext: { roomId: "room-1", rootId: "channel:ch-wb" },
      },
    );

    expect(rendered.html).toContain('class="message-image-frame"');
    expect(rendered.html).toContain(
      'src="/api/room/room-1/workspace/raw?root_id=channel%3Ach-wb&amp;path=docs%2Fassets%2Fdemo.png"',
    );
    expect(rendered.html).toContain('src="https://cdn.example.com/a.webp"');
    expect(rendered.html).toMatch(
      /<img[^>]*src="https:\/\/cdn\.example\.com\/a\.webp"[^>]*referrerpolicy="no-referrer"/,
    );
    expect(rendered.html).toContain('src="/api/rooms/r1/images/img-1.png"');
    expect(rendered.html).not.toContain("outside.png&");
    expect(rendered.html).not.toContain("path=.git");
    expect(rendered.html).not.toContain("path=docs%2Fplan.md");

    selectDesktopPeer(desktopPeer({ targetId: "peer-1" }));
    const proxied = renderMessage("![shot](./img/screen.jpg)", [], {
      workspaceImageContext: { roomId: "room-1", rootId: "main" },
    });
    expect(proxied.html).toContain(
      'src="/local/remote-proxy/peer-1/api/room/room-1/workspace/raw?root_id=main&amp;path=img%2Fscreen.jpg"',
    );

    // Switching remote peer with identical relative image markdown must not hit stale peer-1 cache
    selectDesktopPeer(desktopPeer({ targetId: "peer-2" }));
    const proxiedPeer2 = renderMessage("![shot](./img/screen.jpg)", [], {
      workspaceImageContext: { roomId: "room-1", rootId: "main" },
    });
    expect(proxiedPeer2.html).toContain(
      'src="/local/remote-proxy/peer-2/api/room/room-1/workspace/raw?root_id=main&amp;path=img%2Fscreen.jpg"',
    );
  });
});
