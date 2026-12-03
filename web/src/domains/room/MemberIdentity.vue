<template>
  <AppTooltip :text="tooltipText">
    <span
      class="member-identity"
      :class="{
        'message-identity': appearance === 'author',
        'member-identity-text': appearance === 'text',
      }"
      :tabindex="tooltipText ? 0 : undefined"
      v-bind="$attrs"
    >
      <AppIcon :name="iconName" class="member-marker" />
      <span :class="appearance === 'author' ? 'message-author' : 'member-name'">
        {{ displayMemberName(member, member.id) }}
      </span>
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
  import type { AgentRuntime, Member } from "@/services/roomApi";

  defineOptions({ inheritAttrs: false });
  const { t } = useI18n();
  const displayMemberName = useMemberDisplayName();
  const props = withDefaults(
    defineProps<{
      member: Pick<Member, "id" | "name"> & Partial<Pick<Member, "kind">>;
      sessionName?: string;
      runtime?: AgentRuntime;
      appearance?: "default" | "author" | "text";
      marker?: MemberMarkerIcon;
      showSessionTooltip?: boolean;
    }>(),
    {
      appearance: "default",
      sessionName: undefined,
      runtime: undefined,
      marker: undefined,
      showSessionTooltip: true,
    },
  );
  const iconName = computed<MemberMarkerIcon>(
    () => props.marker ?? memberMarkerIcon(props.member, props.runtime),
  );
  const tooltipText = computed(() =>
    !props.showSessionTooltip || props.member.kind === "human"
      ? undefined
      : props.sessionName?.trim()
        ? t("member.session", { name: props.sessionName.trim() })
        : t("member.sessionUnavailable"),
  );
</script>
