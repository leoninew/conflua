<template>
  <header class="room-panel-heading conversation-heading">
    <TabsList class="conversation-tabs" :aria-label="t('room.mainTabs')">
      <template v-if="mobile">
        <TabsTrigger value="channels" class="conversation-tab">{{
          t("channel.label")
        }}</TabsTrigger>
        <TabsTrigger value="members" class="conversation-tab">{{
          t("sidebar.members")
        }}</TabsTrigger>
      </template>
      <TabsTrigger value="chat" class="conversation-tab">{{ t("room.title") }}</TabsTrigger>
      <TabsTrigger value="tasks" class="conversation-tab">{{ t("tasks.panel") }}</TabsTrigger>
    </TabsList>
    <div
      v-if="activeMainTab === 'chat' && searchExpanded"
      class="conversation-actions conversation-search-actions"
    >
      <form
        ref="searchForm"
        class="conversation-search"
        role="search"
        :aria-label="t('room.searchRoom')"
        @submit.prevent="emit('submit-search')"
        @focusout="onSearchFocusOut"
      >
        <div class="conversation-search-field">
          <button
            type="submit"
            class="conversation-search-submit"
            :aria-label="searchText.trim() ? t('room.search') : t('room.refresh')"
            :title="searchText.trim() ? t('room.search') : t('room.refresh')"
            :disabled="searchDisabled"
          >
            <AppIcon name="search" />
          </button>
          <AppInput
            :model-value="searchText"
            type="search"
            name="keyword"
            maxlength="200"
            :clearable="false"
            :placeholder="t('room.searchPlaceholder')"
            :aria-label="t('room.search')"
            autocomplete="off"
            @update:model-value="emit('update:searchText', $event)"
            @keydown.escape="emit('close-search')"
          />
        </div>
        <div class="conversation-search-nav">
          <template v-if="searchActive">
            <span class="conversation-search-count" aria-live="polite">
              {{ searchCountLabel }}
            </span>
            <button
              type="button"
              class="icon-button conversation-search-action"
              :aria-label="t('room.previousSearchResult')"
              :title="t('room.previousSearchResult')"
              :disabled="searchLoading || searchResultCount === 0"
              @click="emit('step-search-result', -1)"
            >
              <AppIcon name="arrow-up" />
            </button>
            <button
              type="button"
              class="icon-button conversation-search-action"
              :aria-label="t('room.nextSearchResult')"
              :title="t('room.nextSearchResult')"
              :disabled="searchLoading || searchResultCount === 0"
              @click="emit('step-search-result', 1)"
            >
              <AppIcon name="arrow-down" />
            </button>
            <button
              type="button"
              class="icon-button conversation-search-action"
              :class="{ 'is-active': searchResultsOpen }"
              :aria-expanded="searchResultsOpen"
              :aria-pressed="searchResultsOpen"
              :aria-label="t('room.toggleSearchResults')"
              :title="t('room.toggleSearchResults')"
              @click="emit('toggle-search-results')"
            >
              <AppIcon name="list" />
            </button>
          </template>
          <button
            type="button"
            class="icon-button conversation-search-action"
            :aria-label="t('room.closeSearch')"
            :title="t('room.closeSearch')"
            @click="emit('close-search')"
          >
            <AppIcon name="close" />
          </button>
        </div>
      </form>
    </div>
    <div
      v-if="activeMainTab === 'chat' || activeMainTab === 'tasks'"
      class="conversation-title-actions"
      :class="{ 'is-details-only': !hasPrimaryAction }"
    >
      <button
        v-if="activeMainTab === 'chat' && !searchExpanded"
        type="button"
        class="icon-button search-toggle"
        :aria-label="t('room.openSearch')"
        :title="t('room.openSearch')"
        aria-expanded="false"
        @click="emit('open-search')"
      >
        <AppIcon name="search" />
      </button>
      <button
        v-if="activeMainTab === 'tasks' && !isArchivedChannel"
        type="button"
        class="icon-button task-create-toggle"
        :disabled="taskCreateDisabled"
        :aria-label="t('tasks.create')"
        :title="t('tasks.create')"
        @click="emit('create-task')"
      >
        <AppIcon name="plus" />
      </button>
      <ProjectDeviceShuttle v-if="!mobile" variant="desktop" />
      <AppButton
        variant="plain"
        class="icon-button details-toggle"
        :aria-label="t('sidebar.openRight')"
        :title="t('sidebar.openDetails')"
        :aria-expanded="drawerOpen"
        @click="emit('open-drawer')"
      >
        <AppIcon name="panel-right-open" />
      </AppButton>
    </div>
  </header>
</template>

<script setup lang="ts">
  import { TabsList, TabsTrigger } from "reka-ui";
  import { computed, ref } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import ProjectDeviceShuttle from "@/domains/remote/ProjectDeviceShuttle.vue";
  import { useOptionalProjectShuttle } from "@/domains/remote/useProjectShuttle";
  import type { RoomMainTab } from "@/domains/room/useRoomPanel";

  const props = defineProps<{
    mobile: boolean;
    activeMainTab: RoomMainTab;
    searchExpanded: boolean;
    searchActive: boolean;
    searchResultsOpen: boolean;
    searchLoading: boolean;
    searchResultCount: number;
    searchHasMore: boolean;
    searchActiveIndex: number;
    searchText: string;
    searchDisabled: boolean;
    drawerOpen: boolean;
    isArchivedChannel: boolean;
    taskCreateDisabled: boolean;
  }>();

  const emit = defineEmits<{
    "update:searchText": [value: string];
    "open-search": [];
    "close-search": [];
    "submit-search": [];
    "toggle-search-results": [];
    "step-search-result": [delta: -1 | 1];
    "search-focus-out-outside": [];
    "open-drawer": [];
    "create-task": [];
  }>();

  const { t } = useI18n();
  const shuttle = useOptionalProjectShuttle();
  const searchForm = ref<HTMLFormElement>();

  const hasPrimaryAction = computed(
    () =>
      (props.activeMainTab === "chat" && !props.searchExpanded) ||
      (props.activeMainTab === "tasks" && !props.isArchivedChannel) ||
      (!props.mobile && Boolean(shuttle?.visible.value || shuttle?.loading.value)),
  );

  const searchCountLabel = computed(() => {
    if (props.searchLoading) {
      return "…";
    }
    if (props.searchResultCount === 0) {
      return t("room.searchNoResultsShort");
    }
    const suffix = props.searchHasMore ? "+" : "";
    const current = props.searchActiveIndex >= 0 ? props.searchActiveIndex + 1 : 0;
    return `${current} / ${props.searchResultCount}${suffix}`;
  });

  function onSearchFocusOut(event: FocusEvent): void {
    const nextFocus = event.relatedTarget;
    if (nextFocus instanceof Node && searchForm.value?.contains(nextFocus)) {
      return;
    }
    emit("search-focus-out-outside");
  }

  function focusSearchInput(): void {
    searchForm.value?.querySelector<HTMLInputElement>("input[type='search']")?.focus();
  }

  defineExpose({ focusSearchInput });
</script>
