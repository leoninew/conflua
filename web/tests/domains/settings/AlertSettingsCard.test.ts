import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createRenderer, createSSRApp, h, nextTick, ssrContextKey, type SetupContext } from "vue";
import { createMemoryHistory, createRouter } from "vue-router";
import { renderToString } from "vue/server-renderer";

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    SwitchRoot: (
      props: { modelValue?: boolean; disabled?: boolean; id?: string },
      { slots }: SetupContext,
    ) =>
      h(
        "button",
        {
          type: "button",
          role: "switch",
          id: props.id,
          "aria-checked": props.modelValue ? "true" : "false",
          disabled: props.disabled || undefined,
        },
        slots.default?.(),
      ),
    SwitchThumb: () => h("span"),
    RadioGroupRoot: (
      props: { disabled?: boolean; modelValue?: string },
      { attrs, slots }: SetupContext,
    ) =>
      h(
        "div",
        {
          role: "radiogroup",
          class: attrs.class,
          "data-disabled": props.disabled ? "" : undefined,
          "data-value": props.modelValue,
        },
        slots.default?.(),
      ),
    RadioGroupItem: (props: { value?: string }, { attrs, slots }: SetupContext) =>
      h(
        "button",
        { type: "button", role: "radio", class: attrs.class, "data-value": props.value },
        slots.default?.(),
      ),
  };
});

import ClientSettingsPage from "@/domains/remote/ClientSettingsPage.vue";
import AlertSettingsCard from "@/domains/settings/AlertSettingsCard.vue";
import { createAppI18n } from "@/i18n";
import { resetMessageAlertsForTest, useAlertPreferences } from "@/services/messageAlerts";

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

const AlertSettingsCardForMount = {
  ...AlertSettingsCard,
  render: () => null,
} as unknown as typeof AlertSettingsCard;

const ClientSettingsPageForMount = {
  ...ClientSettingsPage,
  render: () => null,
} as unknown as typeof ClientSettingsPage;

function makeMockAudioContext() {
  const resume = vi.fn().mockResolvedValue(undefined);
  const start = vi.fn();
  const stop = vi.fn();
  const setValueAtTime = vi.fn();
  const exponentialRampToValueAtTime = vi.fn();
  const connect = vi.fn();
  const close = vi.fn().mockResolvedValue(undefined);

  class MockAudioContext {
    state = "suspended";
    currentTime = 0;
    destination = {};
    resume = resume;
    close = close;
    createOscillator = () => ({
      type: "sine",
      frequency: { setValueAtTime },
      connect,
      start,
      stop,
    });
    createGain = () => ({
      gain: { setValueAtTime, exponentialRampToValueAtTime },
      connect,
    });
  }

  return { MockAudioContext, resume, start };
}

function mountCard(locale: "zh-CN" | "en" = "zh-CN") {
  const pinia = createPinia();
  setActivePinia(pinia);
  const container: MockNode = { tag: "root", parent: null, children: [] };
  let exposed: InstanceType<typeof AlertSettingsCard> | null = null;
  const app = testRenderer.createApp({
    render: () =>
      h(AlertSettingsCardForMount, {
        ref: (instance: unknown) => {
          exposed = instance as InstanceType<typeof AlertSettingsCard> | null;
        },
      }),
  });
  app.provide(ssrContextKey, { modules: new Set() });
  app.use(pinia);
  app.use(createAppI18n(locale));
  app.mount(container);

  if (!exposed) {
    throw new Error("Failed to capture AlertSettingsCard instance");
  }

  return {
    exposed: exposed as InstanceType<typeof AlertSettingsCard>,
    unmount: () => app.unmount(),
  };
}

