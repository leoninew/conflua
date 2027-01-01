import { createPinia, setActivePinia } from "pinia";
import { describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  h,
  nextTick,
  ssrContextKey,
  type Component,
  type SetupContext,
  type VNode,
} from "vue";
import { renderToString } from "vue/server-renderer";

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();
  return {
    ...actual,
    Primitive: (props: { as?: string }, { attrs, slots }: SetupContext) =>
      h(props.as || "div", attrs, slots.default?.()),
    DialogRoot: (props: { open?: boolean }, { slots }: SetupContext) =>
      props.open ? h("div", { role: "dialog" }, slots.default?.()) : null,
    DialogPortal: passthrough,
    DialogOverlay: () => null,
    DialogContent: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("div", { class: "dialog-content" }, slots.default?.()),
    DialogTitle: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("h2", slots.default?.()),
    DialogClose: passthrough,
  };
});

import RoomSetupDialog from "@/domains/room/RoomSetupDialog.vue";
import { createAppI18n } from "@/i18n";
import type { Room, UpdateRoom } from "@/services/roomApi";

interface MockNode {
  tag: string;
  parent: MockNode | null;
  children: MockNode[];
}

function mountSetupDialog(room: Room, onUpdateRoom: (payload: UpdateRoom) => void) {
  const renderer = createRenderer<MockNode, MockNode>({
    patchProp: () => undefined,
    insert: (child, parent) => {
      child.parent = parent;
      parent.children.push(child);
    },
    remove: () => undefined,
    createElement: (tag): MockNode => ({ tag, parent: null, children: [] }),
    createText: (): MockNode => ({ tag: "#text", parent: null, children: [] }),
    createComment: (): MockNode => ({ tag: "#comment", parent: null, children: [] }),
    setText: () => undefined,
    setElementText: () => undefined,
    parentNode: (node) => node.parent,
    nextSibling: () => null,
  });

  let setupState: Record<string, unknown> | undefined;
  const DialogMount = {
    ...RoomSetupDialog,
    ssrRender: undefined,
    render: () => null,
  } as unknown as Component;

  const pinia = createPinia();
  setActivePinia(pinia);
  const app = renderer.createApp({
    setup: () => () =>
      h(DialogMount, {
        mode: "room",
        room,
        saving: false,
        error: null,
        onUpdateRoom,
        onVnodeMounted: (vnode: VNode) => {
          setupState = (vnode.component as unknown as { setupState?: Record<string, unknown> })
            ?.setupState;
        },
      }),
  });
  app.provide(ssrContextKey, { modules: new Set() });
  app.use(pinia);
  app.use(createAppI18n("zh-CN"));
  app.mount({ tag: "root", parent: null, children: [] });

  return { app, state: setupState! };
}

describe("RoomSetupDialog direct room workspace lock", () => {
  const directRoom: Room = {
    id: "direct-1",
    name: "Chats",
    roomKind: "direct",
    workspacePath: "/home/alice/.conflua/chats",
    rawWorkspacePath: "/home/alice/.conflua/chats",
    description: "",
  };
  const regularRoom: Room = {
    id: "room-1",
    name: "Conflua",
    roomKind: "project",
    workspacePath: "/home/alice/conflua",
    rawWorkspacePath: "/home/alice/conflua",
    description: "",
  };

  it("renders workspacePath as readonly without browse button for direct rooms and editable with browse for regular rooms", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const i18n = createAppI18n("zh-CN");

    const directApp = createSSRApp({
      render: () =>
        h(RoomSetupDialog, {
          mode: "room",
          room: directRoom,
          saving: false,
          error: null,
        }),
    });
    directApp.use(pinia);
    directApp.use(i18n);
    const directHtml = await renderToString(directApp);
    expect(directHtml).toContain('id="setup-path"');
    expect(directHtml).toContain("readonly");
    expect(directHtml).toContain("is-readonly");
    expect(directHtml).toContain('aria-describedby="setup-path-locked-hint"');
    expect(directHtml).toContain(i18n.global.t("setup.directRoomPathLocked"));
    expect(directHtml).not.toContain(i18n.global.t("setup.browsePathLabel"));
    expect(directHtml).not.toContain(i18n.global.t("setup.clearPath"));

    const regularApp = createSSRApp({
      render: () =>
        h(RoomSetupDialog, {
          mode: "room",
          room: regularRoom,
          saving: false,
          error: null,
        }),
    });
    regularApp.use(pinia);
    regularApp.use(i18n);
    const regularHtml = await renderToString(regularApp);
    expect(regularHtml).toContain('id="setup-path"');
    expect(regularHtml).not.toContain("is-readonly");
    expect(regularHtml).not.toContain("setup-path-locked-hint");
    expect(regularHtml).toContain(i18n.global.t("setup.browsePathLabel"));
  });

  it("omits workspacePath when submitting direct room updates and preserves it for regular projects", async () => {
    const onDirectUpdate = vi.fn();
    const directMounted = mountSetupDialog(directRoom, onDirectUpdate);
    try {
      directMounted.state.name = "  Direct Chats  ";
      directMounted.state.workspacePath = "/tmp/attempt-override";
      await nextTick();
      (directMounted.state.submit as () => void)();
      expect(onDirectUpdate).toHaveBeenCalledOnce();
      expect(onDirectUpdate).toHaveBeenCalledWith({ name: "Direct Chats" });
      expect("workspacePath" in (onDirectUpdate.mock.calls[0]?.[0] ?? {})).toBe(false);
    } finally {
      directMounted.app.unmount();
    }

    const onRegularUpdate = vi.fn();
    const regularMounted = mountSetupDialog(regularRoom, onRegularUpdate);
    try {
      regularMounted.state.name = "Conflua Renamed";
      regularMounted.state.workspacePath = "/home/alice/conflua-v2";
      await nextTick();
      (regularMounted.state.submit as () => void)();
      expect(onRegularUpdate).toHaveBeenCalledOnce();
      expect(onRegularUpdate).toHaveBeenCalledWith({
        name: "Conflua Renamed",
        workspacePath: "/home/alice/conflua-v2",
      });
    } finally {
      regularMounted.app.unmount();
    }
  });
});
