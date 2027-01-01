<template>
  <AppTooltip :text="tooltipText">
    <span
      class="member-identity"
      :class="{
        'message-identity': appearance === 'author',
        'member-identity-text': appearance === 'text',
        'is-external': isExternal,
      }"
      :tabindex="tooltipText ? 0 : undefined"
      v-bind="$attrs"
    >
      <AppIcon :name="iconName" class="member-marker" />
      <span :class="appearance === 'author' ? 'message-author' : 'member-name'">
        {{ displayMemberName(member, member.id) }}
      </span>
      <span
        v-if="isExternal && showExternalBadge"
        class="status-badge member-external-badge"
        data-tone="info"
        >{{ t("member.externalBadge") }}</span
      >
    </span>
  </AppTooltip>
</template>

<script setup lang="ts">
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import { useMemberDisplayName } from "@/domains/room/memberDisplayName";
  import { memberMarkerIcon, type MemberMarkerIcon } from "@/domains/room/memberSessionName";
  import { isExternalMember } from "@/domains/room/memberStatusHint";
  import type { AgentRuntime, Member } from "@/services/roomApi";
  import { formatCompactDateTime } from "@/utils/time";

  defineOptions({ inheritAttrs: false });
  const { t } = useI18n();
  const displayMemberName = useMemberDisplayName();
  const props = withDefaults(
    defineProps<{
      member: Pick<Member, "id" | "name"> &
        Partial<Pick<Member, "kind" | "hostingMode" | "lastExternalSeenAt">>;
      sessionName?: string;
      runtime?: AgentRuntime;
      appearance?: "default" | "author" | "text";
      marker?: MemberMarkerIcon;
      showSessionTooltip?: boolean;
      showExternalBadge?: boolean;
    }>(),
    {
      appearance: "default",
      sessionName: undefined,
      runtime: undefined,
      marker: undefined,
      showSessionTooltip: true,
      showExternalBadge: true,
    },
  );
  const iconName = computed<MemberMarkerIcon>(
    () => props.marker ?? memberMarkerIcon(props.member, props.runtime),
  );
  const isExternal = computed(
    () => props.member.kind !== "human" && isExternalMember(props.member),
  );
  const tooltipText = computed(() => {
    if (!props.showSessionTooltip || props.member.kind === "human") {
      return undefined;
    }
    const trimmedSessionName = props.sessionName?.trim();
    if (isExternal.value) {
      const head = trimmedSessionName
        ? t("member.externalSessionTooltip", { name: trimmedSessionName })
        : t("member.externalSessionNoName");
      const lastSeen = props.member.lastExternalSeenAt
        ? t("member.externalLastSeen", {
            time: formatCompactDateTime(props.member.lastExternalSeenAt),
          })
        : t("member.externalLastSeenNever");
      return `${head} · ${lastSeen}`;
    }
    return trimmedSessionName
      ? t("member.session", { name: trimmedSessionName })
      : t("member.sessionUnavailable");
  });
</script>

<style scoped>
  .member-external-badge {
    flex: none;
    padding: 0 5px;
    line-height: 1.4;
    font-weight: 500;
  }
</style>
