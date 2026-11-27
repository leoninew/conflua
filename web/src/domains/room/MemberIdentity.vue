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
        {{ memberDisplayName(member, member.id, t("member.you")) }}
      </span>
    </span>
  </AppTooltip>
</template>

<script setup lang="ts">
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import { memberDisplayName } from "@/domains/room/memberDisplayName";
  import type { Member } from "@/services/roomApi";

  defineOptions({ inheritAttrs: false });
  const { t } = useI18n();
  const props = withDefaults(
    defineProps<{
      member: Pick<Member, "id" | "name"> & Partial<Pick<Member, "kind">>;
      sessionName?: string;
      appearance?: "default" | "author" | "text";
      marker?: "at" | "bot";
    }>(),
    { appearance: "default", sessionName: undefined, marker: undefined },
  );
  const iconName = computed(() => props.marker ?? (props.member.kind === "human" ? "at" : "bot"));
  const tooltipText = computed(() =>
    props.member.kind === "human"
      ? undefined
      : props.sessionName?.trim()
        ? t("member.session", { name: props.sessionName.trim() })
        : t("member.sessionUnavailable"),
  );
</script>
