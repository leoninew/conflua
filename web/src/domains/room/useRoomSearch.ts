import { computed, nextTick, onScopeDispose, ref, watch, type Ref } from "vue";

import { resolveRoomSearchQuery } from "@/domains/room/roomSearchQuery";
import type { RoomMainTab } from "@/domains/room/useRoomPanel";
import type { MessageDescriptor } from "@/i18n";
import { ApiClientError, describeApiError } from "@/services/api";
import { useBackHandler } from "@/services/mobileBack";
import {
  fetchRoomMessages,
  type Member,
  type MemberGroup,
  type MessageQuery,
  type RoomMessage,
} from "@/services/roomApi";

const SEARCH_PAGE_SIZE = 30;

export type RoomSearchOptions = {
  active: Ref<boolean>;
  activeMainTab: Ref<RoomMainTab>;
  isArchivedChannel: Ref<boolean>;
  roomId: () => string | undefined;
  channelId: () => string | undefined;
  members?: () => readonly Member[];
  groups?: () => readonly MemberGroup[];
  humanDisplayNames?: () => readonly string[];
  isBusy: () => boolean;
  focusInput: (options?: { select?: boolean }) => void;
  onRefreshRoom: () => Promise<void>;
  onJumpToMessage: (message: RoomMessage) => Promise<void>;
  onFilteredResultsLoaded?: () => Promise<void> | void;
  onFocusFilteredMessage?: (message: RoomMessage) => Promise<void> | void;
};

function mergeResultsDescending(
  existing: readonly RoomMessage[],
  incoming: readonly RoomMessage[],
): RoomMessage[] {
  const byId = new Map<string, RoomMessage>();
  for (const item of existing) {
    byId.set(item.id, item);
  }
  for (const item of incoming) {
    byId.set(item.id, item);
  }
  return [...byId.values()].sort((left, right) => right.seq - left.seq);
}

