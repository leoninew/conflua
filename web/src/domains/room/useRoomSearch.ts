import { computed, nextTick, ref, watch, type Ref } from "vue";

import type { RoomMainTab } from "@/domains/room/useRoomPanel";
import { useBackHandler } from "@/services/mobileBack";
import type { MessageQuery } from "@/services/roomApi";

export type RoomSearchOptions = {
  active: Ref<boolean>;
  activeMainTab: Ref<RoomMainTab>;
  isArchivedChannel: Ref<boolean>;
  isBusy: () => boolean;
  focusInput: () => void;
  onLoadLatest: () => Promise<void>;
  onRefreshRoom: () => Promise<void>;
};

export function useRoomSearch(options: RoomSearchOptions) {
  const searchText = ref("");
  const keyword = ref("");
  const searchOpen = ref(false);
  const searchExpanded = computed(() => searchOpen.value || Boolean(keyword.value));

  function filters(): MessageQuery {
    return {
      keyword: keyword.value || undefined,
    };
  }

  function resetSearch(): void {
    searchText.value = "";
    keyword.value = "";
    searchOpen.value = false;
  }

  async function openSearch(): Promise<void> {
    searchOpen.value = true;
    await nextTick();
    options.focusInput();
  }

  function handleSearchFocusOutOutside(): void {
    if (!searchText.value.trim() && !keyword.value) {
      searchOpen.value = false;
    }
  }

  function closeSearch(): void {
    searchOpen.value = false;
    if (searchText.value || keyword.value) {
      const hadKeyword = Boolean(keyword.value);
      searchText.value = "";
      keyword.value = "";
      if (hadKeyword) {
        void options.onLoadLatest();
      }
    }
  }

  async function submitSearch(): Promise<void> {
    if (options.isBusy()) {
      return;
    }
    keyword.value = searchText.value.trim();
    if (keyword.value || options.isArchivedChannel.value) {
      await options.onLoadLatest();
    } else {
      await options.onRefreshRoom();
    }
  }

  watch(searchText, (value) => {
    if (options.active.value && !value.trim() && keyword.value) {
      keyword.value = "";
      void options.onLoadLatest();
    }
  });

  useBackHandler(
    () => options.active.value && options.activeMainTab.value === "chat" && searchExpanded.value,
    () => closeSearch(),
  );

  return {
    searchText,
    keyword,
    searchOpen,
    searchExpanded,
    filters,
    resetSearch,
    openSearch,
    handleSearchFocusOutOutside,
    closeSearch,
    submitSearch,
  };
}
