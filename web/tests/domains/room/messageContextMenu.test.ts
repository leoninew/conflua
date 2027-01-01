import { afterEach, describe, expect, it, vi } from "vitest";

import {
  buildMessageContextMenuItems,
  buildSearchResultContextMenuItems,
  normalizeTargetElement,
  openSafeExternalLink,
  resolveMessageContextHit,
  sanitizeSafeExternalUrl,
  snapshotSelectionWithinElement,
  type MessageContextMenuCallbacks,
} from "@/domains/room/messageContextMenu";
import { createAppI18n } from "@/i18n";
import type { Member, RoomMessage } from "@/services/roomApi";

function makeElement(options?: {
  matches?: Record<string, Element>;
  containsSet?: Set<unknown>;
  attrs?: Record<string, string>;
  dataset?: Record<string, string>;
  querySelectorMap?: Record<string, { textContent: string }>;
  hidden?: boolean;
  src?: string;
  alt?: string;
}): Element {
  const self = {
    hidden: options?.hidden ?? false,
    src: options?.src ?? "",
    currentSrc: options?.src ?? "",
    alt: options?.alt ?? "",
    dataset: options?.dataset ?? {},
    getAttribute: (name: string) => options?.attrs?.[name] ?? null,
    closest: (selector: string) => options?.matches?.[selector] ?? null,
    contains: (node: unknown) =>
      node === self || Boolean(options?.containsSet && options.containsSet.has(node)),
    querySelector: (selector: string) => options?.querySelectorMap?.[selector] ?? null,
  };
  return self as unknown as Element;
}

function makeSelection(options: {
  text: string;
  isCollapsed?: boolean;
  anchorNode?: Node | null;
  focusNode?: Node | null;
}): Selection {
  return {
    isCollapsed: options.isCollapsed ?? options.text.length === 0,
    anchorNode: options.anchorNode ?? null,
    focusNode: options.focusNode ?? null,
    toString: () => options.text,
  } as unknown as Selection;
}

const sampleMessage: RoomMessage = {
  id: "msg-1",
  publicationId: "pub-1",
  seq: 12,
  senderId: "agent-1",
  senderName: "Agent",
  content: "hello world",
  mentionedMemberIds: [],
  recipientIds: [],
  replyToMessageId: null,
  createdAt: "2027-01-01T12:00:00Z",
  deliveries: [],
};

const agentMember: Member = {
  id: "agent-1",
  kind: "agent",
  sessionId: "sess-1",
  groupId: null,
  name: "Agent",
  initials: "AG",
  presence: "available",
  activity: "",
  activitySource: "codex",
  observedAt: null,
  deletedAt: null,
};

function makeCallbacks(): MessageContextMenuCallbacks {
  return {
    copySelection: vi.fn(),
    copyCode: vi.fn(),
    copyPath: vi.fn(),
    copyUrl: vi.fn(),
    copyImageUrl: vi.fn(),
    openWorkspaceFile: vi.fn(),
    openWorkspaceFileExternal: vi.fn(),
    openExternalLink: vi.fn(),
    viewFullImage: vi.fn(),
    downloadImage: vi.fn(),
    reply: vi.fn(),
    copyMessage: vi.fn(),
    toggleSpeak: vi.fn(),
    viewDetails: vi.fn(),
    copyLink: vi.fn(),
    exportMessage: vi.fn(),
    toggleCollapse: vi.fn(),
    deleteMessage: vi.fn(),
    onMemberAction: vi.fn(),
  };
}