export function useRoomSearch(options: RoomSearchOptions) {
  const searchText = ref("");
  const keyword = ref("");
  const highlightTerms = ref<string[]>([]);
  const activeFilters = ref<MessageQuery | null>(null);
  const hasStructuredFilters = ref(false);
  const viewingContext = ref(false);
  const searchOpen = ref(false);
  const resultsOpen = ref(false);
  const results = ref<RoomMessage[]>([]);
  const loading = ref(false);
  const loadingMore = ref(false);
  const error = ref<MessageDescriptor | null>(null);
  const hasMore = ref(false);
  const nextBeforeSeq = ref<number | null>(null);
  const activeResultId = ref<string | undefined>(undefined);

  let searchController: AbortController | null = null;
  let searchVersion = 0;

  const searchExpanded = computed(() => searchOpen.value || Boolean(keyword.value));
  const timelineFilterActive = computed(
    () => Boolean(keyword.value) && hasStructuredFilters.value && !viewingContext.value,
  );
  const filteredMessages = computed(() => [...results.value].reverse());
  const activeResultIndex = computed(() =>
    activeResultId.value ? results.value.findIndex((item) => item.id === activeResultId.value) : -1,
  );

  function filters(): MessageQuery {
    return {};
  }

  function cancelRequests(): void {
    searchVersion++;
    searchController?.abort();
    searchController = null;
    loading.value = false;
    loadingMore.value = false;
  }

  function clearResults(): void {
    cancelRequests();
    highlightTerms.value = [];
    activeFilters.value = null;
    hasStructuredFilters.value = false;
    viewingContext.value = false;
    results.value = [];
    error.value = null;
    hasMore.value = false;
    nextBeforeSeq.value = null;
    resultsOpen.value = false;
    activeResultId.value = undefined;
  }

  function resetSearch(): void {
    searchText.value = "";
    keyword.value = "";
    searchOpen.value = false;
    clearResults();
  }

  async function openSearch(): Promise<void> {
    if (options.activeMainTab.value !== "chat") {
      options.activeMainTab.value = "chat";
    }
    searchOpen.value = true;
    if (keyword.value && !timelineFilterActive.value) {
      resultsOpen.value = true;
    }
    await nextTick();
    options.focusInput();
  }

  function reopenResults(): void {
    if (!keyword.value) {
      return;
    }
    searchOpen.value = true;
    resultsOpen.value = true;
  }

  function toggleResults(): void {
    if (resultsOpen.value) {
      resultsOpen.value = false;
      return;
    }
    reopenResults();
  }

  function closeResults(): void {
    resultsOpen.value = false;
  }

  function handleSearchFocusOutOutside(): void {
    if (!searchText.value.trim() && !keyword.value) {
      searchOpen.value = false;
      resultsOpen.value = false;
    }
  }

  function closeSearch(): void {
    searchOpen.value = false;
    searchText.value = "";
    keyword.value = "";
    clearResults();
  }

  async function runSearch(term: string): Promise<void> {
    const roomId = options.roomId();
    const channelId = options.channelId();
    if (!roomId || !channelId) {
      return;
    }
    cancelRequests();
    const resolved = resolveRoomSearchQuery(term, {
      members: options.members?.() ?? [],
      groups: options.groups?.() ?? [],
      humanDisplayNames: options.humanDisplayNames?.() ?? [],
    });
    highlightTerms.value = resolved.highlightTerms;
    hasStructuredFilters.value = resolved.hasStructuredFilters;
    viewingContext.value = false;
    resultsOpen.value = !resolved.hasStructuredFilters;
    error.value = null;
    results.value = [];
    hasMore.value = false;
    nextBeforeSeq.value = null;
    activeResultId.value = undefined;
    if (resolved.unsatisfiable) {
      activeFilters.value = null;
      return;
    }
    const queryFilters: MessageQuery = { ...resolved.filters };
    activeFilters.value = queryFilters;
    const version = searchVersion;
    const controller = new AbortController();
    searchController = controller;
    loading.value = true;
    let shouldNotifyFilteredLoaded = false;
    try {
      const page = await fetchRoomMessages(
        roomId,
        { ...queryFilters, limit: SEARCH_PAGE_SIZE },
        controller.signal,
        channelId,
      );
      if (version !== searchVersion || controller.signal.aborted) {
        return;
      }
      results.value = mergeResultsDescending([], page.messages);
      hasMore.value = page.hasMore;
      nextBeforeSeq.value = page.nextBeforeSeq;
      shouldNotifyFilteredLoaded = resolved.hasStructuredFilters;
    } catch (caught) {
      if (
        version !== searchVersion ||
        controller.signal.aborted ||
        (caught instanceof ApiClientError && caught.kind === "canceled")
      ) {
        return;
      }
      error.value = describeApiError(caught, "errors.messageLoad");
    } finally {
      if (version === searchVersion) {
        loading.value = false;
      }
    }
    if (shouldNotifyFilteredLoaded && version === searchVersion) {
      await options.onFilteredResultsLoaded?.();
    }
  }

  async function submitSearch(): Promise<void> {
    if (options.isBusy()) {
      return;
    }
    const trimmed = searchText.value.trim();
    if (!trimmed) {
      if (keyword.value) {
        keyword.value = "";
        clearResults();
        return;
      }
      if (!options.isArchivedChannel.value) {
        await options.onRefreshRoom();
      }
      return;
    }
    keyword.value = trimmed;
    await runSearch(trimmed);
  }

  async function filterByQuery(query: string): Promise<void> {
    const trimmed = query.trim();
    if (!trimmed) {
      return;
    }
    if (options.activeMainTab.value !== "chat") {
      options.activeMainTab.value = "chat";
    }
    searchOpen.value = true;
    searchText.value = trimmed;
    keyword.value = trimmed;
    await nextTick();
    options.focusInput({ select: false });
    if (options.isBusy()) {
      return;
    }
    await runSearch(trimmed);
  }

  async function loadMoreResults(): Promise<void> {
    const roomId = options.roomId();
    const channelId = options.channelId();
    const beforeSeq = nextBeforeSeq.value;
    const filtersToUse = activeFilters.value;
    if (
      !roomId ||
      !channelId ||
      !keyword.value ||
      !filtersToUse ||
      !hasMore.value ||
      !beforeSeq ||
      loading.value ||
      loadingMore.value
    ) {
      return;
    }
    const version = searchVersion;
    const controller = new AbortController();
    searchController = controller;
    loadingMore.value = true;
    error.value = null;
    try {
      const page = await fetchRoomMessages(
        roomId,
        { ...filtersToUse, beforeSeq, limit: SEARCH_PAGE_SIZE },
        controller.signal,
        channelId,
      );
      if (version !== searchVersion || controller.signal.aborted) {
        return;
      }
      results.value = mergeResultsDescending(results.value, page.messages);
      hasMore.value = page.hasMore;
      nextBeforeSeq.value = page.nextBeforeSeq;
    } catch (caught) {
      if (
        version !== searchVersion ||
        controller.signal.aborted ||
        (caught instanceof ApiClientError && caught.kind === "canceled")
      ) {
        return;
      }
      error.value = describeApiError(caught, "errors.historyLoad");
    } finally {
      if (version === searchVersion) {
        loadingMore.value = false;
      }
    }
  }

  async function viewContext(message: RoomMessage): Promise<void> {
    activeResultId.value = message.id;
    viewingContext.value = true;
    resultsOpen.value = false;
    await options.onJumpToMessage(message);
  }

  async function stepResult(delta: -1 | 1): Promise<void> {
    if (!results.value.length) {
      return;
    }
    const total = results.value.length;
    const current = activeResultIndex.value;
    const nextIndex = current < 0 ? (delta > 0 ? 0 : total - 1) : (current + delta + total) % total;
    const target = results.value[nextIndex];
    if (!target) {
      return;
    }
    if (timelineFilterActive.value && options.onFocusFilteredMessage) {
      activeResultId.value = target.id;
      await options.onFocusFilteredMessage(target);
      return;
    }
    await viewContext(target);
  }

  const canStepOnEnter = computed(
    () =>
      Boolean(keyword.value) &&
      searchText.value.trim() === keyword.value &&
      results.value.length > 0 &&
      !loading.value,
  );

  async function submitOrStepSearch(delta: -1 | 1 = 1): Promise<void> {
    if (options.isBusy()) {
      return;
    }
    if (canStepOnEnter.value) {
      await stepResult(delta);
      return;
    }
    if (delta > 0) {
      await submitSearch();
    }
  }

  watch(searchText, (value) => {
    if (options.active.value && !value.trim() && keyword.value) {
      keyword.value = "";
      clearResults();
    }
  });

  useBackHandler(
    () =>
      options.active.value &&
      options.activeMainTab.value === "chat" &&
      (resultsOpen.value || searchExpanded.value),
    () => {
      if (resultsOpen.value) {
        closeResults();
      } else {
        closeSearch();
      }
    },
  );

  onScopeDispose(() => {
    cancelRequests();
  });

  return {
    searchText,
    keyword,
    highlightTerms,
    hasStructuredFilters,
    viewingContext,
    timelineFilterActive,
    filteredMessages,
    searchOpen,
    resultsOpen,
    searchExpanded,
    results,
    loading,
    loadingMore,
    error,
    hasMore,
    activeResultId,
    activeResultIndex,
    filters,
    resetSearch,
    openSearch,
    reopenResults,
    toggleResults,
    closeResults,
    handleSearchFocusOutOutside,
    closeSearch,
    submitSearch,
    filterByQuery,
    submitOrStepSearch,
    canStepOnEnter,
    loadMoreResults,
    viewContext,
    stepResult,
  };
}
