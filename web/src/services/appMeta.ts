import { fetchAppInfo } from "@/services/appInfoApi";
import { getAndroidShellInfo } from "@/services/capacitorShell";
import { isDesktopShell } from "@/services/remoteContext";

export const GITHUB_REPOSITORY_URL = "https://github.com/leoninew/conflua";
export const BRAND_ICON_URL = `${import.meta.env.BASE_URL}conflua.png`;

let cachedVersion: string | null = null;
let versionRequest: Promise<string | null> | null = null;

export function getBuildTimeIso(): string {
  return typeof __APP_BUILD_TIME__ === "string" ? __APP_BUILD_TIME__ : "";
}

export function formatAppVersion(version: string): string {
  const trimmed = version.trim();
  if (!trimmed) {
    return "";
  }
  return /^v/i.test(trimmed) ? `v${trimmed.slice(1)}` : `v${trimmed}`;
}

export function getCachedAppVersion(): string | null {
  return getAndroidShellInfo()?.appVersion?.trim() || cachedVersion;
}

export function loadAppVersion(): Promise<string | null> {
  const shellVersion = getAndroidShellInfo()?.appVersion?.trim();
  if (shellVersion) {
    return Promise.resolve(shellVersion);
  }
  if (cachedVersion !== null) {
    return Promise.resolve(cachedVersion);
  }
  if (!versionRequest) {
    versionRequest = fetchAppInfo(isDesktopShell() ? { local: true } : undefined)
      .then((info) => {
        cachedVersion = info.version;
        return info.version;
      })
      .catch(() => null)
      .finally(() => {
        versionRequest = null;
      });
  }
  return versionRequest;
}

export function resetAppVersionCacheForTest(): void {
  cachedVersion = null;
  versionRequest = null;
}
