import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h } from "vue";
import { renderToString } from "vue/server-renderer";

import { useClientDeviceLabelForm } from "@/domains/remote/clientDeviceLabelForm";
import ClientSettingsPage from "@/domains/remote/ClientSettingsPage.vue";
import { i18n } from "@/i18n";
import { resetAppVersionCacheForTest } from "@/services/appMeta";
import { checkForAppUpdate, resetAppUpdateForTest } from "@/services/appUpdate";
import {
  CLIENT_DEVICE_LABEL_STORAGE_KEY,
  defaultDeviceLabel,
  readClientDeviceLabel,
} from "@/services/pairingApi";
import { enableRemoteMode, resetRemoteContextForTest } from "@/services/remoteContext";
import { usePreferencesStore } from "@/stores/preferences";

function memoryStorage() {
  const entries = new Map<string, string>();
  return {
    entries,
    storage: {
      getItem: (key: string) => entries.get(key) ?? null,
      setItem: (key: string, value: string) => {
        entries.set(key, value);
      },
      removeItem: (key: string) => {
        entries.delete(key);
      },
    },
  };
}

async function renderClientSettings(options?: {
  onSetup?: (pinia: ReturnType<typeof createPinia>) => void;
}): Promise<string> {
  const pinia = createPinia();
  setActivePinia(pinia);
  options?.onSetup?.(pinia);
  const app = createSSRApp({
    render: () => h(ClientSettingsPage),
  });
  app.use(pinia);
  app.use(i18n);
  return renderToString(app);
}

