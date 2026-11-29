<template>
  <TooltipPortal>
    <div class="member-tree-tooltip-layer">
      <TooltipContent
        class="member-tree-tooltip"
        side="right"
        :side-offset="8"
        :collision-padding="12"
        hide-when-detached
        :aria-label="description"
      >
        <p class="member-tree-tooltip-name">{{ name }}</p>
        <dl class="member-tree-tooltip-fields">
          <template v-for="field in fields" :key="field.label">
            <dt>{{ field.label }}</dt>
            <dd>{{ field.value }}</dd>
          </template>
        </dl>
      </TooltipContent>
    </div>
  </TooltipPortal>
</template>

<script setup lang="ts">
  import { TooltipContent, TooltipPortal } from "reka-ui";
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import {
    describeMemberModel,
    isModelEligibleMember,
    useSessionModels,
  } from "@/domains/room/useSessionModels";
  import type { Member } from "@/services/roomApi";

  const props = defineProps<{
    roomId: string;
    channelId?: string;
    member: Member;
    snapshotModel?: string;
  }>();
  const { t, te } = useI18n();
  const modelMember = computed(() =>
    isModelEligibleMember(props.member) ? props.member : undefined,
  );
  const { catalog, loading } = useSessionModels(
    () => props.roomId,
    () => props.channelId ?? "",
    () => modelMember.value,
    { notifyOnReadError: false },
  );
  const name = computed(() => {
    const characters = Array.from(props.member.name);
    return characters.length > 60 ? `${characters.slice(0, 60).join("")}…` : props.member.name;
  });
  const summary = computed(() =>
    describeMemberModel({
      eligible: Boolean(modelMember.value),
      loading: loading.value,
      catalog: catalog.value,
    }),
  );
  const effortText = computed(() => {
    const effort = summary.value.reasoningEffort;
    if (effort.value) {
      const key = `models.efforts.${effort.value}`;
      return te(key) ? t(key) : effort.value;
    }
    if (effort.state === "none") {
      return t("models.efforts.none");
    }
    return effort.state === "loading" ? t("common.loading") : t("models.unknown");
  });
  const fields = computed(() => [
    {
      label: t("models.label"),
      value:
        summary.value.model.value ??
        props.snapshotModel ??
        (loading.value ? t("common.loading") : t("models.unknown")),
    },
    { label: t("models.reasoningEffort"), value: effortText.value },
  ]);
  const description = computed(() =>
    [name.value, ...fields.value.map(({ label, value }) => `${label}: ${value}`)].join(". "),
  );
</script>

<style scoped>
  .member-tree-tooltip-layer {
    position: relative;
    z-index: 60;
  }

  :global(.member-tree-tooltip) {
    min-width: min(220px, calc(100vw - 24px));
    max-width: min(320px, calc(100vw - 24px));
    padding: 10px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: 8px;
    background: hsl(var(--popover));
    color: hsl(var(--popover-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    overflow-wrap: anywhere;
    box-shadow: 0 4px 16px hsl(222 30% 10% / 0.12);
  }

  .member-tree-tooltip-name {
    margin: 0 0 8px;
    font-weight: 600;
  }

  .member-tree-tooltip-fields {
    display: grid;
    grid-template-columns: minmax(0, auto) minmax(0, 1fr);
    gap: 4px 12px;
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .member-tree-tooltip-fields dt {
    color: hsl(var(--muted-foreground));
  }

  .member-tree-tooltip-fields dd {
    margin: 0;
  }
</style>
