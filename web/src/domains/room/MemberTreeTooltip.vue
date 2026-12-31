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

  import { truncateMemberName } from "@/domains/room/memberDisplayName";
  import { isExternalMember, resolveMemberStatusHint } from "@/domains/room/memberStatusHint";
  import {
    describeMemberModel,
    isModelEligibleMember,
    useSessionModels,
  } from "@/domains/room/useSessionModels";
  import type { AgentRuntime, Member } from "@/services/roomApi";
  import { isAgentRuntime, RUNTIME_REGISTRY } from "@/services/runtimeRegistry";
  import { formatCompactDateTime } from "@/utils/time";

  const props = defineProps<{
    roomId: string;
    channelId?: string;
    readonly?: boolean;
    member: Member;
    runtime?: AgentRuntime;
    sessionName?: string;
    snapshotModel?: string;
    nameMaxLength?: number;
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
  const resolvedRuntime = computed<AgentRuntime | undefined>(() => {
    if (props.runtime) {
      return props.runtime;
    }
    return isAgentRuntime(props.member.activitySource) ? props.member.activitySource : undefined;
  });
  const runtimeText = computed(() =>
    resolvedRuntime.value
      ? t(RUNTIME_REGISTRY[resolvedRuntime.value].labelKey)
      : t("models.unknown"),
  );
  const sessionText = computed(() => props.sessionName?.trim() || t("member.sessionUnavailable"));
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
  const external = computed(() => isExternalMember(props.member));
  const lastExternalSeenText = computed(() =>
    props.member.lastExternalSeenAt
      ? formatCompactDateTime(props.member.lastExternalSeenAt)
      : t("member.externalLastSeenNever"),
  );
  const statusHint = computed(() =>
    props.readonly ? undefined : resolveMemberStatusHint(props.member, t),
  );
  const fields = computed(() => [
    ...(external.value
      ? [
          { label: t("details.hostingMode"), value: t("member.hostingMode.external") },
          { label: t("details.lastExternalSeenAt"), value: lastExternalSeenText.value },
        ]
      : []),
    { label: t("setup.agentRuntime"), value: runtimeText.value },
    {
      label: t("details.codex"),
      value: truncateMemberName(sessionText.value, props.nameMaxLength),
    },
    {
      label: t("models.label"),
      value:
        summary.value.model.value ??
        props.snapshotModel ??
        (loading.value ? t("common.loading") : t("models.unknown")),
    },
    { label: t("models.reasoningEffort"), value: effortText.value },
    ...(statusHint.value ? [{ label: t("details.statusHint"), value: statusHint.value }] : []),
  ]);
  const description = computed(() =>
    fields.value.map(({ label, value }) => `${label}: ${value}`).join(". "),
  );
</script>

<style scoped>
  .member-tree-tooltip-layer {
    position: relative;
    z-index: 60;
  }

  :global(.member-tree-tooltip) {
    pointer-events: none;
    min-width: min(220px, calc(100vw - 24px));
    max-width: min(320px, calc(100vw - 24px));
    padding: 10px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-md);
    background: hsl(var(--popover));
    color: hsl(var(--popover-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    overflow-wrap: anywhere;
    box-shadow: var(--shadow-md);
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