describe("AlertSettingsCard", () => {
  beforeEach(() => {
    resetMessageAlertsForTest();
  });

  afterEach(() => {
    resetMessageAlertsForTest();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("renders unsupported hint and disables desktop switch & scope selector when Notification is unavailable", async () => {
    const app = createSSRApp({ render: () => h(AlertSettingsCard) });
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    expect(html).toContain('id="settings-alerts"');
    expect(html).toContain("失焦系统通知");
    expect(html).toContain("当前运行环境不支持浏览器系统通知");
    expect(html).toContain("消息到达轻提示音");
    expect(html).toContain("试听");
    expect(html).toContain("remote-text-link alert-test-sound-link");
    expect(html).not.toContain("secondary-button");
    expect(html).toMatch(/role="switch"[^>]*disabled/);
    expect(html).toMatch(/role="radiogroup"[^>]*data-disabled/);

    const enApp = createSSRApp({ render: () => h(AlertSettingsCard) });
    enApp.use(createAppI18n("en"));
    const enHtml = await renderToString(enApp);
    expect(enHtml).toContain("System notifications");
    expect(enHtml).not.toContain("Desktop notifications");
    expect(enHtml).not.toContain("desktop notifications");
  });

  it("shows permissionDeniedHint when browser permission is denied and activates scope when sound is enabled", async () => {
    class DeniedNotification {
      static permission: NotificationPermission = "denied";
      static requestPermission = vi.fn().mockResolvedValue("denied");
    }
    vi.stubGlobal("window", { Notification: DeniedNotification });
    vi.stubGlobal("Notification", DeniedNotification);

    const deniedApp = createSSRApp({ render: () => h(AlertSettingsCard) });
    deniedApp.use(createAppI18n("zh-CN"));
    const deniedHtml = await renderToString(deniedApp);

    expect(deniedHtml).toContain("浏览器已阻止通知权限");
    expect(deniedHtml).not.toContain('data-notice="unsupported"');

    // Enabling sound activates the scope radio group
    const { setSound } = useAlertPreferences();
    setSound(true);

    const enabledApp = createSSRApp({ render: () => h(AlertSettingsCard) });
    enabledApp.use(createAppI18n("zh-CN"));
    const enabledHtml = await renderToString(enabledApp);
    expect(enabledHtml).not.toMatch(/role="radiogroup"[^>]*data-disabled/);
  });

  it("requests notification permission on desktop toggle and only persists when granted", async () => {
    const requestPermission = vi
      .fn<() => Promise<NotificationPermission>>()
      .mockResolvedValueOnce("denied")
      .mockResolvedValueOnce("granted");

    class MockNotification {
      static permission: NotificationPermission = "default";
      static requestPermission = requestPermission;
    }

    vi.stubGlobal("window", { Notification: MockNotification });
    vi.stubGlobal("Notification", MockNotification);

    const mounted = mountCard();
    const card = mounted.exposed;

    // 1. Denied -> stays false and updates permission to "denied"
    await card.handleDesktopToggle(true);
    expect(requestPermission).toHaveBeenCalledTimes(1);
    expect(card.preferences.desktopNotification).toBe(false);
    expect(card.permission).toBe("denied");
    expect(card.anyAlertEnabled).toBe(false);

    // 2. Permission reset to default and granted -> persists true and enables scope
    MockNotification.permission = "default";
    await card.handleDesktopToggle(true);
    expect(requestPermission).toHaveBeenCalledTimes(2);
    expect(card.preferences.desktopNotification).toBe(true);
    expect(card.permission).toBe("granted");
    expect(card.anyAlertEnabled).toBe(true);

    // 3. Turning off persists false
    await card.handleDesktopToggle(false);
    expect(card.preferences.desktopNotification).toBe(false);
    expect(card.anyAlertEnabled).toBe(false);

    mounted.unmount();
  });

  it("unlocks audio and plays preview chime, and toggles scope only when alerts are enabled", () => {
    const { MockAudioContext, resume, start } = makeMockAudioContext();
    vi.stubGlobal("AudioContext", MockAudioContext);

    const mounted = mountCard();
    const card = mounted.exposed;

    // Scope cannot be changed while both alerts are off
    card.handleScopeChange("all");
    expect(card.preferences.scope).toBe("mentions");

    // Preview chime unlocks and plays chime
    card.handlePreviewSound();
    expect(resume).toHaveBeenCalled();
    expect(start).toHaveBeenCalledTimes(2);

    // Enabling sound activates scope switching
    card.handleSoundToggle(true);
    expect(card.preferences.sound).toBe(true);
    expect(card.anyAlertEnabled).toBe(true);

    card.handleScopeChange("all");
    expect(card.preferences.scope).toBe("all");

    card.handleScopeChange("mentions");
    expect(card.preferences.scope).toBe("mentions");

    card.handleSoundToggle(false);
    expect(card.preferences.sound).toBe(false);

    mounted.unmount();
  });

  it("mounts AlertSettingsCard in ClientSettingsPage and scrolls to #settings-alerts", async () => {
    const router = createRouter({
      history: createMemoryHistory(),
      routes: [{ path: "/client-settings", component: ClientSettingsPage }],
    });
    await router.push("/client-settings#settings-alerts");
    await router.isReady();

    const pinia = createPinia();
    setActivePinia(pinia);

    const ssrApp = createSSRApp({ render: () => h(ClientSettingsPage) });
    ssrApp.use(pinia);
    ssrApp.use(router);
    ssrApp.use(createAppI18n("zh-CN"));
    const html = await renderToString(ssrApp);
    expect(html).toContain('id="settings-alerts"');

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
      getElementById: (id: string) => (id === "settings-alerts" ? mockSection : null),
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
