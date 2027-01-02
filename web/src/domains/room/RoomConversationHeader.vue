<template>
  <header
    class="room-panel-heading conversation-heading"
    :class="{ 'is-search-expanded': activeMainTab === 'chat' && searchExpanded }"
  >
    <TabsList class="conversation-tabs" :aria-label="t('room.mainTabs')">
      <template v-if="mobile">
        <TabsTrigger value="channels" class="conversation-tab">{{
          t(directMode ? "direct.chatsLabel" : "channel.label")
        }}</TabsTrigger>
        <TabsTrigger v-if="!directMode" value="members" class="conversation-tab">{{
          t("sidebar.members")
        }}</TabsTrigger>
      </template>
      <AppTooltip
        :text="chatTabShortcutKeys.length > 0 ? t('room.title') : undefined"
        :shortcut="chatTabShortcutKeys"
      >
        <TabsTrigger
          value="chat"
          class="conversation-tab"
          :aria-keyshortcuts="chatTabAriaKeyshortcuts"
        >
          {{ t("room.title") }}
        </TabsTrigger>
      </AppTooltip>
      <AppTooltip
        v-if="!directMode"
        :text="tasksTabShortcutKeys.length > 0 ? t('tasks.panel') : undefined"
        :shortcut="tasksTabShortcutKeys"
      >
        <TabsTrigger
          value="tasks"
          class="conversation-tab"
          :aria-keyshortcuts="tasksTabAriaKeyshortcuts"
        >
          {{ t("tasks.panel") }}
        </TabsTrigger>
      </AppTooltip>
      <TabsTrigger v-if="mobile" value="files" class="conversation-tab">
        {{ t("workspace.tabs.files") }}
      </TabsTrigger>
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
            @keydown="onSearchKeydown"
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
    <div v-if="hasTitleActions" class="conversation-title-actions">
      <AppTooltip
        v-if="activeMainTab === 'chat' && !searchExpanded"
        :text="t('room.openSearch')"
        :shortcut="searchShortcutKeys"
      >
        <button
          type="button"
          class="icon-button search-toggle"
          :aria-label="t('room.openSearch')"
          :aria-keyshortcuts="searchAriaKeyshortcuts"
          aria-expanded="false"
          @click="emit('open-search')"
        >
          <AppIcon name="search" />
        </button>
      </AppTooltip>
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
      <AppTooltip v-if="showGitGraphButton" :text="t('workspace.gitGraph.openTooltip')">
        <button
          type="button"
          class="icon-button git-graph-toggle"
          :aria-label="t('workspace.gitGraph.openTooltip')"
          data-testid="room-open-git-graph"
          @click="emit('open-git-graph')"
        >
          <AppIcon name="git-branch" />
        </button>
      </AppTooltip>
      <AppTooltip
        v-if="showDetailsToggle"
        :text="t('sidebar.openDetails')"
        :shortcut="detailsShortcutKeys"
      >
        <AppButton
          variant="plain"
          class="icon-button details-toggle"
          :aria-label="t('sidebar.openRight')"
          :aria-keyshortcuts="detailsAriaKeyshortcuts"
          :aria-expanded="drawerOpen"
          @click="emit('open-drawer')"
        >
          <AppIcon name="info" />
        </AppButton>
      </AppTooltip>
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
  import AppTooltip from "@/components/AppTooltip.vue";
  import ProjectDeviceShuttle from "@/domains/remote/ProjectDeviceShuttle.vue";
  import { useOptionalProjectShuttle } from "@/domains/remote/useProjectShuttle";
  import type { RoomMainTab } from "@/domains/room/useRoomPanel";
  import { isAndroidShell } from "@/services/capacitorShell";
  import { formatAriaKeyshortcuts, formatShortcutKeys } from "@/services/keyboardShortcuts";

  const props = withDefaults(
    defineProps<{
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
      searchKeyword?: string;
      searchDisabled: boolean;
      drawerOpen: boolean;
      detailsVisible?: boolean;
      isArchivedChannel: boolean;
      directMode?: boolean;
      showGitGraphAction?: boolean;
      taskCreateDisabled: boolean;
    }>(),
    {
      searchKeyword: undefined,
      detailsVisible: undefined,
      directMode: false,
      showGitGraphAction: false,
    },
  );

  const emit = defineEmits<{
    "update:searchText": [value: string];
    "open-search": [];
    "close-search": [];
    "submit-search": [];
    "toggle-search-results": [];
    "step-search-result": [delta: -1 | 1];
    "search-focus-out-outside": [];
    "open-git-graph": [];
    "open-drawer": [];
    "create-task": [];
  }>();

  const { t } = useI18n();
  const shuttle = useOptionalProjectShuttle();
  const searchForm = ref<HTMLFormElement>();

  const showGitGraphButton = computed(
    () => !props.mobile && !props.directMode && Boolean(props.showGitGraphAction),
  );

  const showDetailsToggle = computed(
    () =>
      !props.directMode &&
      (props.activeMainTab === "chat" || props.activeMainTab === "tasks") &&
      (!props.detailsVisible || props.drawerOpen),
  );

  const hasTitleActions = computed(
    () =>
      (props.activeMainTab === "chat" || props.activeMainTab === "tasks") &&
      ((props.activeMainTab === "chat" && !props.searchExpanded) ||
        (props.activeMainTab === "tasks" && !props.isArchivedChannel) ||
        (!props.mobile && Boolean(shuttle?.visible.value || shuttle?.loading.value)) ||
        showGitGraphButton.value ||
        showDetailsToggle.value),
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

  const desktopShortcutsEnabled = computed(() => !props.mobile && !isAndroidShell());
  const chatTabShortcutKeys = computed(() =>
    desktopShortcutsEnabled.value ? formatShortcutKeys("switch-tab-chat") : [],
  );
  const chatTabAriaKeyshortcuts = computed(() =>
    desktopShortcutsEnabled.value ? formatAriaKeyshortcuts("switch-tab-chat") : undefined,
  );
  const tasksTabShortcutKeys = computed(() =>
    desktopShortcutsEnabled.value && !props.directMode
      ? formatShortcutKeys("switch-tab-tasks")
      : [],
  );
  const tasksTabAriaKeyshortcuts = computed(() =>
    desktopShortcutsEnabled.value && !props.directMode
      ? formatAriaKeyshortcuts("switch-tab-tasks")
      : undefined,
  );
  const searchShortcutKeys = computed(() =>
    desktopShortcutsEnabled.value ? formatShortcutKeys("search-messages") : [],
  );
  const searchAriaKeyshortcuts = computed(() =>
    desktopShortcutsEnabled.value ? formatAriaKeyshortcuts("search-messages") : undefined,
  );
  const detailsShortcutKeys = computed(() =>
    desktopShortcutsEnabled.value ? formatShortcutKeys("toggle-right-panel") : [],
  );
  const detailsAriaKeyshortcuts = computed(() =>
    desktopShortcutsEnabled.value ? formatAriaKeyshortcuts("toggle-right-panel") : undefined,
  );

  function onSearchFocusOut(event: FocusEvent): void {
    const nextFocus = event.relatedTarget;
    if (nextFocus instanceof Node && searchForm.value?.contains(nextFocus)) {
      return;
    }
    emit("search-focus-out-outside");
  }

  function onSearchKeydown(event: KeyboardEvent): void {
    if (event.isComposing || event.keyCode === 229) {
      return;
    }
    if (event.key === "Escape") {
      emit("close-search");
      return;
    }
    if (event.key !== "Enter" || event.ctrlKey || event.metaKey || event.altKey) {
      return;
    }
    const canStep =
      props.searchActive &&
      props.searchKeyword !== undefined &&
      props.searchText.trim() === props.searchKeyword &&
      props.searchResultCount > 0 &&
      !props.searchLoading &&
      !props.searchDisabled;
    if (canStep) {
      event.preventDefault();
      emit("step-search-result", event.shiftKey ? -1 : 1);
    }
  }

  function focusSearchInput(options?: { select?: boolean }): void {
    const input = searchForm.value?.querySelector<HTMLInputElement>("input[type='search']");
    if (!input) {
      return;
    }
    input.focus();
    if (input.value) {
      if (options?.select === false) {
        const end = input.value.length;
        input.setSelectionRange?.(end, end);
      } else {
        input.select();
      }
    }
  }

  defineExpose({
    focusSearchInput,
    focusSearch: focusSearchInput,
  });
</script>
