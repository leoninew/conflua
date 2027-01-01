import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createRenderer, h, ssrContextKey, type Component, type VNode } from "vue";

import MessageQueue from "@/domains/room/MessageQueue.vue";
import { createAppI18n } from "@/i18n";
import { isContextMenuOpen, resetContextMenuForTest, useContextMenu } from "@/services/contextMenu";
import type { RoomMessage } from "@/services/roomApi";

const queuedMessage: RoomMessage = {
  id: "msg-q-1",
  publicationId: "pub-q-1",
  seq: 7,
  senderId: "agent-1",
  senderName: "Agent",
  content: "Queued delivery payload",
  mentionedMemberIds: [],
  recipientIds: [],
  replyToMessageId: null,
  createdAt: "2027-01-01T12:00:00Z",
  deliveries: [],
};

function mountQueue(props: {
  loading?: boolean;
  loadingMore?: boolean;
  removingId?: string | null;
  onSelect?: ReturnType<typeof vi.fn>;
  onRemove?: ReturnType<typeof vi.fn>;
}) {
  let setupState: Record<string, unknown> | undefined;
  const QueueForMount = {
    ...MessageQueue,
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
      h(QueueForMount, {
        messages: [queuedMessage],
        hasMore: false,
        loading: props.loading ?? false,
        loadingMore: props.loadingMore ?? false,
        removingId: props.removingId ?? null,
        error: null,
        removeError: null,
        onSelect: props.onSelect,
        onRemove: props.onRemove,
        onVnodeMounted: (vnode: VNode) => {
          setupState = (vnode.component as unknown as { setupState?: Record<string, unknown> })
            ?.setupState;
        },
      }),
  });
  app.provide(ssrContextKey, { modules: new Set() });
  app.use(createAppI18n("zh-CN"));
  app.mount(root);
  return { setupState: setupState!, unmount: () => app.unmount() };
}

describe("MessageQueue context menu", () => {
  beforeEach(() => {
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

  it("opens view-details and remove-queue-item actions on right-click and enforces busy disable guards", () => {
    const onSelect = vi.fn();
    const onRemove = vi.fn();
    const idle = mountQueue({ onSelect, onRemove });
    const handleRowContextMenu = idle.setupState.handleRowContextMenu as (
      event: MouseEvent,
      message: RoomMessage,
    ) => void;

    handleRowContextMenu(
      {
        clientX: 100,
        clientY: 120,
        currentTarget: null,
        preventDefault: vi.fn(),
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent,
      queuedMessage,
    );
    expect(isContextMenuOpen()).toBe(true);
    const items = useContextMenu().state.items;
    expect(items.map((item) => item.id ?? item.kind)).toEqual([
      "view-details",
      "separator",
      "remove-queue-item",
    ]);

    const viewItem = items[0]!;
    const removeItem = items[2]!;
    if (viewItem.kind !== "separator" && viewItem.kind !== "submenu") {
      void viewItem.onSelect();
    }
    if (removeItem.kind !== "separator" && removeItem.kind !== "submenu") {
      expect(removeItem.disabled).toBe(false);
      void removeItem.onSelect();
    }
    expect(onSelect).toHaveBeenCalledWith(queuedMessage.id);
    expect(onRemove).toHaveBeenCalledWith(queuedMessage.id);
    idle.unmount();

    // Busy removingId disables destructive remove item and prevents emit
    resetContextMenuForTest();
    onRemove.mockClear();
    const busy = mountQueue({ removingId: "msg-other", onSelect, onRemove });
    const busyHandler = busy.setupState.handleRowContextMenu as (
      event: MouseEvent,
      message: RoomMessage,
    ) => void;
    busyHandler(
      {
        clientX: 100,
        clientY: 120,
        currentTarget: null,
        preventDefault: vi.fn(),
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent,
      queuedMessage,
    );
    const busyRemove = useContextMenu().state.items[2]!;
    if (busyRemove.kind !== "separator" && busyRemove.kind !== "submenu") {
      expect(busyRemove.disabled).toBe(true);
      void busyRemove.onSelect();
    }
    expect(onRemove).not.toHaveBeenCalled();
    busy.unmount();
  });
});
