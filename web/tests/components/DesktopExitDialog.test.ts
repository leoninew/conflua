import { createPinia } from "pinia";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  effectScope,
  h,
  nextTick,
  ssrContextKey,
  type SetupContext,
} from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import type * as desktopExitModule from "@/services/desktopExit";
import { resetRemoteContextForTest, selectDesktopPeer } from "@/services/remoteContext";
import type * as desktopBridgeModule from "@/services/shell/desktopBridge";
import { desktopPeer } from "../fixtures/desktopPeer";

const dialogMocks = vi.hoisted(() => ({
  override: null as ReturnType<typeof desktopExitModule.useDesktopExitDialog> | null,
}));

const desktopBridgeMocks = vi.hoisted(() => ({
  bridge: undefined as desktopBridgeModule.DesktopShellBridge | undefined,
}));

vi.mock("@/services/shell/desktopBridge", async (importOriginal) => {
  const actual = await importOriginal<typeof desktopBridgeModule>();
  return {
    ...actual,
    getDesktopShellBridge: () =>
      typeof window !== "undefined" &&
      window.__confluaDesktopShell?.kind === "tauri" &&
      desktopBridgeMocks.bridge
        ? desktopBridgeMocks.bridge
        : actual.getDesktopShellBridge(),
  };
});

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
    DialogRoot: (props: { open?: boolean }, { slots }: SetupContext) =>
      props.open ? h("div", { "data-dialog-open": "true" }, slots.default?.()) : null,
    DialogPortal: passthrough,
    DialogOverlay: (_props: Record<string, unknown>, { attrs }: SetupContext) =>
      h("div", { class: attrs.class }),
    DialogContent: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "dialog", class: attrs.class }, slots.default?.()),
    DialogTitle: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("h2", slots.default?.()),
    DialogClose: passthrough,
    DialogTrigger: passthrough,
    CheckboxRoot: (
      props: { modelValue?: boolean; disabled?: boolean },
      { attrs, slots }: SetupContext,
    ) =>
      h(
        "button",
        {
          type: "button",
          role: "checkbox",
          class: attrs.class,
          "data-testid": attrs["data-testid"],
          "aria-checked": String(Boolean(props.modelValue)),
          disabled: props.disabled || undefined,
        },
        slots.default?.(),
      ),
    CheckboxIndicator: passthrough,
  };
});

vi.mock("@/components/SessionLookup.vue", () => ({
  default: {
    name: "SessionLookup",
    props: { sessionId: { type: String, required: true } },
    setup: (props: { sessionId: string }) => () =>
      h("span", { class: "mock-session-lookup" }, props.sessionId),
  },
}));

vi.mock("@/services/desktopExit", async (importOriginal) => {
  const actual = await importOriginal<typeof desktopExitModule>();
  return {
    ...actual,
    useDesktopExitDialog: (options?: desktopExitModule.DesktopExitDialogOptions) =>
      dialogMocks.override ?? actual.useDesktopExitDialog(options),
  };
});

import DesktopExitDialog from "@/components/DesktopExitDialog.vue";
import {
  DEFAULT_EXIT_FORCE_TIMEOUT_MS,
  cancelDesktopExit,
  confirmDesktopExit,
  forceDesktopExit,
  registerDesktopExitHandler,
  useDesktopExitDialog,
} from "@/services/desktopExit";

interface MockNode {
  tag: string;
  props: Record<string, unknown>;
  parent: MockNode | null;
  children: MockNode[];
}

