<template>
  <div class="agent-install-panel">
    <div v-if="unsatisfiedPrerequisites.length > 0" class="agent-install-prereqs" role="note">
      <div
        v-for="prereq in unsatisfiedPrerequisites"
        :key="prereq.id"
        class="agent-install-prereq-row"
      >
        <CircleAlert
          :size="15"
          :stroke-width="1.7"
          class="agent-install-prereq-icon"
          aria-hidden="true"
        />
        <div class="agent-install-prereq-body">
          <span class="agent-install-prereq-text">{{ prerequisiteMessage(prereq) }}</span>
          <a
            v-if="prereq.docsUrl"
            :href="prereq.docsUrl"
            target="_blank"
            rel="noopener noreferrer"
            class="agent-install-link"
          >
            <span>{{ t("settings.agentSetup.viewPrerequisiteDocs") }}</span>
            <ExternalLink :size="12" :stroke-width="1.7" aria-hidden="true" />
          </a>
        </div>
      </div>
    </div>

    <div class="agent-install-section">
      <div class="agent-install-section-header">
        <div class="agent-install-section-heading">
          <span class="agent-install-section-title">
            {{ t("settings.agentSetup.recommendedTitle", { platform: platformLabel }) }}
          </span>
          <span v-if="!item.guide.recommended.requiresNode" class="status-badge" data-tone="info">
            {{ t("settings.agentSetup.noNodeRequired") }}
          </span>
        </div>
        <a
          v-if="item.guide.docsUrl"
          :href="item.guide.docsUrl"
          target="_blank"
          rel="noopener noreferrer"
          class="agent-install-link"
        >
          <span>{{ t("settings.agentSetup.officialDocs") }}</span>
          <ExternalLink :size="12" :stroke-width="1.7" aria-hidden="true" />
        </a>
      </div>

      <div class="agent-install-cmd-box">
        <code class="agent-install-cmd-code">{{ item.guide.recommended.command }}</code>
        <AppButton
          variant="plain"
          class="agent-install-inline-btn"
          :aria-label="t('settings.agentSetup.copyCommand')"
          @click="copyCommand(item.guide.recommended.command)"
        >
          <template #icon>
            <Check
              v-if="copiedValue === item.guide.recommended.command"
              :size="13"
              :stroke-width="1.8"
              aria-hidden="true"
            />
            <Copy v-else :size="13" :stroke-width="1.7" aria-hidden="true" />
          </template>
          {{
            copiedValue === item.guide.recommended.command
              ? t("remoteAccess.copied")
              : t("settings.agentSetup.copy")
          }}
        </AppButton>
      </div>

      <div class="agent-install-action-bar">
        <template v-if="canInstall">
          <AppButton
            v-if="!jobRunning"
            :variant="item.status === 'installed' ? 'secondary' : 'primary'"
            :disabled="disabled || startingInstall"
            :loading="startingInstall"
            :loading-label="t('settings.agentSetup.startingInstall')"
            @click="emit('requestInstall')"
          >
            <template #icon>
              <Download :size="14" :stroke-width="1.7" aria-hidden="true" />
            </template>
            {{
              item.status === "installed"
                ? t("settings.agentSetup.reinstallAction")
                : t("settings.agentSetup.oneClickInstall")
            }}
          </AppButton>
        </template>
        <p v-else class="agent-install-readonly-hint">
          {{ t("settings.agentSetup.localOnlyInstallHint") }}
        </p>
      </div>
    </div>

    <div v-if="job" class="agent-install-job">
      <div class="agent-install-job-header">
        <div class="agent-install-job-badges">
          <span class="status-badge agent-install-job-badge" :data-tone="jobTone">
            <AppSpinner v-if="jobRunning" />
            <span>{{ jobStatusLabel }}</span>
          </span>
          <span v-if="job.usingProxy" class="status-badge">
            {{ t("settings.agentSetup.usingProxyTag") }}
          </span>
        </div>

        <div class="agent-install-job-actions">
          <AppButton
            v-if="jobRunning && canInstall"
            variant="warning"
            class="agent-install-compact-btn"
            :loading="cancellingInstall"
            :loading-label="t('settings.agentSetup.cancellingInstall')"
            @click="emit('cancelInstall')"
          >
            {{ t("common.cancel") }}
          </AppButton>
          <AppButton
            v-else-if="(job.status === 'failed' || job.status === 'cancelled') && canInstall"
            variant="secondary"
            class="agent-install-compact-btn"
            :disabled="disabled || startingInstall"
            @click="emit('requestInstall')"
          >
            {{ t("common.retry") }}
          </AppButton>
          <AppButton
            v-if="logs.length > 0"
            variant="plain"
            class="agent-install-inline-btn"
            @click="copyLogs"
          >
            <template #icon>
              <Check v-if="copiedLogs" :size="13" :stroke-width="1.8" aria-hidden="true" />
              <Copy v-else :size="13" :stroke-width="1.7" aria-hidden="true" />
            </template>
            {{ copiedLogs ? t("remoteAccess.copied") : t("settings.agentSetup.copyLogs") }}
          </AppButton>
          <button
            type="button"
            class="agent-install-text-toggle"
            :aria-expanded="logsExpanded"
            @click="logsExpanded = !logsExpanded"
          >
            <span>
              {{
                logsExpanded ? t("settings.agentSetup.hideLogs") : t("settings.agentSetup.showLogs")
              }}
            </span>
            <ChevronDown
              :size="13"
              :stroke-width="1.7"
              class="agent-install-chevron"
              :class="{ expanded: logsExpanded }"
              aria-hidden="true"
            />
          </button>
        </div>
      </div>

      <p
        v-if="jobOutcomeText"
        class="agent-install-job-summary"
        :class="{ 'is-error': job.status === 'failed' }"
      >
        {{ jobOutcomeText }}
      </p>

      <div
        v-if="job.status === 'succeeded' && item.status === 'installed'"
        class="agent-install-post-hint"
      >
        <span>{{ t("settings.agentSetup.postInstallLoginHint") }}</span>
        <AppButton
          variant="plain"
          class="agent-install-inline-btn"
          :disabled="disabled"
          @click="emit('refreshModels')"
        >
          {{ t("setup.refreshModels") }}
        </AppButton>
      </div>

      <div v-if="logsExpanded" class="agent-install-log-wrap">
        <p v-if="job.logsTruncated" class="agent-install-log-truncated">
          {{ t("settings.agentSetup.logsTruncatedHint") }}
        </p>
        <pre ref="logBox" class="agent-install-log-box" role="log" aria-live="off">{{
          logsText || t("settings.agentSetup.logsWaiting")
        }}</pre>
      </div>
    </div>

    <div class="agent-install-section agent-install-login">
      <div class="agent-install-section-header">
        <span class="agent-install-section-title">{{ t("settings.agentSetup.loginTitle") }}</span>
        <AppButton
          v-if="item.status === 'installed' && canOpenLoginTerminal"
          variant="secondary"
          class="agent-install-compact-btn"
          :disabled="disabled || jobRunning || openingLoginTerminal"
          :loading="openingLoginTerminal"
          :loading-label="t('settings.agentSetup.openingLoginTerminal')"
          @click="emit('openLoginTerminal')"
        >
          <template #icon>
            <Terminal :size="13" :stroke-width="1.7" aria-hidden="true" />
          </template>
          {{ t("settings.agentSetup.openLoginTerminal") }}
        </AppButton>
      </div>

      <div class="agent-install-login-commands">
        <div class="agent-install-cmd-box">
          <span class="agent-install-cmd-tag">{{
            t("settings.agentSetup.loginCommandLabel")
          }}</span>
          <code class="agent-install-cmd-code">{{ item.guide.loginCommand }}</code>
          <AppButton
            variant="plain"
            class="agent-install-inline-btn"
            :aria-label="t('settings.agentSetup.copyLoginCommand')"
            @click="copyCommand(item.guide.loginCommand)"
          >
            <template #icon>
              <Check
                v-if="copiedValue === item.guide.loginCommand"
                :size="13"
                :stroke-width="1.8"
                aria-hidden="true"
              />
              <Copy v-else :size="13" :stroke-width="1.7" aria-hidden="true" />
            </template>
            {{
              copiedValue === item.guide.loginCommand
                ? t("remoteAccess.copied")
                : t("settings.agentSetup.copy")
            }}
          </AppButton>
        </div>

        <div v-if="item.guide.verifyCommand" class="agent-install-cmd-box">
          <span class="agent-install-cmd-tag">{{
            t("settings.agentSetup.verifyCommandLabel")
          }}</span>
          <code class="agent-install-cmd-code">{{ item.guide.verifyCommand }}</code>
          <AppButton
            variant="plain"
            class="agent-install-inline-btn"
            :aria-label="t('settings.agentSetup.copyVerifyCommand')"
            @click="copyCommand(item.guide.verifyCommand)"
          >
            <template #icon>
              <Check
                v-if="copiedValue === item.guide.verifyCommand"
                :size="13"
                :stroke-width="1.8"
                aria-hidden="true"
              />
              <Copy v-else :size="13" :stroke-width="1.7" aria-hidden="true" />
            </template>
            {{
              copiedValue === item.guide.verifyCommand
                ? t("remoteAccess.copied")
                : t("settings.agentSetup.copy")
            }}
          </AppButton>
        </div>
      </div>

      <p class="agent-install-login-hint">
        {{
          item.status === "installed" && !canOpenLoginTerminal
            ? t("settings.agentSetup.loginRemoteHint")
            : t("settings.agentSetup.loginAfterHint")
        }}
      </p>
    </div>

    <div v-if="item.guide.alternatives.length > 0" class="agent-install-alternatives">
      <button
        type="button"
        class="agent-install-text-toggle"
        :aria-expanded="alternativesExpanded"
        @click="alternativesExpanded = !alternativesExpanded"
      >
        <span>{{ t("settings.agentSetup.alternativeMethods") }}</span>
        <ChevronDown
          :size="13"
          :stroke-width="1.7"
          class="agent-install-chevron"
          :class="{ expanded: alternativesExpanded }"
          aria-hidden="true"
        />
      </button>

      <div v-if="alternativesExpanded" class="agent-install-alt-list">
        <div v-for="alt in item.guide.alternatives" :key="alt.id" class="agent-install-cmd-box">
          <span class="agent-install-cmd-tag">
            {{ alternativeLabel(alt.id) }}
            <template v-if="alt.requiresNode">
              · {{ t("settings.agentSetup.requiresNodeTag") }}
            </template>
          </span>
          <code class="agent-install-cmd-code">{{ alt.command }}</code>
          <AppButton
            variant="plain"
            class="agent-install-inline-btn"
            :aria-label="t('settings.agentSetup.copyCommand')"
            @click="copyCommand(alt.command)"
          >
            <template #icon>
              <Check
                v-if="copiedValue === alt.command"
                :size="13"
                :stroke-width="1.8"
                aria-hidden="true"
              />
              <Copy v-else :size="13" :stroke-width="1.7" aria-hidden="true" />
            </template>
            {{
              copiedValue === alt.command ? t("remoteAccess.copied") : t("settings.agentSetup.copy")
            }}
          </AppButton>
        </div>
      </div>
    </div>

    <p v-if="actionError" class="field-error agent-install-action-error" role="alert">
      {{ translateMessage(actionError) }}
    </p>
  </div>
