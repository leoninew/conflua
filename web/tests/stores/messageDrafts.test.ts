import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { nextTick } from "vue";

import { channelKey } from "@/domains/channel/channelRoutes";
import { channelResourceKey } from "@/services/cacheKeys";
import {
  enableRemoteMode,
  resetRemoteContextForTest,
  selectDesktopPeer,
} from "@/services/remoteContext";
import type { MessageDraft } from "@/services/roomApi";
import {
  createMessageDraftStorage,
  hasChannelDraft,
  hasRoomDraft,
  hasUnsentDraftContent,
  resetDraftPresenceForTest,
  syncDraftPresenceFromStorage,
} from "@/stores/messageDrafts";
import { desktopPeer } from "../fixtures/desktopPeer";

const DEFAULT_CHANNEL_ID = "0000000000123";

function storageFixture() {
  const saved = new Map<string, string>();
  return {
    get length() {
      return saved.size;
    },
    key: (index: number) => [...saved.keys()][index] ?? null,
    getItem: (key: string) => saved.get(key) ?? null,
    setItem: (key: string, value: string) => void saved.set(key, value),
    removeItem: (key: string) => void saved.delete(key),
  };
}

describe("message drafts", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
    resetDraftPresenceForTest();
  });

  afterEach(() => {
    resetRemoteContextForTest();
    resetDraftPresenceForTest();
    vi.unstubAllGlobals();
  });

  it("restores the full editing context without trimming the content", () => {
    const storage = storageFixture();
    const drafts = createMessageDraftStorage(storage);
    const scope = channelKey("room", DEFAULT_CHANNEL_ID);
    const draft: MessageDraft = {
      content: "  第一行\nsecond line  ",
      mentionedMemberIds: ["member"],
      capabilities: [{ type: "skill", id: "skill", name: "example" }],
      replyToMessageId: "message",
    };

    drafts.save(scope, draft);

    expect(createMessageDraftStorage(storage).load(scope)).toEqual({
      ...draft,
    });
  });

  it("deletes only the selected room draft and preserves pending publications", () => {
    const storage = storageFixture();
    const drafts = createMessageDraftStorage(storage);
    const draft: MessageDraft = { content: "first", mentionedMemberIds: [] };
    const first = channelKey("room", "channel-first");
    const second = channelKey("room", "channel-second");
    const publication = channelResourceKey(first, "publication");
    storage.setItem(publication, "pending");
    drafts.save(first, draft);
    drafts.save(second, { ...draft, content: "second" });

    drafts.remove(first);

    expect(drafts.load(first)).toBeUndefined();
    expect(drafts.load(second)?.content).toBe("second");
    expect(storage.getItem(publication)).toBe("pending");
    expect(createMessageDraftStorage(storageFixture()).load(second)).toBeUndefined();
  });

  it("restores channel drafts independently and removes only the selected channel", () => {
    const storage = storageFixture();
    const draft: MessageDraft = {
      content: "default",
      mentionedMemberIds: [],
    };
    const drafts = createMessageDraftStorage(storage);
    const defaultScope = channelKey("room", DEFAULT_CHANNEL_ID);
    const apiScope = channelKey("room", "channel-api");
    drafts.save(defaultScope, draft);
    drafts.save(apiScope, { ...draft, content: "api" });

    const restored = createMessageDraftStorage(storage);
    expect(restored.load(defaultScope)).toEqual(draft);
    expect(restored.load(apiScope)?.content).toBe("api");

    restored.remove(defaultScope);
    expect(restored.load(defaultScope)).toBeUndefined();
    expect(restored.load(apiScope)?.content).toBe("api");
  });

  it("treats only non-empty text or active reply targets as unsent drafts (no false positives from retained recipients)", () => {
    expect(hasUnsentDraftContent(undefined)).toBe(false);
    expect(
      hasUnsentDraftContent({
        content: "   \n  ",
        mentionedMemberIds: ["m1"],
        mentionedGroupIds: ["g1"],
      }),
    ).toBe(false);
    expect(
      hasUnsentDraftContent({
        content: "",
        mentionedMemberIds: [],
        replyToMessageId: "msg-1",
      }),
    ).toBe(true);
    expect(
      hasUnsentDraftContent({
        content: "hello",
        mentionedMemberIds: [],
      }),
    ).toBe(true);

    const storage = storageFixture();
    const drafts = createMessageDraftStorage(storage);
    const scope = channelKey("room-a", "ch-1");
    drafts.save(scope, { content: "   ", mentionedMemberIds: ["m1"] });
    expect(hasChannelDraft("room-a", "ch-1")).toBe(false);
    expect(hasRoomDraft("room-a")).toBe(false);

    drafts.save(scope, { content: "pending text", mentionedMemberIds: ["m1"] });
    expect(hasChannelDraft("room-a", "ch-1")).toBe(true);
    expect(hasRoomDraft("room-a")).toBe(true);

    drafts.remove(scope);
    expect(hasChannelDraft("room-a", "ch-1")).toBe(false);
    expect(hasRoomDraft("room-a")).toBe(false);
  });

  it("isolates reactive draft presence by deviceCachePrefix and syncs on device switches", async () => {
    const sessionStorage = storageFixture();
    vi.stubGlobal("window", { sessionStorage });

    // Local device draft
    const localDrafts = createMessageDraftStorage(sessionStorage);
    localDrafts.save(channelKey("room-shared", "ch-1"), {
      content: "local unsent",
      mentionedMemberIds: [],
    });

    // Remote peer draft in same sessionStorage
    selectDesktopPeer(desktopPeer({ targetId: "peer-1" }));
    await nextTick();
    expect(hasChannelDraft("room-shared", "ch-1")).toBe(false);
    expect(hasRoomDraft("room-shared")).toBe(false);

    const peerDrafts = createMessageDraftStorage(sessionStorage);
    peerDrafts.save(channelKey("room-shared", "ch-2"), {
      content: "peer unsent",
      mentionedMemberIds: [],
    });
    expect(hasChannelDraft("room-shared", "ch-2")).toBe(true);
    expect(hasRoomDraft("room-shared")).toBe(true);

    // Switching back to local re-scans and reveals only local draft
    selectDesktopPeer(undefined);
    await nextTick();
    expect(hasChannelDraft("room-shared", "ch-1")).toBe(true);
    expect(hasChannelDraft("room-shared", "ch-2")).toBe(false);

    // Remote GATE mode isolation
    enableRemoteMode("pc-gate-99");
    await nextTick();
    expect(hasRoomDraft("room-shared")).toBe(false);

    sessionStorage.setItem(
      channelResourceKey(channelKey("room-shared", "ch-3"), "draft"),
      JSON.stringify({ content: "gate draft", mentionedMemberIds: [] }),
    );
    syncDraftPresenceFromStorage(sessionStorage);
    expect(hasChannelDraft("room-shared", "ch-3")).toBe(true);
    expect(hasRoomDraft("room-shared")).toBe(true);
  });
});
