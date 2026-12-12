<template>
  <header
    class="room-panel-heading conversation-heading"
    :class="{ 'conversation-heading-tasks': activeMainTab === 'tasks' }"
  >
    <div class="conversation-title">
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
        v-if="activeMainTab === 'chat' || activeMainTab === 'tasks'"
        class="conversation-title-actions"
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
    </div>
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
            :placeholder="t('room.searchPlaceholder')"
            :aria-label="t('room.search')"
            :clear-label="t('room.clearSearch')"
            autocomplete="off"
            @update:model-value="emit('update:searchText', $event)"
            @keydown.escape="emit('close-search')"
          />
        </div>
      </form>
    </div>
    <div
      v-else-if="activeMainTab === 'tasks' && !isArchivedChannel"
      class="conversation-actions task-heading-actions"
    >
      <AppButton
        variant="primary"
        class="task-create-button"
        :disabled="taskCreateDisabled"
        @click="emit('create-task')"
      >
        {{ t("tasks.create") }}
      </AppButton>
    </div>
  </header>
</template>

<script setup lang="ts">
  import { TabsList, TabsTrigger } from "reka-ui";
  import { ref } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import type { RoomMainTab } from "@/domains/room/useRoomPanel";

  defineProps<{
    mobile: boolean;
    activeMainTab: RoomMainTab;
    searchExpanded: boolean;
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
    "search-focus-out-outside": [];
    "open-drawer": [];
    "create-task": [];
  }>();

  const { t } = useI18n();
  const searchForm = ref<HTMLFormElement>();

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
