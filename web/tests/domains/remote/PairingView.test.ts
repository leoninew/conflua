import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp } from "vue";
import { createMemoryHistory, createRouter } from "vue-router";
import { renderToString } from "vue/server-renderer";

import PairingView from "@/domains/remote/PairingView.vue";
import { i18n } from "@/i18n";
import {
  enableLanMode,
  enableRemoteMode,
  markOffline,
  notifyRemoteRevoked,
  resetRemoteContextForTest,
  useRemoteContext,
} from "@/services/remoteContext";

vi.mock("@/domains/remote/remoteNavigation", () => ({
  buildAuthorizedTarget: vi.fn(() => ({ name: "room" })),
  verifyRemoteAccess: vi.fn(async () => "unpaired"),
}));

async function renderPairingView(path = "/remote/pair?instance=pc-home-01"): Promise<string> {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: "/remote", name: "remote-picker", component: { template: "<div />" } },
      { path: "/remote/pair", name: "remote-pair", component: PairingView },
      { path: "/", name: "room", component: { template: "<div />" } },
    ],
  });
  await router.push(path);
  await router.isReady();
  const app = createSSRApp(PairingView);
  app.use(i18n);
  app.use(router);
  return renderToString(app);
}

describe("PairingView", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
    i18n.global.locale.value = "zh-CN";
  });

  afterEach(() => {
    resetRemoteContextForTest();
    i18n.global.locale.value = "en";
    vi.clearAllMocks();
  });

  it("renders read-only target device input and device label pairing form without switchInstance button", async () => {
    enableRemoteMode("pc-home-01");
    notifyRemoteRevoked("grant_revoked");
    const html = await renderPairingView("/remote/pair?instance=pc-home-01");

    expect(html).toContain("配对此设备");
    expect(html).toContain("目标设备");
    expect(html).toContain('id="remote-target-instance"');
    expect(html).toContain('value="pc-home-01"');
    expect(html).toContain("readonly");
    expect(html).toContain("设备名称");
    expect(html).toContain('id="remote-device-label"');
    expect(html).toContain("发起配对请求");
    expect(html).not.toContain("切换设备");
    expect(html).not.toContain("Switch device");
  });

  it("renders LAN device label in read-only target input and omits switchInstance in offline/not_found states", async () => {
    enableLanMode("lan-pc-01", "Studio Desktop");
    markOffline("instance_offline");
    const offlineHtml = await renderPairingView("/remote/pair");

    expect(offlineHtml).toContain('value="Studio Desktop"');
    expect(offlineHtml).toContain("readonly");
    expect(offlineHtml).toContain("重试连接");
    expect(offlineHtml).not.toContain("切换设备");

    resetRemoteContextForTest();
    enableRemoteMode("pc-missing-01");
    useRemoteContext().setErrorCode("instance_not_found");
    const notFoundHtml = await renderPairingView("/remote/pair?instance=pc-missing-01");

    expect(notFoundHtml).toContain("当前网关上不存在设备 pc-missing-01。");
    expect(notFoundHtml).not.toContain("切换设备");
    expect(notFoundHtml).not.toContain("发起配对请求");
  });
});
