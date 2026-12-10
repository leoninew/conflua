import { createPinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h } from "vue";
import { createMemoryHistory, createRouter } from "vue-router";
import { renderToString } from "vue/server-renderer";

import AppMenu from "@/components/AppMenu.vue";
import { resolveAppMenuVisibility } from "@/components/appMenuPolicy";
import { i18n } from "@/i18n";
import {
  enableLanMode,
  enableRemoteMode,
  resetRemoteContextForTest,
  selectDesktopPeer,
} from "@/services/remoteContext";
import { desktopPeer } from "../fixtures/desktopPeer";

async function renderAppMenu(
  props: { sessionReady?: boolean; mobile?: boolean } = {},
): Promise<string> {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: "/", name: "room", component: { template: "<div />" } },
      { path: "/preferences", name: "preferences", component: { template: "<div />" } },
    ],
  });
  await router.push("/");
  await router.isReady();
  const app = createSSRApp({
    render: () => h(AppMenu, props),
  });
  app.use(createPinia());
  app.use(i18n);
  app.use(router);
  return renderToString(app);
}

describe("AppMenu visibility and remote Option B policy", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
    i18n.global.locale.value = "zh-CN";
  });

  afterEach(() => {
    resetRemoteContextForTest();
    i18n.global.locale.value = "en";
    vi.unstubAllGlobals();
  });

  it("exposes full menu on local PC and restricts remote-controlled mode to appearance + about", () => {
    expect(resolveAppMenuVisibility({ isRemoteControlled: false, sessionReady: true })).toEqual({
      showQuickThemeButton: true,
      showAppearanceItem: true,
      appearanceMobileOnly: true,
      showSettingsItem: true,
      showHelpItem: true,
      showGithubItem: true,
      showAboutItem: true,
    });

    expect(resolveAppMenuVisibility({ isRemoteControlled: true, sessionReady: true })).toEqual({
      showQuickThemeButton: true,
      showAppearanceItem: true,
      appearanceMobileOnly: false,
      showSettingsItem: false,
      showHelpItem: false,
      showGithubItem: false,
      showAboutItem: true,
    });
  });

  it("renders AppMenu cleanly in local, remote Gate, remote LAN, and desktop activePeer modes", async () => {
    const localHtml = await renderAppMenu({ sessionReady: true, mobile: false });
    expect(localHtml).toContain("app-menu-trigger");
    expect(localHtml).toContain("app-menu-theme-trigger");

    enableRemoteMode("pc-home-01");
    const gateHtml = await renderAppMenu({ sessionReady: true, mobile: false });
    expect(gateHtml).toContain("app-menu-trigger");

    resetRemoteContextForTest();
    enableLanMode("pc-lan-01", "Office");
    const lanHtml = await renderAppMenu({ sessionReady: true, mobile: true });
    expect(lanHtml).toContain("app-menu-trigger");

    resetRemoteContextForTest();
    selectDesktopPeer(desktopPeer({ targetId: "peer-1", status: "authorized" }));
    const peerHtml = await renderAppMenu({ sessionReady: true, mobile: false });
    expect(peerHtml).toContain("app-menu-trigger");
  });
});
