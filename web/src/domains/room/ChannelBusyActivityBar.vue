<template>
  <div
    v-if="busyAgents.length > 0"
    class="channel-busy-activity-bar"
    data-testid="channel-busy-activity-bar"
    role="status"
    aria-live="polite"
    :aria-label="t('timeline.busyActivityLabel')"
  >
    <template v-for="entry in busyAgentEntries" :key="entry.member.id">
      <button
        v-if="entry.canInspect"
        type="button"
        class="busy-activity-chip is-interactive"
        :data-testid="`busy-agent-${entry.member.id}`"
        :aria-label="t('timeline.busyAgentOpenActivity', { name: entry.name })"
        @click="emit('openActivity', entry.member)"
      >
        <span class="busy-activity-dot" aria-hidden="true" />
        <AppIcon v-if="entry.runtime" :name="entry.runtime" class="busy-activity-runtime" />
        <span class="busy-activity-name">{{ entry.name }}</span>
        <span class="busy-activity-text">{{ entry.activityText }}</span>
      </button>
      <div v-else class="busy-activity-chip" :data-testid="`busy-agent-${entry.member.id}`">
        <span class="busy-activity-dot" aria-hidden="true" />
        <AppIcon v-if="entry.runtime" :name="entry.runtime" class="busy-activity-runtime" />
        <span class="busy-activity-name">{{ entry.name }}</span>
        <span class="busy-activity-text">{{ entry.activityText }}</span>
      </div>
    </template>
  </div>
</template>

<script setup lang="ts">
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import { useMemberDisplayName } from "@/domains/room/memberDisplayName";
  import { isExternalMember } from "@/domains/room/memberStatusHint";
  import { canOpenMemberActivity } from "@/services/memberTerminal";
  import type { AgentRuntime, Member, Session } from "@/services/roomApi";
  import { isAgentRuntime } from "@/services/runtimeRegistry";

  const props = defineProps<{
    members: readonly Member[];
    sessions: readonly Session[];
  }>();

  const emit = defineEmits<{
    openActivity: [member: Member];
  }>();

  const { t } = useI18n();
  const displayMemberName = useMemberDisplayName();

  const sessionsById = computed(() => {
    const map = new Map<string, Session>();
    for (const session of props.sessions) {
      map.set(session.id, session);
    }
    return map;
  });

  const busyAgents = computed(() =>
    props.members.filter(
      (member) => member.kind === "agent" && !member.deletedAt && member.presence === "busy",
    ),
  );

  function resolveRuntime(member: Member): AgentRuntime | undefined {
    const session = member.sessionId ? sessionsById.value.get(member.sessionId) : undefined;
    if (isAgentRuntime(session?.runtime)) {
      return session.runtime;
    }
    if (isAgentRuntime(member.activitySource)) {
      return member.activitySource;
    }
    return undefined;
  }

  const busyAgentEntries = computed(() =>
    busyAgents.value.map((member) => ({
      member,
      name: displayMemberName(member, member.id),
      runtime: resolveRuntime(member),
      activityText: member.activity?.trim() || t("direct.streaming"),
      canInspect: !isExternalMember(member) && canOpenMemberActivity(member),
    })),
  );
</script>

<style scoped>
  .channel-busy-activity-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin: 4px 20px 10px;
  }
  .busy-activity-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    padding: 4px 10px;
    border: 1px solid hsl(var(--border));
    border-radius: 999px;
    background: hsl(var(--muted) / 0.45);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .busy-activity-chip.is-interactive {
    cursor: pointer;
    transition:
      border-color 140ms ease,
      color 140ms ease,
      background-color 140ms ease;
  }
  .busy-activity-chip.is-interactive:hover,
  .busy-activity-chip.is-interactive:focus-visible {
    border-color: hsl(var(--primary) / 0.45);
    background: hsl(var(--primary) / 0.08);
    color: hsl(var(--foreground));
  }
  .busy-activity-dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 999px;
    background: hsl(var(--primary));
    animation: busy-pulse 1.6s ease-in-out infinite;
  }
  .busy-activity-runtime {
    flex: none;
    width: 13px;
    height: 13px;
    color: hsl(var(--primary));
  }
  .busy-activity-name {
    flex: none;
    font-weight: 500;
    color: hsl(var(--foreground));
    white-space: nowrap;
  }
  .busy-activity-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  @keyframes busy-pulse {
    0%,
    100% {
      opacity: 1;
      transform: scale(1);
    }
    50% {
      opacity: 0.45;
      transform: scale(0.85);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .busy-activity-dot {
      animation: none;
    }
    .busy-activity-chip.is-interactive {
      transition: none;
    }
  }
</style>
