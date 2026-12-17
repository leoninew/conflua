import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createRenderer, createSSRApp, h, ssrContextKey, type SetupContext } from "vue";
import { createMemoryHistory, createRouter } from "vue-router";
import { renderToString } from "vue/server-renderer";

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
    DialogRoot: (props: { open?: boolean }, { slots }: SetupContext) =>
      props.open ? h("div", { "data-dialog-open": "true" }, slots.default?.()) : null,
    DialogPortal: passthrough,
    DialogOverlay: () => h("div", { class: "dialog-overlay" }),
    DialogContent: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "dialog", class: attrs.class }, slots.default?.()),
    DialogTitle: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("h2", slots.default?.()),
    DialogClose: passthrough,
    DialogTrigger: passthrough,
  };
});

import ShortcutsHelpDialog from "@/components/ShortcutsHelpDialog.vue";
import { createAppI18n } from "@/i18n";
import {
  PC_SHORTCUTS,
  clearShortcutBinding,
  resetKeyboardShortcutsForTest,
  setShortcutBinding,
} from "@/services/keyboardShortcuts";
import { enableRemoteMode, resetRemoteContextForTest } from "@/services/remoteContext";

async function makeTestRouter() {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: "/", name: "room", component: { render: () => h("div") } },
      { path: "/preferences", name: "preferences", component: { render: () => h("div") } },
      {
        path: "/client-settings",
        name: "client-settings",
        component: { render: () => h("div") },
      },
    ],
  });
  await router.push("/");
  await router.isReady();
  return router;
}

