import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, ref } from "vue";

import type { RoomMainTab } from "@/domains/room/useRoomPanel";
import { useRoomSearch } from "@/domains/room/useRoomSearch";
import { fetchRoomMessages } from "@/services/roomApi";
import type * as roomApi from "@/services/roomApi";
import type { RoomMessage } from "@/services/roomApi";

vi.mock("@/services/roomApi", async (importOriginal) => ({
  ...(await importOriginal<typeof roomApi>()),
  fetchRoomMessages: vi.fn(),
}));

function message(seq: number, content: string): RoomMessage {
  return {
    id: `m-${seq}`,
    publicationId: `pub-${seq}`,
    seq,
    senderId: "u-1",
    senderName: "用户",
    content,
    mentionedMemberIds: [],
    recipientIds: [],
    replyToMessageId: null,
    createdAt: `2026-12-14T07:${String(seq).padStart(2, "0")}:00Z`,
    deliveries: [],
  };
}

describe("useRoomSearch", () => {
  beforeEach(() => {
    vi.resetAllMocks();
  });

  afterEach(() => {
    vi.resetAllMocks();
  });

  it("loads paginated search results independently of timeline filters, jumps to context, and clears highlights on close", async () => {
    const onRefreshRoom = vi.fn().mockResolvedValue(undefined);
    const onJumpToMessage = vi.fn().mockResolvedValue(undefined);
    const focusInput = vi.fn();

    vi.mocked(fetchRoomMessages)
      .mockResolvedValueOnce({
        messages: [message(10, "older hit"), message(25, "newest hit")],
        hasMore: true,
        nextBeforeSeq: 10,
        hasNewer: false,
      })
      .mockResolvedValueOnce({
        messages: [message(3, "earliest hit")],
        hasMore: false,
        nextBeforeSeq: null,
        hasNewer: true,
      });

    const scope = effectScope();
    const search = scope.run(() =>
      useRoomSearch({
        active: ref(true),
        activeMainTab: ref<RoomMainTab>("chat"),
        isArchivedChannel: ref(false),
        roomId: () => "room-1",
        channelId: () => "chan-1",
        isBusy: () => false,
        focusInput,
        onRefreshRoom,
        onJumpToMessage,
      }),
    )!;

    try {
      await search.openSearch();
      expect(search.searchExpanded.value).toBe(true);
      expect(focusInput).toHaveBeenCalledOnce();

      search.searchText.value = "  hit  ";
      await search.submitSearch();

      // Main timeline filter stays clean; search maintains its own newest-first results
      expect(search.filters()).toEqual({});
      expect(search.keyword.value).toBe("hit");
      expect(search.resultsOpen.value).toBe(true);
      expect(search.results.value.map((item) => item.seq)).toEqual([25, 10]);
      expect(search.hasMore.value).toBe(true);
      expect(fetchRoomMessages).toHaveBeenNthCalledWith(
        1,
        "room-1",
        { keyword: "hit", limit: 30 },
        expect.any(AbortSignal),
        "chan-1",
      );

      // Load older matches
      await search.loadMoreResults();
      expect(search.results.value.map((item) => item.seq)).toEqual([25, 10, 3]);
      expect(search.hasMore.value).toBe(false);
      expect(fetchRoomMessages).toHaveBeenNthCalledWith(
        2,
        "room-1",
        { keyword: "hit", beforeSeq: 10, limit: 30 },
        expect.any(AbortSignal),
        "chan-1",
      );

      // Viewing context closes the floating list while preserving keyword for timeline highlighting
      const target = search.results.value[1]!;
      await search.viewContext(target);
      expect(search.resultsOpen.value).toBe(false);
      expect(search.keyword.value).toBe("hit");
      expect(search.activeResultId.value).toBe("m-10");
      expect(search.activeResultIndex.value).toBe(1);
      expect(onJumpToMessage).toHaveBeenCalledWith(target);

      // Stepping to next match jumps directly
      await search.stepResult(1);
      expect(search.activeResultId.value).toBe("m-3");
      expect(onJumpToMessage).toHaveBeenLastCalledWith(search.results.value[2]);

      // Clearing input removes keyword & results
      search.searchText.value = "";
      await nextTick();
      expect(search.keyword.value).toBe("");
      expect(search.results.value).toEqual([]);
      expect(search.resultsOpen.value).toBe(false);
    } finally {
      scope.stop();
    }
  });

  it("switches from tasks to chat on openSearch and steps matches on unchanged Enter / Shift+Enter", async () => {
    const onRefreshRoom = vi.fn().mockResolvedValue(undefined);
    const onJumpToMessage = vi.fn().mockResolvedValue(undefined);
    const focusInput = vi.fn();
    const activeMainTab = ref<RoomMainTab>("tasks");

    vi.mocked(fetchRoomMessages)
      .mockResolvedValueOnce({
        messages: [message(20, "first hit"), message(10, "second hit")],
        hasMore: false,
        nextBeforeSeq: null,
        hasNewer: false,
      })
      .mockResolvedValueOnce({
        messages: [message(30, "new hit")],
        hasMore: false,
        nextBeforeSeq: null,
        hasNewer: false,
      });

    const scope = effectScope();
    const search = scope.run(() =>
      useRoomSearch({
        active: ref(true),
        activeMainTab,
        isArchivedChannel: ref(false),
        roomId: () => "room-1",
        channelId: () => "chan-1",
        isBusy: () => false,
        focusInput,
        onRefreshRoom,
        onJumpToMessage,
      }),
    )!;

    try {
      await search.openSearch();
      expect(activeMainTab.value).toBe("chat");
      expect(search.searchExpanded.value).toBe(true);
      expect(focusInput).toHaveBeenCalledOnce();

      search.searchText.value = "hit";
      await search.submitOrStepSearch(1);
      expect(fetchRoomMessages).toHaveBeenCalledTimes(1);
      expect(search.canStepOnEnter.value).toBe(true);
      expect(search.activeResultId.value).toBeUndefined();

      // Unchanged keyword + existing results: Enter steps forward, Shift+Enter steps backward
      await search.submitOrStepSearch(1);
      expect(search.activeResultId.value).toBe("m-20");
      expect(fetchRoomMessages).toHaveBeenCalledTimes(1);

      await search.submitOrStepSearch(1);
      expect(search.activeResultId.value).toBe("m-10");
      expect(fetchRoomMessages).toHaveBeenCalledTimes(1);

      await search.submitOrStepSearch(-1);
      expect(search.activeResultId.value).toBe("m-20");
      expect(fetchRoomMessages).toHaveBeenCalledTimes(1);

      // Changed keyword disables stepping and executes a new search on Enter
      search.searchText.value = "new";
      expect(search.canStepOnEnter.value).toBe(false);
      await search.submitOrStepSearch(-1);
      expect(fetchRoomMessages).toHaveBeenCalledTimes(1);

      await search.submitOrStepSearch(1);
      expect(fetchRoomMessages).toHaveBeenCalledTimes(2);
      expect(search.keyword.value).toBe("new");
      expect(search.results.value.map((item) => item.seq)).toEqual([30]);
    } finally {
      scope.stop();
    }
  });
});