describe("ClientSettingsPage", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
    resetAppVersionCacheForTest();
    resetAppUpdateForTest();
    i18n.global.locale.value = "zh-CN";
  });

  afterEach(() => {
    resetRemoteContextForTest();
    resetAppVersionCacheForTest();
    resetAppUpdateForTest();
    i18n.global.locale.value = "en";
    vi.unstubAllGlobals();
  });

  it("renders all 5 sections (appearance, language, device name, GitHub link, about) and stays interactive when offline", async () => {
    const { storage } = memoryStorage();
    vi.stubGlobal("__APP_BUILD_TIME__", "2026-12-10T07:00:00Z");
    vi.stubGlobal("window", {
      localStorage: storage,
      navigator: { language: "zh-CN", languages: ["zh-CN"] },
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({
            apiVersion: 3,
            platform: "android",
            appVersion: "1.6.2",
            deviceLabel: "Conflua Android (Pixel 9)",
          }),
      },
    });
    enableRemoteMode("pc-home-01");

    const html = await renderClientSettings({
      onSetup: (pinia) => {
        const preferences = usePreferencesStore(pinia);
        preferences.loading = true;
        preferences.error = { key: "settings.loadFailed" };
      },
    });

    expect(html).toContain('id="client-settings-appearance"');
    expect(html).toContain('id="client-settings-language"');
    expect(html).toContain('id="client-settings-auto-read"');
    expect(html).toContain("自动朗读");
    expect(html).toContain('id="client-settings-device-label"');
    expect(html).toContain('id="client-settings-github"');
    expect(html).toContain('id="client-settings-about"');

    // Appearance & Language cards are localOnly so they are never disabled by loadFailed/loading
    expect(html).not.toContain('aria-label="外观" aria-busy="true"');
    expect(html).not.toContain('data-disabled=""');

    // Device name placeholder falls back to Android system device label
    expect(html).toContain('placeholder="Conflua Android (Pixel 9)"');

    // GitHub single-row external link without duplicated "GitHub" heading inside anchor
    expect(html).toContain('href="https://github.com/leoninew/conflua"');
    expect(html).toContain('target="_blank"');
    expect(html).toContain('rel="noopener noreferrer"');
    expect(html).toContain("github.com/leoninew/conflua");
    expect(html).not.toContain("client-link-title");

    // About section displays Android shell version and build time without logo or brand block
    expect(html).toContain("1.6.2");
    expect(html).toContain("构建时间");
    expect(html).not.toContain("conflua.png");
    expect(html).not.toContain("client-about-name");
  });

  it("saves custom device name, validates control characters, and restores system default when cleared", async () => {
    const { entries, storage } = memoryStorage();
    vi.stubGlobal("window", {
      localStorage: storage,
      navigator: { language: "zh-CN", languages: ["zh-CN"] },
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({
            apiVersion: 3,
            platform: "android",
            appVersion: "1.6.2",
            deviceLabel: "Conflua Android (Pixel 9)",
          }),
      },
    });

    const form = useClientDeviceLabelForm();
    expect(form.dirty.value).toBe(false);
    expect(form.save()).toEqual({ ok: false, kind: "unchanged" });

    // Rejects control characters without writing storage
    form.draft.value = "Bad\nName";
    expect(form.save()).toEqual({ ok: false, kind: "control_characters" });
    expect(form.errorKey.value).toBe("clientSettings.deviceLabelControlCharacters");
    expect(entries.has(CLIENT_DEVICE_LABEL_STORAGE_KEY)).toBe(false);

    // Saves valid custom name and reflects in defaultDeviceLabel() and rendered page
    form.draft.value = "  我的工作手机  ";
    expect(form.dirty.value).toBe(true);
    expect(form.save()).toEqual({ ok: true, kind: "saved", value: "我的工作手机" });
    expect(form.errorKey.value).toBeNull();
    expect(form.dirty.value).toBe(false);
    expect(readClientDeviceLabel()).toBe("我的工作手机");
    expect(defaultDeviceLabel()).toBe("我的工作手机");

    const htmlWithSaved = await renderClientSettings();
    expect(htmlWithSaved).toContain('value="我的工作手机"');

    // Saving blank clears storage and restores system default device name
    form.draft.value = "   ";
    expect(form.dirty.value).toBe(true);
    expect(form.save()).toEqual({ ok: true, kind: "reset", value: null });
    expect(readClientDeviceLabel()).toBeNull();
    expect(defaultDeviceLabel()).toBe("Conflua Android (Pixel 9)");
  });

  it("renders Android GitHub Release update controls inside the About card when supported", async () => {
    const { storage } = memoryStorage();
    const availablePayload = JSON.stringify({
      platform: "android",
      status: "available",
      currentVersion: "0.139.0",
      latestVersion: "0.140.0",
      releaseTag: "v0.140.0",
      releaseName: "Conflua v0.140.0",
      releaseUrl: "https://github.com/leoninew/conflua/releases/tag/v0.140.0",
      releaseNotes: "Added Android in-app update",
      assetName: "conflua-0.140.0-android.apk",
      assetSize: 5 * 1024 * 1024,
      downloadedBytes: 0,
      totalBytes: 5 * 1024 * 1024,
      progress: null,
      downloadedPath: null,
      canApplyInPlace: true,
      errorCode: null,
      errorMessage: null,
      checkedAt: Date.now(),
    });
    vi.stubGlobal("window", {
      localStorage: storage,
      navigator: { language: "zh-CN", languages: ["zh-CN"] },
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({
            apiVersion: 3,
            platform: "android",
            appVersion: "0.139.0",
            deviceLabel: "Conflua Android (Pixel 9)",
          }),
        getAppUpdateState: () => availablePayload,
        checkForAppUpdate: () => availablePayload,
        downloadAppUpdate: () => availablePayload,
        cancelAppUpdateDownload: () => availablePayload,
        installAppUpdate: () => availablePayload,
      },
    });

    await checkForAppUpdate(true);
    const html = await renderClientSettings();
    expect(html).toContain("发现新版本 v0.140.0");
    expect(html).toContain("下载更新");
    expect(html).toContain("https://github.com/leoninew/conflua/releases/tag/v0.140.0");
  });
});