describe("ShortcutsHelpDialog", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
    resetKeyboardShortcutsForTest();
    vi.stubGlobal("navigator", {
      platform: "Win32",
      userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
    });
  });

  afterEach(() => {
    resetRemoteContextForTest();
    resetKeyboardShortcutsForTest();
    vi.unstubAllGlobals();
  });

  it("renders all three groups, reflects customized and unset shortcuts, and includes footer links", async () => {
    setShortcutBinding("switch-project", { code: "KeyP", keyFallback: "p", mod: true });
    clearShortcutBinding("switch-device");

    const router = await makeTestRouter();
    const app = createSSRApp({
      render: () => h(ShortcutsHelpDialog, { open: true }),
    });
    app.use(router);
    app.use(createAppI18n("zh-CN"));

    const html = await renderToString(app);

    // Three group titles and all 13 action rows + 2 fixed composer rows in chat group
    expect(html).toContain("切换");
    expect(html).toContain("聊天与频道");
    expect(html).toContain("工作区与面板");
    expect((html.match(/class="shortcuts-help-row"/g) ?? []).length).toBe(PC_SHORTCUTS.length + 2);

    // Updated custom shortcut (Ctrl + P) & cancelled shortcut (未设置)
    expect(html).toContain("切换项目（项目总览）");
    expect(html).toContain(">Ctrl</kbd>");
    expect(html).toContain(">P</kbd>");
    expect(html).toContain("切换设备");
    expect(html).toContain('class="shortcuts-help-unset"');
    expect(html).toContain(">未设置</span>");

    // Composer Enter & Shift+Enter rendered as standard kbd entries inside chat group, no footer note
    const chatGroupMatch = html.match(/<section[^>]*><h3[^>]*>聊天与频道<\/h3>[\s\S]*?<\/section>/);
    expect(chatGroupMatch?.[0]).toContain("发送消息（输入框内）");
    expect(chatGroupMatch?.[0]).toContain("换行（输入框内）");
    expect(chatGroupMatch?.[0]).toMatch(/<kbd class="shortcuts-help-kbd"[^>]*>Enter<\/kbd>/);
    expect(chatGroupMatch?.[0]).toMatch(/<kbd class="shortcuts-help-kbd"[^>]*>Shift<\/kbd>/);

    expect(html).not.toContain("shortcuts-help-note");
    expect(html).not.toContain("输入框内：Enter 发送");
    expect(html).toContain("在设置中管理快捷键");
  });

  it("renders nothing when closed and formats macOS symbols on macOS", async () => {
    vi.stubGlobal("navigator", {
      platform: "MacIntel",
      userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)",
    });

    const router = await makeTestRouter();

    const closedApp = createSSRApp({
      render: () => h(ShortcutsHelpDialog, { open: false }),
    });
    closedApp.use(router);
    closedApp.use(createAppI18n("en"));
    expect(await renderToString(closedApp)).toBe("<!---->");

    const openApp = createSSRApp({
      render: () => h(ShortcutsHelpDialog, { open: true }),
    });
    openApp.use(router);
    openApp.use(createAppI18n("en"));
    const html = await renderToString(openApp);
    expect(html).toContain("Switching");
    expect(html).toContain("Chat &amp; Channels");
    expect(html).toContain("Workspace");
    expect(html).toContain(">⌘</kbd>");
    expect(html).toContain(">⇧</kbd>");
    expect(html).toContain(">⌥</kbd>");
    expect(html).toContain("Send message (in composer)");
    expect(html).toContain("New line (in composer)");
    expect(html).toContain(">Enter</kbd>");
    expect(html).not.toContain("shortcuts-help-note");
  });

  it("targets preferences in local mode and client-settings in remote browser mode", async () => {
    const router = await makeTestRouter();
    const pushSpy = vi.spyOn(router, "push").mockResolvedValue(undefined);
    const onClose = vi.fn();
    const onUpdateOpen = vi.fn();

    interface MockNode {
      tag: string;
      parent: MockNode | null;
      children: MockNode[];
    }
    const renderer = createRenderer<MockNode, MockNode>({
      patchProp: () => undefined,
      insert(child, parent, anchor) {
        child.parent = parent;
        if (anchor) {
          const index = parent.children.indexOf(anchor);
          if (index !== -1) {
            parent.children.splice(index, 0, child);
            return;
          }
        }
        parent.children.push(child);
      },
      remove(child) {
        const parent = child.parent;
        if (parent) {
          const index = parent.children.indexOf(child);
          if (index !== -1) {
            parent.children.splice(index, 1);
          }
          child.parent = null;
        }
      },
      createElement: (tag): MockNode => ({ tag, parent: null, children: [] }),
      createText: (): MockNode => ({ tag: "#text", parent: null, children: [] }),
      createComment: (): MockNode => ({ tag: "#comment", parent: null, children: [] }),
      setText: () => undefined,
      setElementText: () => undefined,
      parentNode: (node) => node.parent,
      nextSibling: (node) => {
        const parent = node.parent;
        if (!parent) {
          return null;
        }
        const index = parent.children.indexOf(node);
        return index >= 0 && index + 1 < parent.children.length ? parent.children[index + 1] : null;
      },
    });

    const ShortcutsHelpDialogForMount = {
      ...ShortcutsHelpDialog,
      render: () => null,
    } as unknown as typeof ShortcutsHelpDialog;
    const container: MockNode = { tag: "root", parent: null, children: [] };
    let exposed: InstanceType<typeof ShortcutsHelpDialog> | null = null;
    const localApp = renderer.createApp({
      render: () =>
        h(ShortcutsHelpDialogForMount, {
          open: true,
          onClose,
          "onUpdate:open": onUpdateOpen,
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof ShortcutsHelpDialog> | null;
          },
        }),
    });
    localApp.provide(ssrContextKey, { modules: new Set() });
    localApp.use(router);
    localApp.use(createAppI18n("en"));
    localApp.mount(container);

    expect(exposed).not.toBeNull();
    exposed!.openShortcutSettings();
    expect(onUpdateOpen).toHaveBeenCalledWith(false);
    expect(onClose).toHaveBeenCalledOnce();
    expect(pushSpy).toHaveBeenCalledWith({
      name: "preferences",
      hash: "#settings-shortcuts",
    });
    localApp.unmount();

    // Remote browser mode routes to client-settings
    enableRemoteMode("pc-remote-01");
    pushSpy.mockClear();
    exposed = null;

    const remoteApp = renderer.createApp({
      render: () =>
        h(ShortcutsHelpDialogForMount, {
          open: true,
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof ShortcutsHelpDialog> | null;
          },
        }),
    });
    remoteApp.provide(ssrContextKey, { modules: new Set() });
    remoteApp.use(router);
    remoteApp.use(createAppI18n("en"));
    remoteApp.mount(container);

    expect(exposed).not.toBeNull();
    exposed!.openShortcutSettings();
    expect(pushSpy).toHaveBeenCalledWith({
      name: "client-settings",
      hash: "#settings-shortcuts",
    });
    remoteApp.unmount();
  });
});
