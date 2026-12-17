import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  ANDROID_SHARE_RECEIVED_EVENT,
  ANDROID_VOICE_INPUT_EVENT,
  MAX_MEDIA_BYTES,
  canConsumeAndroidShare,
  canUseAndroidMediaActions,
  canUseAndroidVoiceInput,
  consumeAndroidPendingShare,
  downloadImageInBrowser,
  fetchSameOriginImagePayload,
  saveImageViaAndroid,
  shareImageViaAndroid,
  sharedImageToFile,
  startAndroidVoiceInput,
  subscribeAndroidShareReceived,
} from "@/services/capacitorShellMedia";

function createFakeWindow(bridge?: Record<string, unknown>, origin = "https://conflua.local") {
  const listeners = new Map<string, Set<(event: Event) => void>>();
  const win = {
    location: {
      origin,
      href: `${origin}/room/room-1`,
    },
    __confluaAndroidShell: bridge,
    addEventListener(type: string, fn: (event: Event) => void) {
      let set = listeners.get(type);
      if (!set) {
        set = new Set();
        listeners.set(type, set);
      }
      set.add(fn);
    },
    removeEventListener(type: string, fn: (event: Event) => void) {
      listeners.get(type)?.delete(fn);
    },
    dispatchCustomEvent(type: string, detail?: unknown) {
      for (const fn of Array.from(listeners.get(type) ?? [])) {
        fn({ detail } as CustomEvent<unknown>);
      }
    },
    listenerCount(type: string) {
      return listeners.get(type)?.size ?? 0;
    },
  };
  return win as unknown as Window & typeof win;
}

