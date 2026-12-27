import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, ref } from "vue";

import type { RoomMainTab } from "@/domains/room/useRoomPanel";
import { useRoomSearch } from "@/domains/room/useRoomSearch";
import { fetchRoomMessages } from "@/services/roomApi";
import type * as roomApi from "@/services/roomApi";
import type { Member, MemberGroup, RoomMessage } from "@/services/roomApi";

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
      expect(search.highlightTerms.value).toEqual(["hit"]);
      expect(search.resultsOpen.value).toBe(true);
      expect(search.results.value.map((item) => item.seq)).toEqual([25, 10]);
      expect(search.hasMore.value).toBe(true);
      expect(fetchRoomMessages).toHaveBeenNthCalledWith(
        1,
        "room-1",
        { terms: ["hit"], limit: 30 },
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
        { terms: ["hit"], beforeSeq: 10, limit: 30 },
        expect.any(AbortSignal),
        "chan-1",
      );

      // Viewing context closes the floating list while preserving keyword and highlightTerms
      const target = search.results.value[1]!;
      await search.viewContext(target);
      expect(search.resultsOpen.value).toBe(false);
      expect(search.keyword.value).toBe("hit");
      expect(search.highlightTerms.value).toEqual(["hit"]);
      expect(search.activeResultId.value).toBe("m-10");
      expect(search.activeResultIndex.value).toBe(1);
      expect(onJumpToMessage).toHaveBeenCalledWith(target);

      // Stepping to next match jumps directly
      await search.stepResult(1);
      expect(search.activeResultId.value).toBe("m-3");
      expect(onJumpToMessage).toHaveBeenLastCalledWith(search.results.value[2]);

      // Clearing input removes keyword, highlightTerms & results
      search.searchText.value = "";
      await nextTick();
      expect(search.keyword.value).toBe("");
      expect(search.highlightTerms.value).toEqual([]);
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

  it("resolves structured filters, preserves them on pagination, handles pure filters, and short-circuits unsatisfiable queries", async () => {
    const members: Member[] = [
      {
        id: "u-human",
        name: "用户",
        kind: "human",
        initials: "用户",
        presence: "available",
        activity: "",
        activitySource: "human",
        sessionId: null,
        groupId: null,
        observedAt: null,
        deletedAt: null,
      },
      {
        id: "m-dev-old",
        name: "开发",
        kind: "agent",
        initials: "开发",
        presence: "offline",
        activity: "",
        activitySource: "codex",
        sessionId: null,
        groupId: null,
        observedAt: null,
        deletedAt: "2026-12-20T00:00:00Z",
      },
      {
        id: "m-dev",
        name: "开发",
        kind: "agent",
        initials: "开发",
        presence: "available",
        activity: "",
        activitySource: "codex",
        sessionId: null,
        groupId: null,
        observedAt: null,
        deletedAt: null,
      },
    ];
    const groups: MemberGroup[] = [{ id: "g-core", name: "核心组", parentGroupId: null }];

    vi.mocked(fetchRoomMessages)
      .mockResolvedValueOnce({
        messages: [message(20, "deploy failed")],
        hasMore: true,
        nextBeforeSeq: 20,
        hasNewer: false,
      })
      .mockResolvedValueOnce({
        messages: [message(10, "older deploy failed")],
        hasMore: false,
        nextBeforeSeq: null,
        hasNewer: true,
      })
      .mockResolvedValueOnce({
        messages: [message(30, "pure filter msg")],
        hasMore: false,
        nextBeforeSeq: null,
        hasNewer: false,
      });

    const scope = effectScope();
    const search = scope.run(() =>
      useRoomSearch({
        active: ref(true),
        activeMainTab: ref<RoomMainTab>("chat"),
        isArchivedChannel: ref(false),
        roomId: () => "room-1",
        channelId: () => "chan-1",
        members: () => members,
        groups: () => groups,
        humanDisplayNames: () => ["Leon"],
        isBusy: () => false,
        focusInput: vi.fn(),
        onRefreshRoom: vi.fn().mockResolvedValue(undefined),
        onJumpToMessage: vi.fn().mockResolvedValue(undefined),
      }),
    )!;

    try {
      search.searchText.value = "sender:开发 to:核心组 deploy failed -noise";
      await search.submitSearch();

      expect(search.keyword.value).toBe("sender:开发 to:核心组 deploy failed -noise");
      expect(search.highlightTerms.value).toEqual(["deploy", "failed"]);
      expect(fetchRoomMessages).toHaveBeenNthCalledWith(
        1,
        "room-1",
        {
          senderIds: ["m-dev-old", "m-dev"],
          groupIds: ["g-core"],
          groupNames: ["核心组"],
          terms: ["deploy", "failed"],
          excludeTerms: ["noise"],
          limit: 30,
        },
        expect.any(AbortSignal),
        "chan-1",
      );

      await search.loadMoreResults();
      expect(fetchRoomMessages).toHaveBeenNthCalledWith(
        2,
        "room-1",
        {
          senderIds: ["m-dev-old", "m-dev"],
          groupIds: ["g-core"],
          groupNames: ["核心组"],
          terms: ["deploy", "failed"],
          excludeTerms: ["noise"],
          beforeSeq: 20,
          limit: 30,
        },
        expect.any(AbortSignal),
        "chan-1",
      );

      // Pure filter query leaves highlightTerms empty
      search.searchText.value = "sender:Leon";
      await search.submitSearch();
      expect(search.highlightTerms.value).toEqual([]);
      expect(fetchRoomMessages).toHaveBeenNthCalledWith(
        3,
        "room-1",
        { senderIds: ["u-human"], limit: 30 },
        expect.any(AbortSignal),
        "chan-1",
      );

      // Unsatisfiable query short-circuits locally without calling fetchRoomMessages
      search.searchText.value = "sender:不存在";
      await search.submitSearch();
      expect(fetchRoomMessages).toHaveBeenCalledTimes(3);
      expect(search.results.value).toEqual([]);
      expect(search.hasMore.value).toBe(false);
      expect(search.error.value).toBeNull();
      expect(search.highlightTerms.value).toEqual([]);
    } finally {
      scope.stop();
    }
  });

  it("opens chat search, populates query without overwriting focus selection, and runs search via filterByQuery", async () => {
    const activeMainTab = ref<RoomMainTab>("tasks");
    const focusInput = vi.fn();
    let loadingStatesDuringNotify: boolean[] = [];
    const onFilteredResultsLoaded = vi.fn(() => {
      loadingStatesDuringNotify.push(search.loading.value);
    });
    const onFocusFilteredMessage = vi.fn();
    const onJumpToMessage = vi.fn().mockResolvedValue(undefined);
    const members: Member[] = [
      {
        id: "m-dev",
        name: "开发",
        kind: "agent",
        initials: "开发",
        presence: "available",
        activity: "",
        activitySource: "codex",
        sessionId: null,
        groupId: null,
        observedAt: null,
        deletedAt: null,
      },
      {
        id: "m-prod",
        name: "产品",
        kind: "agent",
        initials: "产品",
        presence: "available",
        activity: "",
        activitySource: "antigravity",
        sessionId: null,
        groupId: null,
        observedAt: null,
        deletedAt: null,
      },
    ];

    vi.mocked(fetchRoomMessages)
      .mockResolvedValueOnce({
        messages: [message(10, "older dev message"), message(15, "dev message")],
        hasMore: false,
        nextBeforeSeq: null,
        hasNewer: false,
      })
      .mockResolvedValueOnce({
        messages: [message(12, "dev to product"), message(20, "latest dev to product")],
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
        members: () => members,
        isBusy: () => false,
        focusInput,
        onRefreshRoom: vi.fn().mockResolvedValue(undefined),
        onJumpToMessage,
        onFilteredResultsLoaded,
        onFocusFilteredMessage,
      }),
    )!;

    try {
      loadingStatesDuringNotify = [];
      await search.filterByQuery("sender:开发");

      expect(activeMainTab.value).toBe("chat");
      expect(search.searchExpanded.value).toBe(true);
      expect(search.searchText.value).toBe("sender:开发");
      expect(search.keyword.value).toBe("sender:开发");
      expect(search.highlightTerms.value).toEqual([]);
      expect(search.timelineFilterActive.value).toBe(true);
      expect(search.resultsOpen.value).toBe(false);
      expect(search.results.value.map((item) => item.seq)).toEqual([15, 10]);
      expect(search.filteredMessages.value.map((item) => item.seq)).toEqual([10, 15]);
      expect(focusInput).toHaveBeenCalledWith({ select: false });
      expect(onFilteredResultsLoaded).toHaveBeenCalledOnce();
      expect(loadingStatesDuringNotify).toEqual([false]);
      expect(fetchRoomMessages).toHaveBeenCalledWith(
        "room-1",
        { senderIds: ["m-dev"], limit: 30 },
        expect.any(AbortSignal),
        "chan-1",
      );

      // Combined sender: + to: filter also clears loading before notifying so timeline can scroll to bottom
      search.searchText.value = "sender:开发 to:产品";
      await search.submitSearch();
      expect(search.timelineFilterActive.value).toBe(true);
      expect(search.filteredMessages.value.map((item) => item.seq)).toEqual([12, 20]);
      expect(onFilteredResultsLoaded).toHaveBeenCalledTimes(2);
      expect(loadingStatesDuringNotify).toEqual([false, false]);
      expect(fetchRoomMessages).toHaveBeenLastCalledWith(
        "room-1",
        { senderIds: ["m-dev"], recipientIds: ["m-prod"], groupNames: ["产品"], limit: 30 },
        expect.any(AbortSignal),
        "chan-1",
      );

      // Stepping stays inside filtered timeline mode without jumping to unfiltered context
      await search.stepResult(1);
      expect(search.timelineFilterActive.value).toBe(true);
      expect(onFocusFilteredMessage).toHaveBeenCalledWith(search.results.value[0]);
      expect(onJumpToMessage).not.toHaveBeenCalled();

      // Explicitly clicking "View context" exits filtered timeline into surrounding context
      await search.viewContext(search.results.value[1]!);
      expect(search.timelineFilterActive.value).toBe(false);
      expect(onJumpToMessage).toHaveBeenCalledWith(search.results.value[1]);

      // Closing search cleanly clears filtered timeline state
      search.closeSearch();
      expect(search.timelineFilterActive.value).toBe(false);
      expect(search.filteredMessages.value).toEqual([]);
    } finally {
      scope.stop();
    }
  });
});