describe("messageContextMenu", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("normalizes #text / SVG targets and filters unsafe link protocols", () => {
    const svgEl = makeElement();
    expect(normalizeTargetElement(svgEl as unknown as EventTarget)).toBe(svgEl);
    expect(normalizeTargetElement({ parentElement: svgEl } as unknown as EventTarget)).toBe(svgEl);
    expect(normalizeTargetElement(null)).toBeNull();

    expect(sanitizeSafeExternalUrl("https://example.com/a?b=1")).toBe("https://example.com/a?b=1");
    expect(sanitizeSafeExternalUrl("http://localhost:3000")).toBe("http://localhost:3000/");
    expect(sanitizeSafeExternalUrl("mailto:dev@example.com")).toBe("mailto:dev@example.com");
    expect(sanitizeSafeExternalUrl("javascript:alert(1)")).toBeNull();
    expect(sanitizeSafeExternalUrl("data:text/html,<h1>x</h1>")).toBeNull();
    expect(sanitizeSafeExternalUrl("file:///C:/secret")).toBeNull();

    const openSpy = vi.fn();
    vi.stubGlobal("window", { location: { href: "https://app.local/" }, open: openSpy });
    openSafeExternalLink("javascript:alert(1)");
    expect(openSpy).not.toHaveBeenCalled();
    openSafeExternalLink("https://example.com/docs");
    expect(openSpy).toHaveBeenCalledWith(
      "https://example.com/docs",
      "_blank",
      "noopener,noreferrer",
    );
  });

  it("snapshots selections strictly within the right-clicked message card", () => {
    const insideText = {} as Node;
    const outsideText = {} as Node;
    const article = makeElement({ containsSet: new Set([insideText]) });

    expect(
      snapshotSelectionWithinElement(
        makeSelection({ text: "  picked text  ", anchorNode: insideText, focusNode: insideText }),
        article,
      ),
    ).toBe("picked text");
    // Cross-card selection rejected
    expect(
      snapshotSelectionWithinElement(
        makeSelection({ text: "other msg", anchorNode: outsideText, focusNode: outsideText }),
        article,
      ),
    ).toBe("");
    // Span across cards rejected
    expect(
      snapshotSelectionWithinElement(
        makeSelection({ text: "cross card", anchorNode: insideText, focusNode: outsideText }),
        article,
      ),
    ).toBe("");
    // Collapsed or whitespace-only rejected
    expect(
      snapshotSelectionWithinElement(
        makeSelection({ text: "   ", anchorNode: insideText, focusNode: insideText }),
        article,
      ),
    ).toBe("");
    expect(
      snapshotSelectionWithinElement(
        makeSelection({
          text: "picked",
          isCollapsed: true,
          anchorNode: insideText,
          focusNode: insideText,
        }),
        article,
      ),
    ).toBe("");
  });

  it("resolves all 7 context hit priority levels accurately", () => {
    const insideText = {} as Node;
    const memberBtn = makeElement({ attrs: { "data-member-action-id": "agent-1" } });
    const codeBlock = makeElement({
      querySelectorMap: { "pre code": { textContent: "const x = 1;" } },
    });
    const fileLink = makeElement({
      dataset: {
        workspaceFilePath: "web/src/App.vue",
        workspaceFileLine: "42",
        workspaceFileColumn: "7",
      },
    });
    const extAnchor = makeElement({
      attrs: { href: "https://conflua.dev/guide" },
    });
    const badAnchor = makeElement({
      attrs: { href: "javascript:void(0)" },
    });
    const imgEl = makeElement({ src: "/api/images/1.png", alt: "shot" });
    const hiddenImg = makeElement({ src: "/api/images/2.png", hidden: true });
    const article = makeElement({
      containsSet: new Set([
        insideText,
        memberBtn,
        codeBlock,
        fileLink,
        extAnchor,
        badAnchor,
        imgEl,
        hiddenImg,
      ]),
    });

    // ① Member button wins over body selection
    expect(
      resolveMessageContextHit({
        target: makeElement({ matches: { "[data-member-action-id]": memberBtn } }),
        articleEl: article,
        selection: makeSelection({ text: "body", anchorNode: insideText, focusNode: insideText }),
      }),
    ).toEqual({ kind: "member", memberId: "agent-1" });

    // ② Selection inside body wins over code/link/image
    expect(
      resolveMessageContextHit({
        target: makeElement({ matches: { ".message-code-block": codeBlock } }),
        articleEl: article,
        selection: makeSelection({ text: "const", anchorNode: insideText, focusNode: insideText }),
      }),
    ).toEqual({ kind: "selection", text: "const" });

    // ③ Code block
    expect(
      resolveMessageContextHit({
        target: makeElement({ matches: { ".message-code-block": codeBlock } }),
        articleEl: article,
      }),
    ).toEqual({ kind: "code", code: "const x = 1;" });

    // ④ Workspace file link with line/column
    expect(
      resolveMessageContextHit({
        target: makeElement({ matches: { "[data-workspace-file-path]": fileLink } }),
        articleEl: article,
        workspaceLinksEnabled: true,
      }),
    ).toEqual({ kind: "workspace-file", path: "web/src/App.vue", line: 42, column: 7 });

    // Disabled workspace links fall through
    expect(
      resolveMessageContextHit({
        target: makeElement({ matches: { "[data-workspace-file-path]": fileLink } }),
        articleEl: article,
        workspaceLinksEnabled: false,
      }),
    ).toEqual({ kind: "message" });

    // ⑤ Safe external link vs unsafe link
    expect(
      resolveMessageContextHit({
        target: makeElement({ matches: { "a[href]": extAnchor } }),
        articleEl: article,
      }),
    ).toEqual({ kind: "link", url: "https://conflua.dev/guide" });
    expect(
      resolveMessageContextHit({
        target: makeElement({ matches: { "a[href]": badAnchor } }),
        articleEl: article,
      }),
    ).toEqual({ kind: "message" });

    // ⑥ Visible image vs hidden failed image
    expect(
      resolveMessageContextHit({
        target: makeElement({ matches: { ".message-image-frame img": imgEl } }),
        articleEl: article,
      }),
    ).toEqual({ kind: "image", src: "/api/images/1.png", alt: "shot", element: imgEl });
    expect(
      resolveMessageContextHit({
        target: makeElement({ matches: { ".message-image-frame img": hiddenImg } }),
        articleEl: article,
      }),
    ).toEqual({ kind: "message" });

    // ⑦ Default message card
    expect(
      resolveMessageContextHit({
        target: makeElement(),
        articleEl: article,
      }),
    ).toEqual({ kind: "message" });
  });

  it("builds menu items for member, context hits, regular message, readonly, local IDE, and optimistic guards", () => {
    const t = createAppI18n("zh-CN").global.t;
    const callbacks = makeCallbacks();
    const base = {
      message: sampleMessage,
      isOptimistic: false,
      readonly: false,
      busy: false,
      speechSupported: true,
      isSpeaking: false,
      showCollapseToggle: true,
      isCollapsed: true,
      canOpenLocalActions: true,
      t,
      callbacks,
    };

    // Regular active message
    expect(
      buildMessageContextMenuItems({ ...base, hit: { kind: "message" } }).map(
        (item) => item.id ?? item.kind,
      ),
    ).toEqual([
      "reply",
      "copy",
      "toggle-speak",
      "separator",
      "view-details",
      "copy-link",
      "export-message",
      "toggle-collapse",
      "separator",
      "delete-message",
    ]);

    // Archived readonly message hides reply & delete
    expect(
      buildMessageContextMenuItems({ ...base, readonly: true, hit: { kind: "message" } }).map(
        (item) => item.id ?? item.kind,
      ),
    ).toEqual([
      "copy",
      "toggle-speak",
      "separator",
      "view-details",
      "copy-link",
      "export-message",
      "toggle-collapse",
    ]);

    // Workspace file shows external IDE only when canOpenLocalActions is true
    expect(
      buildMessageContextMenuItems({
        ...base,
        canOpenLocalActions: true,
        hit: { kind: "workspace-file", path: "a.ts", line: 10 },
      }).map((item) => item.id ?? item.kind),
    ).toEqual([
      "open-file-view",
      "copy-path",
      "open-editor",
      "separator",
      "reply",
      "view-details",
      "copy-link",
    ]);
    expect(
      buildMessageContextMenuItems({
        ...base,
        canOpenLocalActions: false,
        hit: { kind: "workspace-file", path: "a.ts" },
      }).map((item) => item.id ?? item.kind),
    ).toEqual(["open-file-view", "copy-path", "separator", "reply", "view-details", "copy-link"]);

    // Member hit reuses Flow 1.3 memberSidebarAction
    expect(
      buildMessageContextMenuItems({
        ...base,
        readonly: true,
        targetMember: agentMember,
        hit: { kind: "member", memberId: "agent-1" },
      }).map((item) => item.id ?? item.kind),
    ).toEqual(["viewDetails", "filterMessages", "sidebar-sep-2", "copySessionId"]);

    // Optimistic message forbids write/delete/export/member actions
    expect(
      buildMessageContextMenuItems({
        ...base,
        isOptimistic: true,
        hit: { kind: "message" },
      }).map((item) => item.id),
    ).toEqual(["copy"]);
    expect(
      buildMessageContextMenuItems({
        ...base,
        isOptimistic: true,
        hit: { kind: "selection", text: "draft" },
      }).map((item) => item.id),
    ).toEqual(["copy-selection"]);
    expect(
      buildMessageContextMenuItems({
        ...base,
        isOptimistic: true,
        targetMember: agentMember,
        hit: { kind: "member", memberId: "agent-1" },
      }),
    ).toEqual([]);

    // Search result context menu exposes 3 actions
    const onViewContext = vi.fn();
    const onCopyContent = vi.fn();
    const onCopyLink = vi.fn();
    const searchItems = buildSearchResultContextMenuItems({
      t,
      onViewContext,
      onCopyContent,
      onCopyLink,
    });
    expect(searchItems.map((item) => item.id)).toEqual([
      "view-context",
      "copy-content",
      "copy-link",
    ]);
    for (const item of searchItems) {
      if (item.kind !== "separator" && item.kind !== "submenu") {
        void item.onSelect();
      }
    }
    expect(onViewContext).toHaveBeenCalledOnce();
    expect(onCopyContent).toHaveBeenCalledOnce();
    expect(onCopyLink).toHaveBeenCalledOnce();
  });
});
