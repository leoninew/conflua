import { afterEach, describe, expect, it, vi } from "vitest";

import {
  checkEntryAssetsChanged,
  currentDocumentAssetFingerprint,
  extractEntryAssetFingerprint,
  triggerServiceWorkerUpdate,
} from "@/domains/remote/assetVersionProbe";

describe("assetVersionProbe", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it("extracts sorted module script and stylesheet fingerprints and ignores comments/non-module scripts", () => {
    const html = `
      <!doctype html>
      <html>
        <head>
          <!-- <script type="module" src="/assets/commented.js"></script> -->
          <link rel="icon" href="/favicon.ico" />
          <link rel="stylesheet" href="/assets/index-css-1.css?v=1&amp;x=2#hash" />
          <link rel="preload stylesheet" href="/assets/extra.css" />
          <script src="/legacy.js"></script>
          <script crossorigin type="module" src="/assets/index-js-1.js"></script>
          <script type='module' src='/assets/index-js-1.js'></script>
        </head>
      </html>
    `;
    const fingerprint = extractEntryAssetFingerprint(html);
    expect(fingerprint).toBe(
      [
        "script:/assets/index-js-1.js",
        "style:/assets/extra.css",
        "style:/assets/index-css-1.css?v=1&x=2",
      ].join("\n"),
    );

    expect(extractEntryAssetFingerprint("<html><body>no assets</body></html>")).toBeNull();
  });

  it("reads current document fingerprint and returns null when DOM is unavailable", () => {
    const mockDoc = {
      location: { href: "https://gate.example/connections" },
      querySelectorAll: (selector: string) => {
        if (selector.includes("script")) {
          return [{ getAttribute: () => "https://gate.example/assets/app-1.js" }];
        }
        return [{ getAttribute: () => "/assets/app-1.css" }];
      },
    } as unknown as Document;

    expect(currentDocumentAssetFingerprint(mockDoc)).toBe(
      "script:/assets/app-1.js\nstyle:/assets/app-1.css",
    );
    expect(currentDocumentAssetFingerprint(undefined)).toBeNull();
  });

  it("detects changed entry assets with no-store same-origin HTML fetch and degrades safely on errors", async () => {
    vi.stubGlobal("window", {
      location: { origin: "https://gate.example", href: "https://gate.example/connections" },
    });

    const localFp = "script:/assets/app-old.js\nstyle:/assets/app-old.css";
    const fetchMock = vi.fn<typeof fetch>();

    // Changed assets
    fetchMock.mockResolvedValueOnce(
      new Response(
        '<html><head><link rel="stylesheet" href="/assets/app-new.css"><script type="module" src="/assets/app-new.js"></script></head></html>',
        { status: 200, headers: { "content-type": "text/html; charset=utf-8" } },
      ),
    );
    expect(
      await checkEntryAssetsChanged("/", { fetchImpl: fetchMock, currentFingerprint: localFp }),
    ).toBe(true);
    expect(fetchMock).toHaveBeenCalledWith(
      "/",
      expect.objectContaining({
        cache: "no-store",
        credentials: "same-origin",
        headers: { Accept: "text/html" },
      }),
    );

    // Same assets
    fetchMock.mockResolvedValueOnce(
      new Response(
        '<html><head><link rel="stylesheet" href="/assets/app-old.css"><script type="module" src="/assets/app-old.js"></script></head></html>',
        { status: 200, headers: { "content-type": "text/html" } },
      ),
    );
    expect(
      await checkEntryAssetsChanged("/", { fetchImpl: fetchMock, currentFingerprint: localFp }),
    ).toBe(false);

    // Non-2xx response
    fetchMock.mockResolvedValueOnce(new Response("error", { status: 502 }));
    expect(
      await checkEntryAssetsChanged("/", { fetchImpl: fetchMock, currentFingerprint: localFp }),
    ).toBe(false);

    // Non-HTML response
    fetchMock.mockResolvedValueOnce(
      new Response('{"ok":true}', {
        status: 200,
        headers: { "content-type": "application/json" },
      }),
    );
    expect(
      await checkEntryAssetsChanged("/", { fetchImpl: fetchMock, currentFingerprint: localFp }),
    ).toBe(false);

    // Network failure
    fetchMock.mockRejectedValueOnce(new Error("offline"));
    expect(
      await checkEntryAssetsChanged("/", { fetchImpl: fetchMock, currentFingerprint: localFp }),
    ).toBe(false);

    // Cross-origin URL is never fetched
    fetchMock.mockClear();
    expect(
      await checkEntryAssetsChanged("https://other.example/", {
        fetchImpl: fetchMock,
        currentFingerprint: localFp,
      }),
    ).toBe(false);
    expect(fetchMock).not.toHaveBeenCalled();

    // Missing local fingerprint
    expect(
      await checkEntryAssetsChanged("/", { fetchImpl: fetchMock, currentFingerprint: null }),
    ).toBe(false);
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("triggers service worker update non-blockingly and ignores failures", async () => {
    const updateMock = vi.fn().mockResolvedValue(undefined);
    const getRegistrationMock = vi.fn().mockResolvedValue({ update: updateMock });
    vi.stubGlobal("navigator", {
      serviceWorker: { getRegistration: getRegistrationMock },
    });

    triggerServiceWorkerUpdate();
    await Promise.resolve();
    await Promise.resolve();
    expect(getRegistrationMock).toHaveBeenCalledTimes(1);
    expect(updateMock).toHaveBeenCalledTimes(1);

    getRegistrationMock.mockRejectedValueOnce(new Error("sw error"));
    expect(() => triggerServiceWorkerUpdate()).not.toThrow();
  });
});
