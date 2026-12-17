import { afterEach, describe, expect, it, vi } from "vitest";
import { ref } from "vue";

import { formatDocumentTitle, useDocumentTitle } from "@/services/documentTitle";

describe("documentTitle", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("formats workspace, secondary page, fallback, and unread dot prefix cleanly", () => {
    expect(formatDocumentTitle({ roomName: "Conflua", hasUnread: false })).toBe(
      "Conflua · Conflua",
    );
    expect(formatDocumentTitle({ roomName: "Backend", hasUnread: true })).toBe(
      "(•) Backend · Conflua",
    );
    expect(formatDocumentTitle({ pageTitle: "Settings", hasUnread: false })).toBe(
      "Settings · Conflua",
    );
    expect(formatDocumentTitle({ pageTitle: "Settings", hasUnread: true })).toBe(
      "(•) Settings · Conflua",
    );
    expect(formatDocumentTitle({ hasUnread: false })).toBe("Conflua");
    expect(formatDocumentTitle({ hasUnread: true })).toBe("(•) Conflua");
    expect(
      formatDocumentTitle({
        roomName: "  ",
        pageTitle: " ",
        hasUnread: true,
        appName: "CustomApp",
      }),
    ).toBe("(•) CustomApp");
  });

  it("syncs document.title reactively and no-ops safely when document is unavailable", async () => {
    vi.stubGlobal("document", undefined);
    const roomName = ref<string | undefined>("Room A");
    const hasUnread = ref(false);

    const stopNoDom = useDocumentTitle(() => ({
      roomName: roomName.value,
      hasUnread: hasUnread.value,
    }));
    stopNoDom();

    const fakeDocument = { title: "" };
    vi.stubGlobal("document", fakeDocument);
    const stop = useDocumentTitle(() => ({
      roomName: roomName.value,
      hasUnread: hasUnread.value,
    }));
    expect(fakeDocument.title).toBe("Room A · Conflua");

    hasUnread.value = true;
    await Promise.resolve();
    expect(fakeDocument.title).toBe("(•) Room A · Conflua");

    roomName.value = undefined;
    await Promise.resolve();
    expect(fakeDocument.title).toBe("(•) Conflua");
    stop();
  });
});