</template>

<script setup lang="ts">
  import {
    Check,
    ChevronDown,
    CircleAlert,
    Copy,
    Download,
    ExternalLink,
    Terminal,
  } from "@lucide/vue";
  import { computed, nextTick, ref, useTemplateRef, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import { useTimedCopy } from "@/domains/settings/useSettingsCardHelpers";
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";
  import en from "@/i18n/en";
  import type {
    AgentSetupItem,
    AgentSetupPlatform,
    AgentSetupPrerequisite,
  } from "@/services/agentSetupApi";
  import { useToastsStore } from "@/stores/toasts";

  const props = defineProps<{
    agentName: string;
    platform: AgentSetupPlatform | null;
    item: AgentSetupItem;
    logs: readonly string[];
    canInstall: boolean;
    canOpenLoginTerminal: boolean;
    startingInstall: boolean;
    cancellingInstall: boolean;
    openingLoginTerminal: boolean;
    actionError: MessageDescriptor | null;
    disabled: boolean;
  }>();

  const emit = defineEmits<{
    requestInstall: [];
    cancelInstall: [];
    openLoginTerminal: [];
    refreshModels: [];
  }>();

  const { t } = useI18n();
  const toasts = useToastsStore();
  const { copiedValue, copy } = useTimedCopy();
  const { copiedValue: copiedLogsToken, copy: copyLogsRaw } = useTimedCopy();
  const logBox = useTemplateRef<HTMLElement>("logBox");

  const logsExpanded = ref(true);
  const alternativesExpanded = ref(false);

  const job = computed(() => props.item.installJob);
  const jobRunning = computed(() => job.value?.status === "running");
  const logsText = computed(() => props.logs.join("\n"));
  const copiedLogs = computed(() => Boolean(copiedLogsToken.value));

  const unsatisfiedPrerequisites = computed(() =>
    props.item.prerequisites.filter((entry) => !entry.satisfied),
  );

  const platformLabel = computed(() => {
    if (props.platform === "windows") {
      return "Windows";
    }
    if (props.platform === "macos") {
      return "macOS";
    }
    if (props.platform === "linux") {
      return "Linux";
    }
    return t("settings.agentSetup.platformCurrent");
  });

  const jobTone = computed<"info" | "success" | "danger" | "warning">(() => {
    switch (job.value?.status) {
      case "succeeded":
        return "success";
      case "failed":
        return "danger";
      case "cancelled":
        return "warning";
      default:
        return "info";
    }
  });

  const jobStatusLabel = computed(() => {
    switch (job.value?.status) {
      case "running":
        return t("settings.agentSetup.jobRunning");
      case "succeeded":
        return t("settings.agentSetup.jobSucceeded");
      case "failed":
        return t("settings.agentSetup.jobFailed");
      case "cancelled":
        return t("settings.agentSetup.jobCancelled");
      default:
        return "";
    }
  });

  const jobOutcomeText = computed(() => {
    const current = job.value;
    if (!current || current.status === "running") {
      return "";
    }
    if (current.status === "succeeded") {
      if (props.item.status === "installed") {
        return t(
          current.pluginSyncTriggered
            ? "settings.agentSetup.jobSucceededDetectedWithPluginSync"
            : "settings.agentSetup.jobSucceededDetected",
          { name: props.agentName },
        );
      }
      return t("settings.agentSetup.jobSucceededNotDetected", { name: props.agentName });
    }
    if (current.status === "cancelled") {
      return t("settings.agentSetup.jobCancelledHint");
    }
    const parts: string[] = [];
    if (current.errorCode && Object.hasOwn(en.errors, current.errorCode)) {
      parts.push(t(`errors.${current.errorCode}`));
    } else if (current.errorMessage) {
      parts.push(current.errorMessage);
    } else {
      parts.push(t("settings.agentSetup.jobFailedFallback"));
    }
    if (current.exitCode !== null) {
      parts.push(t("settings.agentSetup.jobExitCode", { code: current.exitCode }));
    }
    return parts.join(" ");
  });

  function prerequisiteMessage(prereq: AgentSetupPrerequisite): string {
    if (prereq.id === "git-bash") {
      return t("settings.agentSetup.prereqGitBash");
    }
    return t("settings.agentSetup.prereqGeneric", { id: prereq.id });
  }

  function alternativeLabel(id: string): string {
    if (id === "npm") {
      return "npm";
    }
    if (id === "brew" || id === "homebrew") {
      return "Homebrew";
    }
    if (id === "winget") {
      return "WinGet";
    }
    return id;
  }

  async function copyCommand(command: string): Promise<void> {
    try {
      await copy(command);
    } catch {
      toasts.error({ key: "settings.agentSetup.copyFailed" });
    }
  }

  async function copyLogs(): Promise<void> {
    if (!logsText.value) {
      return;
    }
    try {
      await copyLogsRaw(logsText.value);
    } catch {
      toasts.error({ key: "settings.agentSetup.copyFailed" });
    }
  }

  watch(
    () => job.value?.jobId,
    (nextJobId, prevJobId) => {
      if (nextJobId && nextJobId !== prevJobId) {
        logsExpanded.value = true;
      }
    },
  );

  watch(
    () => props.logs.length,
    async () => {
      if (!logsExpanded.value) {
        return;
      }
      await nextTick();
      const element = logBox.value;
      if (!element) {
        return;
      }
      const nearBottom = element.scrollHeight - element.scrollTop - element.clientHeight < 64;
      if (nearBottom || jobRunning.value) {
        element.scrollTop = element.scrollHeight;
      }
    },
  );
</script>

<style scoped>
  .agent-install-panel {
    display: grid;
    gap: 12px;
    padding: 12px 14px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius);
    background: hsl(var(--muted) / 0.35);
    min-width: 0;
  }

  .agent-install-prereqs {
    display: grid;
    gap: 8px;
    padding: 8px 10px;
    border: 1px solid hsl(var(--warning) / 0.35);
    border-radius: var(--radius-sm);
    background: hsl(var(--warning) / 0.08);
    color: hsl(var(--warning));
  }

  .agent-install-prereq-row {
    display: flex;
    align-items: flex-start;
    gap: 8px;
  }

  .agent-install-prereq-icon {
    flex-shrink: 0;
    margin-top: 2px;
  }

  .agent-install-prereq-body {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 10px;
    min-width: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }

  .agent-install-section {
    display: grid;
    gap: 8px;
    min-width: 0;
  }

  .agent-install-section-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 6px 12px;
  }

  .agent-install-section-heading {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px 8px;
  }

  .agent-install-section-title {
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
  }

  .agent-install-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: hsl(var(--primary));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    text-decoration: none;
  }

  .agent-install-link:hover {
    text-decoration: underline;
  }

  .agent-install-cmd-box {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 7px 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--card));
  }

  .agent-install-cmd-tag {
    flex: none;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }

  .agent-install-cmd-code {
    flex: 1 1 auto;
    min-width: 0;
    color: hsl(var(--foreground));
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    overflow-wrap: anywhere;
    user-select: all;
  }

  .agent-install-inline-btn {
    flex: none;
    padding: 2px 6px;
    border-radius: var(--radius-xs);
    color: hsl(var(--primary));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    gap: 4px;
  }

  .agent-install-inline-btn:hover:not(:disabled) {
    background: hsl(var(--primary) / 0.1);
  }

  .agent-install-action-bar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .agent-install-readonly-hint {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }

  .agent-install-job {
    display: grid;
    gap: 8px;
    padding-top: 10px;
    border-top: 1px solid hsl(var(--border));
    min-width: 0;
  }

  .agent-install-job-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
  }

  .agent-install-job-badges,
  .agent-install-job-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .agent-install-job-badge {
    gap: 5px;
  }

  .agent-install-compact-btn {
    min-height: 28px;
    padding: 4px 10px;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .agent-install-job-summary {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }

  .agent-install-job-summary.is-error {
    color: hsl(var(--destructive));
  }

  .agent-install-post-hint {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px 10px;
    color: hsl(var(--success));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }

  .agent-install-log-wrap {
    display: grid;
    gap: 4px;
    min-width: 0;
  }

  .agent-install-log-truncated {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }

  .agent-install-log-box {
    margin: 0;
    padding: 10px 12px;
    max-height: 220px;
    overflow: auto;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background));
    color: hsl(var(--foreground));
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    white-space: pre-wrap;
    word-break: break-word;
  }

  .agent-install-login {
    padding-top: 10px;
    border-top: 1px solid hsl(var(--border));
  }

  .agent-install-login-commands {
    display: grid;
    gap: 6px;
  }

  .agent-install-login-hint {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }

  .agent-install-alternatives {
    display: grid;
    gap: 8px;
    padding-top: 8px;
    border-top: 1px solid hsl(var(--border));
  }

  .agent-install-alt-list {
    display: grid;
    gap: 6px;
  }

  .agent-install-text-toggle {
    display: inline-flex;
    align-items: center;
    justify-self: start;
    gap: 4px;
    padding: 2px 4px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    cursor: pointer;
  }

  .agent-install-text-toggle:hover {
    color: hsl(var(--foreground));
  }

  .agent-install-text-toggle:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
  }

  .agent-install-chevron {
    transition: transform 150ms ease;
  }

  .agent-install-chevron.expanded {
    transform: rotate(180deg);
  }

  .agent-install-action-error {
    margin: 0;
  }

  @media (max-width: 480px) {
    .agent-install-cmd-box {
      flex-wrap: wrap;
    }
  }
</style>