function createMockRenderer() {
  return createRenderer<MockNode, MockNode>({
    patchProp: (el, key, _prev, next) => {
      el.props[key] = next;
    },
    insert(child, parent, anchor) {
      child.parent = parent;
      if (anchor) {
        const index = parent.children.indexOf(anchor);
        if (index >= 0) {
          parent.children.splice(index, 0, child);
          return;
        }
      }
      parent.children.push(child);
    },
    remove(child) {
      if (!child.parent) {
        return;
      }
      const index = child.parent.children.indexOf(child);
      if (index >= 0) {
        child.parent.children.splice(index, 1);
      }
    },
    createElement: (tag) => ({ tag, props: {}, parent: null, children: [] }),
    createText: (text) => ({ tag: "#text", props: { text }, parent: null, children: [] }),
    createComment: (text) => ({ tag: "#comment", props: { text }, parent: null, children: [] }),
    setText: () => {},
    setElementText: () => {},
    parentNode: (node) => node.parent,
    nextSibling: (node) => {
      if (!node.parent) {
        return null;
      }
      const index = node.parent.children.indexOf(node);
      return index >= 0 ? (node.parent.children[index + 1] ?? null) : null;
    },
  });
}

describe("DesktopExitDialog and desktopExit bridge", () => {
  afterEach(() => {
    dialogMocks.override = null;
    desktopBridgeMocks.bridge = undefined;
    resetRemoteContextForTest();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("registers and cleans up window.__confluaRequestDesktopExit", () => {
    const win = {} as Window;
    vi.stubGlobal("window", win);
    const received: number[] = [];

    const cleanup = registerDesktopExitHandler((payload) => {
      received.push(payload.activeSessionCount);
      return true;
    });

    expect(win.__confluaRequestDesktopExit?.({ activeSessionCount: 3 })).toBe(true);
    expect(win.__confluaRequestDesktopExit?.({ activeSessionCount: -2 })).toBe(true);
    expect(received).toEqual([3, 0]);

    cleanup();
    expect(win.__confluaRequestDesktopExit).toBeUndefined();
  });

  it("calls desktop shell snake_case exit API methods and strictly validates responses", async () => {
    const confirm_exit = vi.fn().mockResolvedValue({ status: "closing", failures: [] });
    const force_exit = vi.fn().mockResolvedValue({ status: "closing", failures: [] });
    const cancel_exit = vi.fn().mockResolvedValue({ status: "cancelled" });
    desktopBridgeMocks.bridge = { confirm_exit, force_exit, cancel_exit };
    vi.stubGlobal("window", {
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
    });

    await expect(confirmDesktopExit(true)).resolves.toEqual({ status: "closing", failures: [] });
    expect(confirm_exit).toHaveBeenCalledWith(true);

    await expect(forceDesktopExit()).resolves.toEqual({ status: "closing", failures: [] });
    expect(force_exit).toHaveBeenCalledOnce();

    await expect(cancelDesktopExit()).resolves.toBeUndefined();
    expect(cancel_exit).toHaveBeenCalledOnce();

    for (const invalid of [
      { status: "partial" },
      { status: "partial", failures: [] },
      { status: "partial", failures: [{ sessionId: "s1" }] },
      { status: "closing" },
      { status: "closing", failures: [{ sessionId: "s1" }] },
    ]) {
      confirm_exit.mockResolvedValueOnce(invalid);
      await expect(confirmDesktopExit(true)).rejects.toThrow();
    }

    for (const invalidCancel of [{ status: "error" }, null, "cancelled"]) {
      cancel_exit.mockResolvedValueOnce(invalidCancel);
      await expect(cancelDesktopExit()).rejects.toThrow();
    }

    cancel_exit.mockResolvedValueOnce(undefined);
    await expect(cancelDesktopExit()).resolves.toBeUndefined();
  });

  it("handles default unchecked closeSessions, partial failures, forceExit fallback, and cancel", async () => {
    const confirm_exit = vi.fn();
    const force_exit = vi.fn();
    const cancel_exit = vi.fn().mockResolvedValue({ status: "cancelled" });
    desktopBridgeMocks.bridge = { confirm_exit, force_exit, cancel_exit };
    const win = {
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
    } as unknown as Window;
    vi.stubGlobal("window", win);

    const scope = effectScope();
    try {
      const dialog = scope.run(() => useDesktopExitDialog())!;
      dialog.mount();

      selectDesktopPeer(desktopPeer());
      expect(win.__confluaRequestDesktopExit?.({ activeSessionCount: 2 })).toBe(true);
      expect(dialog.open.value).toBe(true);
      expect(dialog.activeSessionCount.value).toBe(2);
      expect(dialog.closeSessions.value).toBe(false);
      expect(dialog.allowForceExit.value).toBe(false);

      dialog.closeSessions.value = true;
      const failures = [
        {
          sessionId: "sess-1",
          code: "session_close_unknown",
          status: "unknown" as const,
          bindings: [],
        },
      ];
      confirm_exit.mockResolvedValueOnce({ status: "partial", failures });
      await dialog.confirmExit();

      expect(confirm_exit).toHaveBeenCalledWith(true);
      expect(dialog.confirming.value).toBe(false);
      expect(dialog.forcing.value).toBe(false);
      expect(dialog.busy.value).toBe(false);
      expect(dialog.allowForceExit.value).toBe(true);
      expect(dialog.failures.value).toEqual(failures);

      expect(win.__confluaRequestDesktopExit?.({ activeSessionCount: 5 })).toBe(true);
      expect(dialog.open.value).toBe(true);
      expect(dialog.allowForceExit.value).toBe(true);
      expect(dialog.activeSessionCount.value).toBe(2);

      force_exit.mockRejectedValueOnce(new Error("temporary bridge failure"));
      await dialog.forceExit();
      expect(force_exit).toHaveBeenCalledOnce();
      expect(dialog.forcing.value).toBe(false);
      expect(dialog.busy.value).toBe(false);
      expect(dialog.error.value).toEqual({ key: "desktopExit.exitFailed" });

      cancel_exit.mockResolvedValueOnce({ status: "unexpected" });
      dialog.cancel();
      expect(dialog.open.value).toBe(false);
      expect(cancel_exit).toHaveBeenCalledOnce();

      expect(win.__confluaRequestDesktopExit?.({ activeSessionCount: 1 })).toBe(true);
      expect(dialog.closeSessions.value).toBe(false);
      confirm_exit.mockResolvedValueOnce({ status: "partial" });
      await dialog.confirmExit();
      expect(confirm_exit).toHaveBeenLastCalledWith(false);
      expect(dialog.busy.value).toBe(false);
      expect(dialog.allowForceExit.value).toBe(true);
      expect(dialog.failures.value).toEqual([]);
      expect(dialog.error.value).toEqual({ key: "desktopExit.exitFailed" });

      dialog.unmount();
      expect(win.__confluaRequestDesktopExit).toBeUndefined();
    } finally {
      scope.stop();
    }
  });

  it("opens forceExit after timeout while confirmExit is hanging and ignores stale confirmExit results", async () => {
    vi.useFakeTimers();
    let resolveConfirm!: (value: unknown) => void;
    const confirm_exit = vi.fn().mockImplementation(
      () =>
        new Promise((resolve) => {
          resolveConfirm = resolve;
        }),
    );
    const force_exit = vi.fn().mockResolvedValue({ status: "closing", failures: [] });
    desktopBridgeMocks.bridge = { confirm_exit, force_exit };
    const win = {
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
    } as unknown as Window;
    vi.stubGlobal("window", win);

    const scope = effectScope();
    try {
      const dialog = scope.run(() => useDesktopExitDialog())!;
      dialog.mount();

      expect(win.__confluaRequestDesktopExit?.({ activeSessionCount: 3 })).toBe(true);
      const confirmPromise = dialog.confirmExit();

      expect(dialog.confirming.value).toBe(true);
      expect(dialog.forcing.value).toBe(false);
      expect(dialog.busy.value).toBe(true);
      expect(dialog.allowForceExit.value).toBe(false);

      vi.advanceTimersByTime(DEFAULT_EXIT_FORCE_TIMEOUT_MS);
      expect(dialog.confirming.value).toBe(true);
      expect(dialog.forcing.value).toBe(false);
      expect(dialog.busy.value).toBe(true);
      expect(dialog.allowForceExit.value).toBe(true);

      const forcePromise = dialog.forceExit();
      expect(dialog.forcing.value).toBe(true);
      await forcePromise;
      expect(force_exit).toHaveBeenCalledOnce();
      expect(dialog.forcing.value).toBe(true);

      resolveConfirm({
        status: "partial",
        failures: [
          {
            sessionId: "sess-stale",
            code: "session_close_rejected",
            status: "rejected",
            bindings: [],
          },
        ],
      });
      await confirmPromise;

      expect(dialog.failures.value).toEqual([]);
      expect(dialog.error.value).toBeNull();
      expect(dialog.forcing.value).toBe(true);

      dialog.unmount();
    } finally {
      scope.stop();
    }
  });

  it("renders idle close confirmation, active session confirmation, force exit state, and cleans up on unmount", async () => {
    const confirm_exit = vi.fn().mockResolvedValue({ status: "closing", failures: [] });
    desktopBridgeMocks.bridge = { confirm_exit };
    const win = {
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
    } as unknown as Window;
    vi.stubGlobal("window", win);

    const scope = effectScope();
    try {
      const dialog = scope.run(() => useDesktopExitDialog())!;
      dialog.mount();
      dialogMocks.override = dialog;

      // 0 active sessions -> concise exit prompt with confirm action
      expect(win.__confluaRequestDesktopExit?.({ activeSessionCount: 0 })).toBe(true);
      const ssrZeroApp = createSSRApp({ render: () => h(DesktopExitDialog) });
      ssrZeroApp.use(createPinia());
      ssrZeroApp.use(createAppI18n("zh-CN"));
      const zeroHtml = await renderToString(ssrZeroApp);
      expect(zeroHtml).toContain("desktop-exit-overlay");
      expect(zeroHtml).toContain("desktop-exit-dialog");
      expect(zeroHtml).toContain("确定要退出 Conflua 吗？退出将停止本地服务。");
      expect(zeroHtml).toContain("退出");

      // active sessions > 0 -> session count warning + closeSessions checkbox
      expect(win.__confluaRequestDesktopExit?.({ activeSessionCount: 2 })).toBe(true);
      const ssrActiveApp = createSSRApp({ render: () => h(DesktopExitDialog) });
      ssrActiveApp.use(createPinia());
      ssrActiveApp.use(createAppI18n("zh-CN"));
      const activeHtml = await renderToString(ssrActiveApp);
      expect(activeHtml).toContain("当前有 2 个活跃会话");
      expect(activeHtml).toContain("退出时同时关闭活跃会话");

      await dialog.confirmExit();
      expect(confirm_exit).toHaveBeenCalledWith(false);

      // forceExit fallback renders force-exit button
      dialog.allowForceExit.value = true;
      const ssrForceApp = createSSRApp({ render: () => h(DesktopExitDialog) });
      ssrForceApp.use(createPinia());
      ssrForceApp.use(createAppI18n("zh-CN"));
      const forceHtml = await renderToString(ssrForceApp);
      expect(forceHtml).toContain("仍要退出");

      dialog.unmount();
    } finally {
      scope.stop();
    }

    // Lifecycle check via mount/unmount of DesktopExitDialog component itself
    dialogMocks.override = null;
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    const MountedDialog = {
      ...DesktopExitDialog,
      ssrRender: undefined,
      render: () => h("div"),
    };
    const app = renderer.createApp(MountedDialog);
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    app.mount(container);
    await nextTick();
    expect(typeof win.__confluaRequestDesktopExit).toBe("function");

    app.unmount();
    expect(win.__confluaRequestDesktopExit).toBeUndefined();
  });
});
