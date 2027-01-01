import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createRenderer, h, ssrContextKey, type Component, type VNode } from "vue";

const { copyTextMock } = vi.hoisted(() => ({
  copyTextMock: vi.fn<(...args: unknown[]) => Promise<void>>(() => Promise.resolve()),
}));

vi.mock("@/utils/clipboard", () => ({
  copyText: (...args: unknown[]) => copyTextMock(...args),
}));

import RoomSearchPanel from "@/domains/room/RoomSearchPanel.vue";
import { createAppI18n } from "@/i18n";
import { isContextMenuOpen, resetContextMenuForTest, useContextMenu } from "@/services/contextMenu";
import type { RoomMessage } from "@/services/roomApi";
import { useToastsStore } from "@/stores/toasts";

const sampleMessage: RoomMessage = {
  id: "msg-search-1",
  publicationId: "pub-1",
  seq: 42,
  senderId: "agent-1",
  senderName: "Agent",
  content: "Search hit content",
  mentionedMemberIds: [],
  recipientIds: [],
  replyToMessageId: null,
  createdAt: "2027-01-01T12:00:00Z",
  deliveries: [],
};

describe("RoomSearchPanel context menu", () => {
  beforeEach(() => {
    copyTextMock.mockReset();
    copyTextMock.mockResolvedValue(undefined);
    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });
    resetContextMenuForTest();
  });

  afterEach(() => {
    resetContextMenuForTest();
    vi.unstubAllGlobals();
  });

  it("opens context menu with view-context, copy-content, and copy-link actions without triggering click", async () => {
    const onViewContext = vi.fn();
    const onCopyLink = vi.fn();
    const pinia = createPinia();
    setActivePinia(pinia);

    let setupState: Record<string, unknown> | undefined;
    const PanelForMount = {
      ...RoomSearchPanel,
      ssrRender: undefined,
      render: () => h("div"),
    } as unknown as Component;
    type TestNode = { type: string; children: TestNode[]; parent: TestNode | null };
    const root: TestNode = { type: "root", children: [], parent: null };
    const { createApp } = createRenderer<TestNode, TestNode>({
      patchProp: () => undefined,
      insert: (child, parent) => {
        child.parent = parent;
        parent.children.push(child);
      },
      remove: () => undefined,
      createElement: (type) => ({ type, children: [], parent: null }),
      createText: () => ({ type: "#text", children: [], parent: null }),
      createComment: () => ({ type: "#comment", children: [], parent: null }),
      setText: () => undefined,
      setElementText: () => undefined,
      parentNode: (node) => node.parent,
      nextSibling: () => null,
    });

    const app = createApp({
      render: () =>
        h(PanelForMount, {
          open: true,
          keyword: "hit",
          results: [sampleMessage],
          members: [],
          loading: false,
          loadingMore: false,
          error: null,
          hasMore: false,
          onViewContext,
          onCopyLink,
          onVnodeMounted: (vnode: VNode) => {
            setupState = (vnode.component as unknown as { setupState?: Record<string, unknown> })
              ?.setupState;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount(root);

    const handleResultContextMenu = setupState?.handleResultContextMenu as (
      event: MouseEvent,
      message: RoomMessage,
    ) => void;
    expect(handleResultContextMenu).toBeTypeOf("function");

    const preventDefault = vi.fn();
    handleResultContextMenu(
      {
        clientX: 120,
        clientY: 160,
        currentTarget: null,
        preventDefault,
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent,
      sampleMessage,
    );
    expect(isContextMenuOpen()).toBe(true);
    expect(preventDefault).toHaveBeenCalledOnce();
    expect(onViewContext).not.toHaveBeenCalled();

    const items = useContextMenu().state.items;
    expect(items.map((item) => item.id)).toEqual(["view-context", "copy-content", "copy-link"]);

    const viewItem = items[0]!;
    const copyItem = items[1]!;
    const linkItem = items[2]!;
    if (viewItem.kind !== "separator" && viewItem.kind !== "submenu") {
      void viewItem.onSelect();
    }
    if (copyItem.kind !== "separator" && copyItem.kind !== "submenu") {
      await copyItem.onSelect();
    }
    if (linkItem.kind !== "separator" && linkItem.kind !== "submenu") {
      void linkItem.onSelect();
    }

    expect(onViewContext).toHaveBeenCalledWith(sampleMessage);
    expect(copyTextMock).toHaveBeenCalledWith("Search hit content");
    expect(onCopyLink).toHaveBeenCalledWith(sampleMessage);
    expect(useToastsStore(pinia).items.at(-1)?.message.key).toBe("notice.copied");

    // Failed clipboard write reports copyFailed toast without throwing
    copyTextMock.mockRejectedValueOnce(new Error("denied"));
    if (copyItem.kind !== "separator" && copyItem.kind !== "submenu") {
      await copyItem.onSelect();
    }
    expect(useToastsStore(pinia).items.at(-1)?.message.key).toBe("notice.copyFailed");

    app.unmount();
  });
});
