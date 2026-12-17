import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  KeepAlive,
  createRenderer,
  createSSRApp,
  defineComponent,
  h,
  nextTick,
  ref,
  ssrContextKey,
} from "vue";
import { createMemoryHistory, createRouter } from "vue-router";
import { renderToString } from "vue/server-renderer";

import ClientSettingsPage from "@/domains/remote/ClientSettingsPage.vue";
import ShortcutsSettingsCard from "@/domains/settings/ShortcutsSettingsCard.vue";
import { createAppI18n } from "@/i18n";
import {
  PC_SHORTCUTS,
  clearShortcutBinding,
  getEffectiveShortcutBinding,
  isShortcutRecording,
  resetKeyboardShortcutsForTest,
  setShortcutBinding,
} from "@/services/keyboardShortcuts";
import { useToastsStore } from "@/stores/toasts";

interface MockNode {
  tag: string;
  parent: MockNode | null;
  children: MockNode[];
}

const testRenderer = createRenderer<MockNode, MockNode>({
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

const ShortcutsSettingsCardForMount = {
  ...ShortcutsSettingsCard,
  render: () => null,
} as unknown as typeof ShortcutsSettingsCard;

const ClientSettingsPageForMount = {
  ...ClientSettingsPage,
  render: () => null,
} as unknown as typeof ClientSettingsPage;

function makeKeyEvent(init: {
  code: string;
  key?: string;
  ctrlKey?: boolean;
  metaKey?: boolean;
  shiftKey?: boolean;
  altKey?: boolean;
}): {
  event: KeyboardEvent;
  preventDefault: ReturnType<typeof vi.fn>;
  stopPropagation: ReturnType<typeof vi.fn>;
} {
  const preventDefault = vi.fn();
  const stopPropagation = vi.fn();
  const event = {
    code: init.code,
    key: init.key ?? "",
    ctrlKey: Boolean(init.ctrlKey),
    metaKey: Boolean(init.metaKey),
    shiftKey: Boolean(init.shiftKey),
    altKey: Boolean(init.altKey),
    isComposing: false,
    keyCode: 0,
    preventDefault,
    stopPropagation,
  } as unknown as KeyboardEvent;
  return { event, preventDefault, stopPropagation };
}

function mountCard(locale: "zh-CN" | "en" = "zh-CN") {
  const pinia = createPinia();
  setActivePinia(pinia);
  const container: MockNode = { tag: "root", parent: null, children: [] };
  let exposed: InstanceType<typeof ShortcutsSettingsCard> | null = null;
  const app = testRenderer.createApp({
    render: () =>
      h(ShortcutsSettingsCardForMount, {
        ref: (instance: unknown) => {
          exposed = instance as InstanceType<typeof ShortcutsSettingsCard> | null;
        },
      }),
  });
  app.provide(ssrContextKey, { modules: new Set() });
  app.use(pinia);
  app.use(createAppI18n(locale));
  app.mount(container);

  if (!exposed) {
    throw new Error("Failed to capture ShortcutsSettingsCard instance");
  }

  return {
    exposed: exposed as InstanceType<typeof ShortcutsSettingsCard>,
    toasts: useToastsStore(pinia),
    unmount: () => app.unmount(),
  };
}

describe("ShortcutsSettingsCard", () => {
  beforeEach(() => {
    resetKeyboardShortcutsForTest();
    vi.stubGlobal("navigator", {
      platform: "Win32",
      userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
    });
  });

  afterEach(() => {
    resetKeyboardShortcutsForTest();
    vi.unstubAllGlobals();
  });

  it("renders all three groups, reflects customized/disabled states, and disables Reset All by default", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const defaultApp = createSSRApp({ render: () => h(ShortcutsSettingsCard) });
    defaultApp.use(pinia);
    defaultApp.use(createAppI18n("zh-CN"));
    const defaultHtml = await renderToString(defaultApp);

    expect(defaultHtml).toContain('id="settings-shortcuts"');
    expect(defaultHtml).toContain("切换");
    expect(defaultHtml).toContain("聊天与频道");
    expect(defaultHtml).toContain("工作区与面板");
    expect((defaultHtml.match(/class="shortcuts-settings-item"/g) ?? []).length).toBe(
      PC_SHORTCUTS.length,
    );
    expect(defaultHtml).toMatch(
      /class="app-button secondary-button shortcuts-reset-all-btn"[^>]*disabled/,
    );

    setShortcutBinding("switch-project", { code: "KeyP", keyFallback: "p", mod: true });
    clearShortcutBinding("switch-device");

    const customApp = createSSRApp({ render: () => h(ShortcutsSettingsCard) });
    customApp.use(pinia);
    customApp.use(createAppI18n("zh-CN"));
    const customHtml = await renderToString(customApp);

    expect(customHtml).toContain("已自定义");
    expect(customHtml).toContain("已取消");
    expect(customHtml).toContain("未设置");
    expect(customHtml).toContain(">Ctrl</kbd>");
    expect(customHtml).toContain(">P</kbd>");
    expect(customHtml).not.toMatch(
      /class="app-button secondary-button shortcuts-reset-all-btn"[^>]*disabled/,
    );
  });

  it("records valid combos, ignores modifier-only, reports validation errors, and handles Escape/Backspace/Delete", () => {
    const mounted = mountCard("zh-CN");
    const card = mounted.exposed;

    // Enter recording mode -> sets global pause lock
    card.startRecording("switch-project");
    expect(card.recordingId).toBe("switch-project");
    expect(isShortcutRecording()).toBe(true);

    // Modifier-only keeps recording without error or saving
    card.handleRecordKeydown(
      "switch-project",
      makeKeyEvent({ code: "ControlLeft", key: "Control", ctrlKey: true }).event,
    );
    expect(isShortcutRecording()).toBe(true);
    expect(card.inlineError).toBeNull();

    // Missing modifier -> inline validation error, keeps recording
    card.handleRecordKeydown("switch-project", makeKeyEvent({ code: "KeyP", key: "p" }).event);
    expect(card.inlineError).toEqual({ id: "switch-project", reason: "missing_modifier" });
    expect(card.formatValidationError("missing_modifier")).toContain("Ctrl");
    expect(isShortcutRecording()).toBe(true);

    // Reserved browser shortcut -> inline validation error, keeps recording
    card.handleRecordKeydown(
      "switch-project",
      makeKeyEvent({ code: "KeyW", key: "w", ctrlKey: true }).event,
    );
    expect(card.inlineError).toEqual({ id: "switch-project", reason: "reserved_browser" });
    expect(card.formatValidationError("reserved_browser")).toContain("浏览器核心保留快捷键");
    expect(isShortcutRecording()).toBe(true);

    // Unsupported key -> inline validation error
    card.handleRecordKeydown("switch-project", makeKeyEvent({ code: "Tab", key: "Tab" }).event);
    expect(card.inlineError).toEqual({ id: "switch-project", reason: "unsupported_key" });
    expect(card.formatValidationError("unsupported_key")).toContain("不支持将此按键设为快捷键");

    // Escape cancels recording and releases pause lock without altering binding
    const esc = makeKeyEvent({ code: "Escape", key: "Escape" });
    card.handleRecordKeydown("switch-project", esc.event);
    expect(esc.preventDefault).toHaveBeenCalled();
    expect(esc.stopPropagation).toHaveBeenCalled();
    expect(card.recordingId).toBeNull();
    expect(card.inlineError).toBeNull();
    expect(isShortcutRecording()).toBe(false);
    expect(getEffectiveShortcutBinding("switch-project")?.code).toBe("KeyK");

    // Re-enter recording via toggle and press valid combo Ctrl + P
    card.toggleRecording("switch-project");
    expect(isShortcutRecording()).toBe(true);
    card.handleRecordKeydown(
      "switch-project",
      makeKeyEvent({ code: "KeyP", key: "p", ctrlKey: true }).event,
    );
    expect(isShortcutRecording()).toBe(false);
    expect(card.recordingId).toBeNull();
    expect(getEffectiveShortcutBinding("switch-project")).toEqual({
      code: "KeyP",
      keyFallback: "p",
      mod: true,
    });
    expect(mounted.toasts.items.at(-1)?.message.key).toBe("shortcuts.settings.savedToast");

    // Enter recording again and press Backspace -> clears binding and releases lock
    card.startRecording("switch-project");
    expect(isShortcutRecording()).toBe(true);
    card.handleRecordKeydown(
      "switch-project",
      makeKeyEvent({ code: "Backspace", key: "Backspace" }).event,
    );
    expect(isShortcutRecording()).toBe(false);
    expect(getEffectiveShortcutBinding("switch-project")).toBeNull();
    expect(mounted.toasts.items.at(-1)?.message.key).toBe("shortcuts.settings.clearedToast");

    // Delete key also clears binding and releases lock
    card.startRecording("switch-device");
    expect(isShortcutRecording()).toBe(true);
    card.handleRecordKeydown(
      "switch-device",
      makeKeyEvent({ code: "Delete", key: "Delete" }).event,
    );
    expect(isShortcutRecording()).toBe(false);
    expect(getEffectiveShortcutBinding("switch-device")).toBeNull();

    mounted.unmount();
  });

  it("detects conflicts on record and reset, supports replacing the conflicting shortcut, and resets all", () => {
    const mounted = mountCard("zh-CN");
    const card = mounted.exposed;

    // Record Ctrl+J (default for switch-device) onto switch-project -> conflict state
    card.startRecording("switch-project");
    card.handleRecordKeydown(
      "switch-project",
      makeKeyEvent({ code: "KeyJ", key: "j", ctrlKey: true }).event,
    );
    expect(card.pendingConflict).toEqual({
      id: "switch-project",
      combo: { code: "KeyJ", keyFallback: "j", mod: true },
      conflictId: "switch-device",
      source: "record",
    });

    // Confirm Replace -> switch-project takes Ctrl+J, switch-device becomes null, lock released
    card.confirmConflict();
    expect(isShortcutRecording()).toBe(false);
    expect(card.pendingConflict).toBeNull();
    expect(getEffectiveShortcutBinding("switch-project")).toEqual({
      code: "KeyJ",
      keyFallback: "j",
      mod: true,
    });
    expect(getEffectiveShortcutBinding("switch-device")).toBeNull();
    expect(mounted.toasts.items.at(-1)?.message.key).toBe("shortcuts.settings.savedToast");

    // Reset switch-device -> conflicts with switch-project which currently holds Ctrl+J
    card.handleReset("switch-device");
    expect(card.pendingConflict).toEqual({
      id: "switch-device",
      combo: { code: "KeyJ", keyFallback: "j", mod: true },
      conflictId: "switch-project",
      source: "reset",
    });

    // Cancel first, verify nothing changed
    card.cancelConflict();
    expect(card.pendingConflict).toBeNull();
    expect(getEffectiveShortcutBinding("switch-device")).toBeNull();

    // Trigger reset again and Replace -> switch-device restored, switch-project cleared
    card.handleReset("switch-device");
    card.confirmConflict();
    expect(getEffectiveShortcutBinding("switch-device")?.code).toBe("KeyJ");
    expect(getEffectiveShortcutBinding("switch-project")).toBeNull();
    expect(mounted.toasts.items.at(-1)?.message.key).toBe("shortcuts.settings.resetToast");

    // Clear another item directly
    card.handleClear("focus-composer");
    expect(getEffectiveShortcutBinding("focus-composer")).toBeNull();
    expect(mounted.toasts.items.at(-1)?.message.key).toBe("shortcuts.settings.clearedToast");

    // Reset all restores everything
    card.handleResetAll();
    expect(getEffectiveShortcutBinding("switch-project")?.code).toBe("KeyK");
    expect(getEffectiveShortcutBinding("focus-composer")?.code).toBe("KeyI");
    expect(mounted.toasts.items.at(-1)?.message.key).toBe("shortcuts.settings.resetAllDone");

    mounted.unmount();
  });

  it("always releases the recording lock on blur, unmount, and KeepAlive deactivation", async () => {
    // 1. Blur releases lock
    const mounted = mountCard("zh-CN");
    mounted.exposed.startRecording("switch-project");
    expect(isShortcutRecording()).toBe(true);
    mounted.exposed.handleRecordBlur("switch-project");
    expect(isShortcutRecording()).toBe(false);

    // 2. Unmount while recording releases lock
    mounted.exposed.startRecording("switch-project");
    expect(isShortcutRecording()).toBe(true);
    mounted.unmount();
    expect(isShortcutRecording()).toBe(false);

    // 3. KeepAlive deactivation while recording releases lock
    const showCard = ref(true);
    const Placeholder = defineComponent({ render: () => h("div", "other") });
    const pinia = createPinia();
    setActivePinia(pinia);
    const container: MockNode = { tag: "root", parent: null, children: [] };
    let keepAliveExposed: InstanceType<typeof ShortcutsSettingsCard> | null = null;
    const app = testRenderer.createApp({
      render: () =>
        h(KeepAlive, null, {
          default: () =>
            showCard.value
              ? h(ShortcutsSettingsCardForMount, {
                  ref: (instance: unknown) => {
                    keepAliveExposed = instance as InstanceType<
                      typeof ShortcutsSettingsCard
                    > | null;
                  },
                })
              : h(Placeholder),
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount(container);

    expect(keepAliveExposed).not.toBeNull();
    keepAliveExposed!.startRecording("switch-project");
    expect(isShortcutRecording()).toBe(true);

    showCard.value = false;
    await nextTick();
    expect(isShortcutRecording()).toBe(false);
    app.unmount();
  });

  it("mounts ShortcutsSettingsCard in ClientSettingsPage only on PC viewports and scrolls to #settings-shortcuts", async () => {
    const router = createRouter({
      history: createMemoryHistory(),
      routes: [{ path: "/client-settings", component: ClientSettingsPage }],
    });
    await router.push("/client-settings#settings-shortcuts");
    await router.isReady();

    const pinia = createPinia();
    setActivePinia(pinia);

    // Desktop PC viewport -> mounted
    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });
    const pcApp = createSSRApp({ render: () => h(ClientSettingsPage) });
    pcApp.use(pinia);
    pcApp.use(router);
    pcApp.use(createAppI18n("zh-CN"));
    const pcHtml = await renderToString(pcApp);
    expect(pcHtml).toContain('id="settings-shortcuts"');

    // Mobile viewport -> hidden
    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: true,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });
    const mobileApp = createSSRApp({ render: () => h(ClientSettingsPage) });
    mobileApp.use(pinia);
    mobileApp.use(router);
    mobileApp.use(createAppI18n("zh-CN"));
    const mobileHtml = await renderToString(mobileApp);
    expect(mobileHtml).not.toContain('id="settings-shortcuts"');

    // Hash scroll on mount when PC
    const scrollIntoView = vi.fn();
    const focus = vi.fn();
    const mockSection = {
      querySelector: () => ({ focus }),
      focus,
      scrollIntoView,
    } as unknown as HTMLElement;
    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });
    vi.stubGlobal("document", {
      getElementById: (id: string) => (id === "settings-shortcuts" ? mockSection : null),
    });

    const container: MockNode = { tag: "root", parent: null, children: [] };
    const mountedClientApp = testRenderer.createApp({
      render: () => h(ClientSettingsPageForMount),
    });
    mountedClientApp.provide(ssrContextKey, { modules: new Set() });
    mountedClientApp.use(pinia);
    mountedClientApp.use(router);
    mountedClientApp.use(createAppI18n("zh-CN"));
    mountedClientApp.mount(container);
    await nextTick();
    await nextTick();

    expect(focus).toHaveBeenCalledWith({ preventScroll: true });
    expect(scrollIntoView).toHaveBeenCalledWith({ block: "start" });
    mountedClientApp.unmount();
  });
});
