<template>
  <section
    v-if="open"
    class="room-search-panel"
    role="region"
    :aria-label="t('room.searchResultsLabel')"
    @keydown.escape.stop.prevent="emit('close')"
  >
    <div class="room-search-panel-body">
      <AppLoading v-if="loading" class="room-search-panel-state">
        {{ t("room.searchingMessages") }}
      </AppLoading>

      <div v-else-if="error && !results.length" class="room-search-panel-error" role="alert">
        <p>{{ translateMessage(error) }}</p>
        <AppButton variant="plain" @click="emit('retry')">{{ t("common.retry") }}</AppButton>
      </div>

      <p v-else-if="!results.length" class="room-search-panel-state">
        {{ t("timeline.noMatches") }}
      </p>

      <template v-else>
        <ul class="room-search-result-list" role="list">
          <li
            v-for="item in rows"
            :key="item.message.id"
            class="room-search-result-item"
            :class="{ 'is-active': item.message.id === activeResultId }"
            @click="emit('view-context', item.message)"
            @contextmenu="handleResultContextMenu($event, item.message)"
          >
            <div class="room-search-result-meta">
              <span class="room-search-result-sender">{{ item.senderName }}</span>
              <span class="room-search-result-seq">#{{ item.message.seq }}</span>
              <time class="room-search-result-time" :datetime="item.message.createdAt">
                {{ formatDateTime(item.message.createdAt) }}
              </time>
            </div>
            <div class="room-search-result-row">
              <p class="room-search-result-snippet">
                <template v-for="(segment, idx) in item.segments" :key="idx">
                  <mark v-if="segment.match" class="search-highlight">{{ segment.text }}</mark>
                  <template v-else>{{ segment.text }}</template>
                </template>
              </p>
              <AppButton
                variant="plain"
                class="room-search-context-btn"
                @click.stop="emit('view-context', item.message)"
              >
                {{ t("room.viewContext") }}
              </AppButton>
            </div>
          </li>
        </ul>

        <div v-if="error" class="room-search-panel-inline-error" role="alert">
          <span>{{ translateMessage(error) }}</span>
          <AppButton variant="plain" @click="emit('load-more')">{{ t("common.retry") }}</AppButton>
        </div>

        <div v-if="hasMore" class="room-search-panel-footer">
          <AppButton
            variant="plain"
            :loading="loadingMore"
            :loading-label="t('common.loading')"
            @click="emit('load-more')"
          >
            {{ t("room.loadMoreSearchResults") }}
          </AppButton>
        </div>
      </template>
    </div>
  </section>
</template>

<script setup lang="ts">
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppLoading from "@/components/AppLoading.vue";
  import { messageText } from "@/domains/room/inlineSkills";
  import { useMemberDisplayName } from "@/domains/room/memberDisplayName";
  import { buildSearchResultContextMenuItems } from "@/domains/room/messageContextMenu";
  import { buildSearchSnippet } from "@/domains/room/roomSearchHighlight";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import { openContextMenuFromEvent } from "@/services/contextMenu";
  import type { Member, RoomMessage } from "@/services/roomApi";
  import { useToastsStore } from "@/stores/toasts";
  import { copyText } from "@/utils/clipboard";
  import { formatDateTime } from "@/utils/time";

  const props = defineProps<{
    open: boolean;
    keyword: string;
    highlightTerms?: readonly string[];
    results: RoomMessage[];
    members: Member[];
    loading: boolean;
    loadingMore: boolean;
    error: MessageDescriptor | null;
    hasMore: boolean;
    activeResultId?: string;
  }>();

  const emit = defineEmits<{
    close: [];
    retry: [];
    "load-more": [];
    "view-context": [message: RoomMessage];
    "copy-link": [message: RoomMessage];
  }>();

  const { t } = useI18n();
  const toasts = useToastsStore();
  const displayMemberName = useMemberDisplayName();

  async function handleCopyMessageContent(message: RoomMessage): Promise<void> {
    try {
      await copyText(messageText(message.content, message.capabilities));
      toasts.success({ key: "notice.copied" });
    } catch {
      toasts.error({ key: "notice.copyFailed" });
    }
  }

  function handleResultContextMenu(event: MouseEvent, message: RoomMessage): void {
    openContextMenuFromEvent(event, {
      ariaLabel: t("timeline.copyMessage", { seq: message.seq }),
      items: buildSearchResultContextMenuItems({
        t,
        onViewContext: () => emit("view-context", message),
        onCopyContent: () => handleCopyMessageContent(message),
        onCopyLink: () => emit("copy-link", message),
      }),
    });
  }

  const membersById = computed(() => new Map(props.members.map((member) => [member.id, member])));
  const snippetCache = new Map<
    string,
    { content: string; segments: ReturnType<typeof buildSearchSnippet> }
  >();
  let cachedKeywordKey = "";

  const keywordKey = computed(() => {
    const terms = props.highlightTerms ?? [props.keyword];
    return `${terms.join("\u001f")}\u001e${t("room.searchImagePlaceholder")}`;
  });

  const rows = computed(() => {
    const nextKeywordKey = keywordKey.value;
    if (nextKeywordKey !== cachedKeywordKey) {
      snippetCache.clear();
      cachedKeywordKey = nextKeywordKey;
    }
    const terms = props.highlightTerms ?? props.keyword;
    const imagePlaceholder = t("room.searchImagePlaceholder");
    return props.results.map((message) => {
      const existing = snippetCache.get(message.id);
      let segments: ReturnType<typeof buildSearchSnippet>;
      if (existing && existing.content === message.content) {
        segments = existing.segments;
      } else {
        segments = buildSearchSnippet(message.content, message.capabilities, terms, {
          imagePlaceholder,
        });
        snippetCache.set(message.id, { content: message.content, segments });
      }
      return {
        message,
        senderName: displayMemberName(
          membersById.value.get(message.senderId),
          message.senderName || message.senderId,
        ),
        segments,
      };
    });
  });
</script>
