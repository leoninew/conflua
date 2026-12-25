import { afterEach, describe, expect, it, vi } from "vitest";
import { computed, createSSRApp, h, ref } from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import type { AppUpdateSnapshot } from "@/services/appUpdateTypes";

const mockUpdateState = vi.hoisted(() => ({
  snapshot: null as AppUpdateSnapshot | null,
}));

vi.mock("@/services/appUpdate", () => ({
  useAppUpdate: () => {
    const stateRef = ref<AppUpdateSnapshot | null>(mockUpdateState.snapshot);
    return {
      available: computed(() => true),
      platform: computed(() => "desktop" as const),
      state: stateRef,
      hasUpdate: computed(() => false),
      releaseUrl: computed(() => "https://github.com/leoninew/conflua/releases"),
      refresh: vi.fn(),
      checkForUpdate: vi.fn(),
      downloadUpdate: vi.fn(),
      cancelDownload: vi.fn(),
      installUpdate: vi.fn(),
      openDownload: vi.fn(),
    };
  },
}));

vi.mock("@/services/appMeta", () => ({
  GITHUB_REPOSITORY_URL: "https://github.com/leoninew/conflua",
  formatAppVersion: (v: string) => (v.startsWith("v") ? v : `v${v}`),
  getBuildTimeIso: () => "",
  getCachedAppVersion: () => "0.237.1",
  loadAppVersion: vi.fn(async () => "0.237.1"),
}));

import AboutInfoContent from "@/components/AboutInfoContent.vue";

function makeErrorSnapshot(
  errorCode: string,
  latestVersion: string | null = "0.237.1",
): AppUpdateSnapshot {
  return {
    platform: "desktop",
    status: "error",
    currentVersion: "0.228.0",
    latestVersion,
    releaseTag: latestVersion ? `v${latestVersion}` : null,
    releaseName: null,
    releaseUrl: null,
    releaseNotes: null,
    publishedAt: null,
    assetName: null,
    assetSize: null,
    downloadedBytes: 0,
    totalBytes: null,
    progress: null,
    downloadedPath: null,
    canApplyInPlace: true,
    errorCode,
    errorMessage: null,
    checkedAt: null,
  };
}

async function renderAbout(
  snapshot: AppUpdateSnapshot,
  locale: "zh-CN" | "en" = "zh-CN",
): Promise<string> {
  mockUpdateState.snapshot = snapshot;
  const app = createSSRApp({
    render: () => h(AboutInfoContent),
  });
  app.use(createAppI18n(locale));
  return renderToString(app);
}

describe("AboutInfoContent update error rendering", () => {
  afterEach(() => {
    mockUpdateState.snapshot = null;
  });

  it("renders dedicated interrupted download copy and retry action", async () => {
    const htmlZh = await renderAbout(makeErrorSnapshot("download_interrupted"), "zh-CN");
    expect(htmlZh).toContain("下载中断，安装包未下载完整，请检查网络或代理后重试。");
    expect(htmlZh).not.toContain("安装包完整性校验失败");
    expect(htmlZh).toContain("重试");
    expect(htmlZh).toContain("检查更新");

    const htmlEn = await renderAbout(makeErrorSnapshot("download_interrupted"), "en");
    expect(htmlEn).toContain(
      "Download interrupted before completion. Check your network or proxy and try again.",
    );
    expect(htmlEn).toContain("Retry");
  });

  it("shows retry action for network_error and timeout when target version is known", async () => {
    const netHtml = await renderAbout(makeErrorSnapshot("network_error", "0.237.1"), "zh-CN");
    expect(netHtml).toContain("无法连接 GitHub，请检查网络或代理后重试。");
    expect(netHtml).toContain("重试");

    const timeoutHtml = await renderAbout(makeErrorSnapshot("timeout", "0.237.1"), "zh-CN");
    expect(timeoutHtml).toContain("连接 GitHub 超时，请检查网络或代理后重试。");
    expect(timeoutHtml).toContain("重试");

    const checkOnlyHtml = await renderAbout(makeErrorSnapshot("network_error", null), "zh-CN");
    expect(checkOnlyHtml).toContain("检查更新");
    expect(checkOnlyHtml).not.toContain(">重试<");
  });

  it("preserves integrity verification copy for verification_failed", async () => {
    const html = await renderAbout(makeErrorSnapshot("verification_failed"), "zh-CN");
    expect(html).toContain("安装包完整性校验失败，请重试或前往 GitHub Releases 下载。");
    expect(html).toContain("重试");
  });

  it("renders dedicated copy for install_dir_locked and install_failed without download retry", async () => {
    const lockedZh = await renderAbout(makeErrorSnapshot("install_dir_locked", null), "zh-CN");
    expect(lockedZh).toContain(
      "无法替换当前安装目录（目录可能正被编辑器、终端或其他进程占用），请关闭占用程序后重新检查更新。",
    );
    expect(lockedZh).toContain("检查更新");
    expect(lockedZh).not.toContain(">重试<");

    const lockedEn = await renderAbout(makeErrorSnapshot("install_dir_locked", null), "en");
    expect(lockedEn).toContain(
      "Could not replace the installation folder because it is in use by another app (such as an editor or terminal). Close it and check for updates again.",
    );
    expect(lockedEn).toContain("Check for updates");

    const failedZh = await renderAbout(makeErrorSnapshot("install_failed", null), "zh-CN");
    expect(failedZh).toContain(
      "应用更新安装失败，已自动回退到当前版本，请重试或查看 updater.log。",
    );

    const failedEn = await renderAbout(makeErrorSnapshot("install_failed", null), "en");
    expect(failedEn).toContain(
      "Failed to apply the update and rolled back to the current version. Please retry or check updater.log.",
    );
  });
});