describe("capacitorShellMedia", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("enforces same-origin, blob, data:image MIME allowlist, and 20 MiB cap in fetchSameOriginImagePayload", async () => {
    vi.stubGlobal("window", createFakeWindow());

    // Valid data:image/png URL
    const pngBase64 = btoa("fake-png-bytes");
    const dataPayload = await fetchSameOriginImagePayload(
      `data:image/png;base64,${pngBase64}`,
      "shot",
    );
    expect(dataPayload.mimeType).toBe("image/png");
    expect(dataPayload.fileName).toBe("shot.png");
    expect(dataPayload.base64).toBe(pngBase64);

    // Reject cross-origin, unsupported protocols, and SVG data URL
    await expect(fetchSameOriginImagePayload("https://evil.example.com/pic.png")).rejects.toThrow(
      /Cross-origin/i,
    );
    await expect(fetchSameOriginImagePayload("file:///etc/passwd")).rejects.toThrow(/Unsupported/i);
    await expect(
      fetchSameOriginImagePayload(`data:image/svg+xml;base64,${btoa("<svg/>")}`),
    ).rejects.toThrow(/Unsupported image MIME/i);

    // Same-origin fetch succeeds
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      headers: { get: () => null },
      blob: async () => new Blob([new Uint8Array([1, 2, 3, 4])], { type: "image/webp" }),
    });
    vi.stubGlobal("fetch", fetchMock);
    const sameOriginPayload = await fetchSameOriginImagePayload("/api/rooms/r1/image/1.webp");
    expect(fetchMock).toHaveBeenCalledWith("https://conflua.local/api/rooms/r1/image/1.webp", {
      credentials: "same-origin",
    });
    expect(sameOriginPayload.mimeType).toBe("image/webp");
    expect(sameOriginPayload.fileName).toBe("1.webp");

    // blob: URL allowed
    const blobPayload = await fetchSameOriginImagePayload("blob:https://conflua.local/abc-123");
    expect(blobPayload.mimeType).toBe("image/webp");

    // > 20 MiB rejected via Content-Length or blob size
    fetchMock.mockResolvedValueOnce({
      ok: true,
      headers: {
        get: (name: string) => (name === "content-length" ? String(MAX_MEDIA_BYTES + 1) : null),
      },
      blob: async () => new Blob([new Uint8Array([1])], { type: "image/png" }),
    });
    await expect(fetchSameOriginImagePayload("/api/too-large.png")).rejects.toThrow(/exceeds/i);
  });

  it("handles saveImageViaAndroid, shareImageViaAndroid, and downloadImageInBrowser", async () => {
    // Browser-only environment
    vi.stubGlobal("window", createFakeWindow());
    expect(canUseAndroidMediaActions()).toBe(false);
    await expect(saveImageViaAndroid("/a.png")).resolves.toEqual({
      ok: false,
      error: "unsupported",
    });

    const anchorClick = vi.fn();
    const anchorRemove = vi.fn();
    const fakeAnchor = {
      href: "",
      download: "",
      rel: "",
      style: { display: "" },
      click: anchorClick,
      remove: anchorRemove,
    };
    const appendChild = vi.fn();
    vi.stubGlobal("document", {
      createElement: () => fakeAnchor,
      body: { appendChild },
    });
    const createObjectURL = vi.fn(() => "blob:https://conflua.local/dl-1");
    const revokeObjectURL = vi.fn();
    vi.stubGlobal("URL", Object.assign(URL, { createObjectURL, revokeObjectURL }));

    await downloadImageInBrowser(`data:image/jpeg;base64,${btoa("jpg-data")}`, "photo");
    expect(fakeAnchor.download).toBe("photo.jpg");
    expect(anchorClick).toHaveBeenCalledTimes(1);
    expect(anchorRemove).toHaveBeenCalledTimes(1);
    vi.runAllTimers();
    expect(revokeObjectURL).toHaveBeenCalledWith("blob:https://conflua.local/dl-1");

    // Android shell bridge present
    const saveImageToGallery = vi.fn().mockReturnValue(JSON.stringify({ ok: true }));
    const shareImage = vi
      .fn()
      .mockReturnValue(JSON.stringify({ ok: false, error: "share_failed" }));
    vi.stubGlobal(
      "window",
      createFakeWindow({
        getShellInfo: () => JSON.stringify({ platform: "android" }),
        saveImageToGallery,
        shareImage,
      }),
    );
    expect(canUseAndroidMediaActions()).toBe(true);

    const sampleDataUrl = `data:image/png;base64,${btoa("png-bytes")}`;
    await expect(saveImageViaAndroid(sampleDataUrl, "img.png")).resolves.toEqual({ ok: true });
    expect(saveImageToGallery).toHaveBeenCalledWith(btoa("png-bytes"), "image/png", "img.png");

    await expect(shareImageViaAndroid(sampleDataUrl, "img.png")).resolves.toEqual({
      ok: false,
      error: "share_failed",
    });
    await expect(saveImageViaAndroid("https://other.example.com/a.png")).resolves.toEqual({
      ok: false,
      error: "invalid_media",
    });
  });

  it("consumes pending Android share payloads, subscribes warm-start events, and converts images to File", () => {
    const consumePendingShare = vi
      .fn()
      .mockReturnValueOnce("")
      .mockReturnValueOnce(
        JSON.stringify({
          id: "share-9",
          text: "Shared text",
          images: [
            { name: "../bad/pic.png", mimeType: "image/png", base64: btoa("hello-img") },
            { name: "skip.svg", mimeType: "image/svg+xml", base64: btoa("<svg/>") },
          ],
        }),
      );
    const win = createFakeWindow({
      getShellInfo: () => JSON.stringify({ platform: "android" }),
      consumePendingShare,
    });
    vi.stubGlobal("window", win);

    expect(canConsumeAndroidShare()).toBe(true);
    expect(consumeAndroidPendingShare()).toBeNull();

    const payload = consumeAndroidPendingShare();
    expect(payload).toEqual({
      id: "share-9",
      text: "Shared text",
      images: [{ name: "pic.png", mimeType: "image/png", base64: btoa("hello-img") }],
    });

    const file = sharedImageToFile(payload!.images[0]!);
    expect(file.name).toBe("pic.png");
    expect(file.type).toBe("image/png");
    expect(file.size).toBe("hello-img".length);

    let fired = 0;
    const stop = subscribeAndroidShareReceived(() => {
      fired += 1;
    });
    win.dispatchCustomEvent(ANDROID_SHARE_RECEIVED_EVENT);
    expect(fired).toBe(1);
    stop();
    win.dispatchCustomEvent(ANDROID_SHARE_RECEIVED_EVENT);
    expect(fired).toBe(1);
  });

  it("matches voice input requestId events and enforces 30s timeout cleanup", async () => {
    const startVoiceInput = vi.fn().mockReturnValue(JSON.stringify({ ok: true, pending: true }));
    const win = createFakeWindow({
      getShellInfo: () => JSON.stringify({ platform: "android" }),
      isVoiceInputSupported: () => true,
      startVoiceInput,
    });
    vi.stubGlobal("window", win);

    expect(canUseAndroidVoiceInput()).toBe(true);

    // Result matching requestId resolves cleanly and removes listener
    const p1 = startAndroidVoiceInput("zh-CN");
    const reqId1 = startVoiceInput.mock.calls[0]![0] as string;
    expect(win.listenerCount(ANDROID_VOICE_INPUT_EVENT)).toBe(1);
    // Unrelated requestId is ignored
    win.dispatchCustomEvent(ANDROID_VOICE_INPUT_EVENT, {
      requestId: "other-id",
      status: "result",
      text: "wrong",
    });
    expect(win.listenerCount(ANDROID_VOICE_INPUT_EVENT)).toBe(1);
    win.dispatchCustomEvent(ANDROID_VOICE_INPUT_EVENT, {
      requestId: reqId1,
      status: "result",
      text: "你好世界",
    });
    await expect(p1).resolves.toEqual({ status: "result", text: "你好世界" });
    expect(win.listenerCount(ANDROID_VOICE_INPUT_EVENT)).toBe(0);

    // Cancelled status
    const p2 = startAndroidVoiceInput("en-US");
    const reqId2 = startVoiceInput.mock.calls[1]![0] as string;
    win.dispatchCustomEvent(ANDROID_VOICE_INPUT_EVENT, {
      requestId: reqId2,
      status: "cancelled",
    });
    await expect(p2).resolves.toEqual({ status: "cancelled" });

    // Launch failure resolves immediately without leaving listener
    startVoiceInput.mockReturnValueOnce(JSON.stringify({ ok: false, error: "busy" }));
    await expect(startAndroidVoiceInput()).resolves.toEqual({ status: "error", error: "busy" });
    expect(win.listenerCount(ANDROID_VOICE_INPUT_EVENT)).toBe(0);

    // Timeout after 30s
    const p4 = startAndroidVoiceInput();
    expect(win.listenerCount(ANDROID_VOICE_INPUT_EVENT)).toBe(1);
    vi.advanceTimersByTime(30_000);
    await expect(p4).resolves.toEqual({ status: "error", error: "timeout" });
    expect(win.listenerCount(ANDROID_VOICE_INPUT_EVENT)).toBe(0);
  });
});
