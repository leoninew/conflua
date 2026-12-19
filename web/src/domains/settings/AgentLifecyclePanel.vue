<template>
  <div class="agent-lifecycle-panel">
    <!-- Running stage in-place -->
    <template v-if="panelStage === 'running' && job">
      <div class="agent-lifecycle-status-header">
        <div class="agent-lifecycle-status-badges">
          <span class="status-badge agent-lifecycle-status-badge" data-tone="info">
            <AppSpinner />
            <span>
              {{
                activeAction === "update"
                  ? t("settings.agentSetup.jobUpdating")
                  : t("settings.agentSetup.jobRunning")
              }}
            </span>
          </span>
          <span v-if="job.usingProxy" class="status-badge">
            {{ t("settings.agentSetup.usingProxyTag") }}
          </span>
        </div>

        <button
          v-if="logs.length > 0"
          type="button"
          class="remote-text-link agent-lifecycle-copy-btn"
          @click="copyLogs"
        >
          <Check v-if="copiedLogs" :size="13" :stroke-width="1.8" aria-hidden="true" />
          <Copy v-else :size="13" :stroke-width="1.7" aria-hidden="true" />
          <span>
            {{ copiedLogs ? t("remoteAccess.copied") : t("settings.agentSetup.copyLogs") }}
          </span>
        </button>
      </div>

      <div class="agent-lifecycle-log-wrap">
        <p v-if="job.logsTruncated" class="agent-lifecycle-caption">
          {{ t("settings.agentSetup.logsTruncatedHint") }}
        </p>
        <pre ref="logBox" class="agent-lifecycle-log-box" role="log" aria-live="off">{{
          logsText || t("settings.agentSetup.logsWaiting")
        }}</pre>
      </div>

      <div v-if="canInstall" class="agent-lifecycle-actions">
        <button
          type="button"
          class="agent-lifecycle-action-link is-danger"
          :disabled="cancellingInstall"
          @click="emit('cancelInstall')"
        >
          <AppSpinner v-if="cancellingInstall" />
          <span>
            {{
              cancellingInstall
                ? t("settings.agentSetup.cancellingInstall")
                : activeAction === "update"
                  ? t("settings.agentSetup.cancelUpdateAction")
                  : t("settings.agentSetup.cancelInstallAction")
            }}
          </span>
        </button>
      </div>
    </template>

    <!-- Result stage in-place -->
    <template v-else-if="panelStage === 'result' && job">
      <div class="agent-lifecycle-result-summary">
        <div class="agent-lifecycle-status-badges">
          <span
            class="status-badge"
            :data-tone="
              job.status === 'succeeded'
                ? 'success'
                : job.status === 'failed'
                  ? 'danger'
                  : 'warning'
            "
          >
            {{ resultStatusLabel }}
          </span>
          <span v-if="job.usingProxy" class="status-badge">
            {{ t("settings.agentSetup.usingProxyTag") }}
          </span>
          <span
            v-if="job.status === 'succeeded' && formattedVersion"
            class="agent-lifecycle-result-version"
          >
            {{ formattedVersion }}
          </span>
        </div>

        <p class="agent-lifecycle-result-text">
          <span>{{ resultOutcomeText }}</span>
          <button
            v-if="showResultRetryLink"
            type="button"
            class="agent-lifecycle-inline-link"
            @click="emit('dismissResult')"
          >
            {{ t("common.retry") }}
          </button>
        </p>

        <p
          v-if="job.status === 'succeeded' && item.status === 'installed' && item.resolvedPath"
          class="agent-lifecycle-result-path"
          :title="item.resolvedPath"
        >
          {{ t("settings.agentSetup.resolvedPathLabel", { path: item.resolvedPath }) }}
        </p>
      </div>

      <div
        v-if="job.status === 'succeeded' && item.status === 'installed'"
        class="agent-lifecycle-actions"
      >
        <button
          type="button"
          class="agent-lifecycle-action-link"
          @click="emit('navigateTab', 'login')"
        >
          {{ t("settings.agentSetup.goToLoginAction") }}
        </button>
        <button
          type="button"
          class="agent-lifecycle-action-link is-muted"
          @click="emit('navigateTab', 'config')"
        >
          {{ t("settings.agentSetup.goToConfigAction") }}
        </button>
      </div>

      <div class="agent-lifecycle-block agent-lifecycle-divider">
        <div class="setup-field-heading">
          <button
            type="button"
            class="agent-lifecycle-collapse-btn"
            :aria-expanded="resultLogsExpanded"
            @click="resultLogsExpanded = !resultLogsExpanded"
          >
            <span>
              {{
                resultLogsExpanded
                  ? t("settings.agentSetup.hideLogs")
                  : t("settings.agentSetup.showLogs")
              }}
            </span>
            <ChevronDown
              :size="14"
              :stroke-width="1.7"
              class="agent-lifecycle-chevron"
              :class="{ expanded: resultLogsExpanded }"
              aria-hidden="true"
            />
          </button>

          <button
            v-if="resultLogsExpanded && logs.length > 0"
            type="button"
            class="remote-text-link agent-lifecycle-copy-btn"
            @click="copyLogs"
          >
            <Check v-if="copiedLogs" :size="13" :stroke-width="1.8" aria-hidden="true" />
            <Copy v-else :size="13" :stroke-width="1.7" aria-hidden="true" />
            <span>
              {{ copiedLogs ? t("remoteAccess.copied") : t("settings.agentSetup.copyLogs") }}
            </span>
          </button>
        </div>

        <div v-if="resultLogsExpanded" class="agent-lifecycle-log-wrap">
          <p v-if="job.logsTruncated" class="agent-lifecycle-caption">
            {{ t("settings.agentSetup.logsTruncatedHint") }}
          </p>
          <pre class="agent-lifecycle-log-box" role="log" aria-live="off">{{
            logsText || t("settings.agentSetup.logsWaiting")
          }}</pre>
        </div>
      </div>
    </template>

    <!-- Tab: Install (Official one-click / Manual) -->
    <template v-else-if="mode === 'install'">
      <div v-if="unsatisfiedPrerequisites.length > 0" class="agent-lifecycle-prereqs" role="note">
        <div
          v-for="prereq in unsatisfiedPrerequisites"
          :key="prereq.id"
          class="agent-lifecycle-prereq-row"
        >
          <CircleAlert
            :size="15"
            :stroke-width="1.7"
            class="agent-lifecycle-prereq-icon"
            aria-hidden="true"
          />
          <div class="agent-lifecycle-prereq-body">
            <span>{{ prerequisiteMessage(prereq) }}</span>
            <a
              v-if="prereq.docsUrl"
              :href="prereq.docsUrl"
              target="_blank"
              rel="noopener noreferrer"
              class="agent-lifecycle-link"
            >
              <span>{{ t("settings.agentSetup.viewPrerequisiteDocs") }}</span>
              <ExternalLink :size="13" :stroke-width="1.7" aria-hidden="true" />
            </a>
          </div>
        </div>
      </div>

      <div
        v-if="canInstall"
        class="segmented-options agent-lifecycle-subtabs"
        role="radiogroup"
        :aria-label="t('settings.agentSetup.installMethodLabel')"
      >
        <button
          type="button"
          role="radio"
          class="segmented-option"
          :aria-checked="installMode === 'auto'"
          :data-state="installMode === 'auto' ? 'checked' : 'unchecked'"
          @click="installMode = 'auto'"
        >
          {{ t("settings.agentSetup.installModeAuto") }}
        </button>
        <button
          type="button"
          role="radio"
          class="segmented-option"
          :aria-checked="installMode === 'manual'"
          :data-state="installMode === 'manual' ? 'checked' : 'unchecked'"
          @click="installMode = 'manual'"
        >
          {{ t("settings.agentSetup.installModeManual") }}
        </button>
      </div>

      <!-- Install: Official one-click -->
      <template v-if="canInstall && installMode === 'auto'">
        <p class="agent-lifecycle-intro">
          {{ t("settings.agentSetup.installIntro", { name: agentName }) }}
        </p>

        <dl class="agent-lifecycle-meta">
          <div class="agent-lifecycle-meta-row">
            <dt>{{ t("settings.agentSetup.sourceDomainLabel") }}</dt>
            <dd>{{ item.guide.recommended.sourceDomain }}</dd>
          </div>
          <div class="agent-lifecycle-meta-row">
            <dt>{{ t("settings.agentSetup.targetDirLabel") }}</dt>
            <dd>{{ item.guide.recommended.targetDir }}</dd>
          </div>
        </dl>

        <div class="setup-field">
          <span class="agent-lifecycle-field-label">
            {{ t("settings.agentSetup.installCommandLabel") }}
          </span>
          <pre
            class="agent-lifecycle-cmd-pre"
          ><code>{{ item.guide.recommended.command }}</code></pre>
        </div>

        <div class="agent-lifecycle-actions">
          <button
            type="button"
            class="agent-lifecycle-action-link"
            :disabled="controlsDisabled || startingInstall || jobRunning"
            @click="handleStart('install')"
          >
            <AppSpinner v-if="startingInstall" />
            <span>
              {{
                startingInstall
                  ? t("settings.agentSetup.startingInstall")
                  : t("settings.agentSetup.confirmInstall")
              }}
            </span>
          </button>
          <button
            v-if="item.status === 'missing'"
            type="button"
            class="agent-lifecycle-text-action"
            @click="emit('navigateTab', 'config')"
          >
            {{ t("settings.agentSetup.manualPathToggle") }}
          </button>
        </div>
      </template>

      <!-- Install: Manual -->
      <template v-else>
        <p v-if="!canInstall" class="agent-lifecycle-intro">
          {{ t("settings.agentSetup.localOnlyInstallHint") }}
        </p>

        <div class="setup-field">
          <div class="setup-field-heading">
            <span class="agent-lifecycle-field-label">
              {{ t("settings.agentSetup.installCommandLabel") }}
            </span>
            <a
              v-if="item.guide.docsUrl"
              :href="item.guide.docsUrl"
              target="_blank"
              rel="noopener noreferrer"
              class="agent-lifecycle-link"
            >
              <span>{{ t("settings.agentSetup.officialDocs") }}</span>
              <ExternalLink :size="13" :stroke-width="1.7" aria-hidden="true" />
            </a>
          </div>

          <div class="agent-lifecycle-cmd-row">
            <code class="agent-lifecycle-cmd-code">{{ item.guide.recommended.command }}</code>
            <button
              type="button"
              class="remote-text-link agent-lifecycle-copy-btn"
              :aria-label="t('settings.agentSetup.copyCommand')"
              @click="copyCommand(item.guide.recommended.command)"
            >
              <Check
                v-if="copiedValue === item.guide.recommended.command"
                :size="13"
                :stroke-width="1.8"
                aria-hidden="true"
              />
              <Copy v-else :size="13" :stroke-width="1.7" aria-hidden="true" />
              <span>
                {{
                  copiedValue === item.guide.recommended.command
                    ? t("remoteAccess.copied")
                    : t("settings.agentSetup.copy")
                }}
              </span>
            </button>
          </div>
        </div>

        <div
          v-if="item.guide.alternatives.length > 0"
          class="agent-lifecycle-block agent-lifecycle-divider"
        >
          <button
            type="button"
            class="agent-lifecycle-collapse-btn"
            :aria-expanded="alternativesExpanded"
            @click="alternativesExpanded = !alternativesExpanded"
          >
            <span>{{ t("settings.agentSetup.alternativeMethods") }}</span>
            <ChevronDown
              :size="14"
              :stroke-width="1.7"
              class="agent-lifecycle-chevron"
              :class="{ expanded: alternativesExpanded }"
              aria-hidden="true"
            />
          </button>

          <div v-if="alternativesExpanded" class="agent-lifecycle-cmd-list">
            <div
              v-for="alt in item.guide.alternatives"
              :key="alt.id"
              class="agent-lifecycle-cmd-row"
            >
              <span class="agent-lifecycle-cmd-tag">{{ alternativeLabel(alt.id) }}</span>
              <code class="agent-lifecycle-cmd-code">{{ alt.command }}</code>
              <button
                type="button"
                class="remote-text-link agent-lifecycle-copy-btn"
                :aria-label="t('settings.agentSetup.copyCommand')"
                @click="copyCommand(alt.command)"
              >
                <Check
                  v-if="copiedValue === alt.command"
                  :size="13"
                  :stroke-width="1.8"
                  aria-hidden="true"
                />
                <Copy v-else :size="13" :stroke-width="1.7" aria-hidden="true" />
                <span>
                  {{
                    copiedValue === alt.command
                      ? t("remoteAccess.copied")
                      : t("settings.agentSetup.copy")
                  }}
                </span>
              </button>
            </div>
          </div>
        </div>

        <div v-if="item.status === 'missing'" class="agent-lifecycle-actions">
          <button
            type="button"
            class="agent-lifecycle-text-action"
            @click="emit('navigateTab', 'config')"
          >
            {{ t("settings.agentSetup.manualPathToggle") }}
          </button>
        </div>
      </template>
    </template>

    <!-- Tab: Update -->
    <template v-else-if="mode === 'update'">
      <div v-if="unsatisfiedPrerequisites.length > 0" class="agent-lifecycle-prereqs" role="note">
        <div
          v-for="prereq in unsatisfiedPrerequisites"
          :key="prereq.id"
          class="agent-lifecycle-prereq-row"
        >
          <CircleAlert
            :size="15"
            :stroke-width="1.7"
            class="agent-lifecycle-prereq-icon"
            aria-hidden="true"
          />
          <div class="agent-lifecycle-prereq-body">
            <span>{{ prerequisiteMessage(prereq) }}</span>
            <a
              v-if="prereq.docsUrl"
              :href="prereq.docsUrl"
              target="_blank"
              rel="noopener noreferrer"
              class="agent-lifecycle-link"
            >
              <span>{{ t("settings.agentSetup.viewPrerequisiteDocs") }}</span>
              <ExternalLink :size="13" :stroke-width="1.7" aria-hidden="true" />
            </a>
          </div>
        </div>
      </div>

      <template v-if="canInstall">
        <p class="agent-lifecycle-intro">{{ updateIntroText }}</p>

        <dl class="agent-lifecycle-meta">
          <div class="agent-lifecycle-meta-row">
            <dt>{{ t("settings.agentSetup.sourceDomainLabel") }}</dt>
            <dd>{{ item.guide.recommended.sourceDomain }}</dd>
          </div>
          <div class="agent-lifecycle-meta-row">
            <dt>{{ t("settings.agentSetup.targetDirLabel") }}</dt>
            <dd>{{ item.guide.recommended.targetDir }}</dd>
          </div>
        </dl>

        <div class="setup-field">
          <span class="agent-lifecycle-field-label">
            {{ t("settings.agentSetup.updateCommandLabel") }}
          </span>
          <pre
            class="agent-lifecycle-cmd-pre"
          ><code>{{ item.guide.recommended.command }}</code></pre>
        </div>

        <div class="agent-lifecycle-actions">
          <button
            type="button"
            class="agent-lifecycle-action-link"
            :disabled="controlsDisabled || startingInstall || jobRunning"
            @click="handleStart('update')"
          >
            <AppSpinner v-if="startingInstall" />
            <span>
              {{
                startingInstall
                  ? t("settings.agentSetup.startingUpdate")
                  : t("settings.agentSetup.confirmUpdate")
              }}
            </span>
          </button>
        </div>
      </template>

      <template v-else>
        <p class="agent-lifecycle-intro">
          {{ t("settings.agentSetup.localOnlyUpdateHint") }}
        </p>

        <div class="setup-field">
          <div class="setup-field-heading">
            <span class="agent-lifecycle-field-label">
              {{ t("settings.agentSetup.updateCommandLabel") }}
            </span>
            <a
              v-if="item.guide.docsUrl"
              :href="item.guide.docsUrl"
              target="_blank"
              rel="noopener noreferrer"
              class="agent-lifecycle-link"
            >
              <span>{{ t("settings.agentSetup.officialDocs") }}</span>
              <ExternalLink :size="13" :stroke-width="1.7" aria-hidden="true" />
            </a>
          </div>

          <div class="agent-lifecycle-cmd-row">
            <code class="agent-lifecycle-cmd-code">{{ item.guide.recommended.command }}</code>
            <button
              type="button"
              class="remote-text-link agent-lifecycle-copy-btn"
              :aria-label="t('settings.agentSetup.copyCommand')"
              @click="copyCommand(item.guide.recommended.command)"
            >
              <Check
                v-if="copiedValue === item.guide.recommended.command"
                :size="13"
                :stroke-width="1.8"
                aria-hidden="true"
              />
              <Copy v-else :size="13" :stroke-width="1.7" aria-hidden="true" />
              <span>
                {{
                  copiedValue === item.guide.recommended.command
                    ? t("remoteAccess.copied")
                    : t("settings.agentSetup.copy")
                }}
              </span>
            </button>
          </div>
        </div>
      </template>
    </template>

    <!-- Tab: Sign in -->
    <template v-else>
      <p class="agent-lifecycle-intro">{{ loginIntroText }}</p>

      <div class="setup-field">
        <span class="agent-lifecycle-field-label">
          {{ t("settings.agentSetup.loginCommandLabel") }}
        </span>
        <div class="agent-lifecycle-cmd-row">
          <code class="agent-lifecycle-cmd-code">{{ item.guide.loginCommand }}</code>
          <button
            type="button"
            class="remote-text-link agent-lifecycle-copy-btn"
            :aria-label="t('settings.agentSetup.copyLoginCommand')"
            @click="copyCommand(item.guide.loginCommand)"
          >
            <Check
              v-if="copiedValue === item.guide.loginCommand"
              :size="13"
              :stroke-width="1.8"
              aria-hidden="true"
            />
            <Copy v-else :size="13" :stroke-width="1.7" aria-hidden="true" />
            <span>
              {{
                copiedValue === item.guide.loginCommand
                  ? t("remoteAccess.copied")
                  : t("settings.agentSetup.copy")
              }}
            </span>
          </button>
        </div>
      </div>

      <div v-if="item.guide.verifyCommand" class="setup-field">
        <span class="agent-lifecycle-field-label">
          {{ t("settings.agentSetup.verifyCommandLabel") }}
        </span>
        <div class="agent-lifecycle-cmd-row">
          <code class="agent-lifecycle-cmd-code">{{ item.guide.verifyCommand }}</code>
          <button
            type="button"
            class="remote-text-link agent-lifecycle-copy-btn"
            :aria-label="t('settings.agentSetup.copyVerifyCommand')"
            @click="copyCommand(item.guide.verifyCommand)"
          >
            <Check
              v-if="copiedValue === item.guide.verifyCommand"
              :size="13"
              :stroke-width="1.8"
              aria-hidden="true"
            />
            <Copy v-else :size="13" :stroke-width="1.7" aria-hidden="true" />
            <span>
              {{
                copiedValue === item.guide.verifyCommand
                  ? t("remoteAccess.copied")
                  : t("settings.agentSetup.copy")
              }}
            </span>
          </button>
        </div>
      </div>

      <div
        v-if="(item.status === 'installed' && canOpenLoginTerminal) || item.status !== 'installed'"
        class="agent-lifecycle-actions"
      >
        <button
          v-if="item.status === 'installed' && canOpenLoginTerminal"
          type="button"
          class="agent-lifecycle-action-link"
          :disabled="controlsDisabled || openingLoginTerminal"
          @click="emit('openLoginTerminal')"
        >
          <AppSpinner v-if="openingLoginTerminal" />
          <Terminal v-else :size="14" :stroke-width="1.7" aria-hidden="true" />
          <span>
            {{
              openingLoginTerminal
                ? t("settings.agentSetup.openingLoginTerminal")
                : t("settings.agentSetup.openLoginTerminal")
            }}
          </span>
        </button>
        <button
          v-else
          type="button"
          class="agent-lifecycle-action-link"
          @click="emit('navigateTab', 'install')"
        >
          {{ t("settings.agentSetup.goToInstallAction") }}
        </button>
      </div>
    </template>

    <p v-if="error" class="field-error agent-lifecycle-error" role="alert">
      {{ translateMessage(error) }}
    </p>
  </div>
</template>

<script setup lang="ts">
  import { Check, ChevronDown, CircleAlert, Copy, ExternalLink, Terminal } from "@lucide/vue";
  import { computed, nextTick, ref, useTemplateRef, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppSpinner from "@/components/AppSpinner.vue";
  import { useTimedCopy } from "@/domains/settings/useSettingsCardHelpers";
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";
  import en from "@/i18n/en";
  import type { AgentSetupItem, AgentSetupPrerequisite } from "@/services/agentSetupApi";
  import { useToastsStore } from "@/stores/toasts";

  export type AgentPanelTab = "config" | "install" | "update" | "login";

  const props = defineProps<{
    mode: "install" | "update" | "login";
    agentName: string;
    item: AgentSetupItem;
    logs: readonly string[];
    canInstall: boolean;
    canOpenLoginTerminal: boolean;
    activeAction: "install" | "update";
    sessionJobId: string | null;
    startingInstall: boolean;
    cancellingInstall: boolean;
    openingLoginTerminal: boolean;
    controlsDisabled: boolean;
    error: MessageDescriptor | null;
  }>();

  const emit = defineEmits<{
    startInstall: [payload: { action: "install" | "update" }];
    cancelInstall: [];
    dismissResult: [];
    openLoginTerminal: [];
    navigateTab: [tab: AgentPanelTab];
  }>();

  const { t } = useI18n();
  const toasts = useToastsStore();
  const logBox = useTemplateRef<HTMLElement>("logBox");
  const { copiedValue, copy } = useTimedCopy();
  const { copiedValue: copiedLogsToken, copy: copyLogsRaw } = useTimedCopy();

  const installMode = ref<"auto" | "manual">(props.canInstall ? "auto" : "manual");
  const alternativesExpanded = ref(false);
  const resultLogsExpanded = ref(false);

  const job = computed(() => props.item.installJob);
  const jobRunning = computed(() => job.value?.status === "running");
  const logsText = computed(() => props.logs.join("\n"));
  const copiedLogs = computed(() => Boolean(copiedLogsToken.value));

  const panelStage = computed<"prepare" | "running" | "result">(() => {
    if (props.mode !== props.activeAction) {
      return "prepare";
    }
    const currentJob = job.value;
    if (currentJob?.status === "running") {
      return "running";
    }
    if (currentJob && props.sessionJobId === currentJob.jobId) {
      return "result";
    }
    return "prepare";
  });

  const unsatisfiedPrerequisites = computed(() =>
    props.item.prerequisites.filter((entry) => !entry.satisfied),
  );

  const formattedVersion = computed(() => {
    const version = props.item.version?.trim();
    if (!version) {
      return "";
    }
    return /^v/i.test(version) ? version : `v${version}`;
  });

  const updateIntroText = computed(() => {
    if (props.item.status !== "installed") {
      return t("settings.agentSetup.updateNotInstalledIntro", { name: props.agentName });
    }
    if (formattedVersion.value) {
      return t("settings.agentSetup.updateIntroWithVersion", {
        name: props.agentName,
        version: formattedVersion.value,
      });
    }
    return t("settings.agentSetup.updateIntro", { name: props.agentName });
  });

  const loginIntroText = computed(() => {
    if (props.item.status !== "installed") {
      return t("settings.agentSetup.loginTabNotInstalledHint", { name: props.agentName });
    }
    if (!props.canOpenLoginTerminal) {
      return t("settings.agentSetup.loginRemoteHint");
    }
    return t("settings.agentSetup.loginTabIntro", { name: props.agentName });
  });

  const resultStatusLabel = computed(() => {
    const isUpdate = props.activeAction === "update";
    switch (job.value?.status) {
      case "succeeded":
        return t(
          isUpdate ? "settings.agentSetup.jobUpdateSucceeded" : "settings.agentSetup.jobSucceeded",
        );
      case "failed":
        return t(
          isUpdate ? "settings.agentSetup.jobUpdateFailed" : "settings.agentSetup.jobFailed",
        );
      case "cancelled":
        return t("settings.agentSetup.jobCancelled");
      default:
        return "";
    }
  });

  const resultOutcomeText = computed(() => {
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

  const showResultRetryLink = computed(() => {
    const current = job.value;
    if (!current || current.status === "running") {
      return false;
    }
    if (current.status === "succeeded") {
      return props.item.status !== "installed";
    }
    return props.canInstall;
  });

  watch(
    () => props.item.runtime,
    () => {
      installMode.value = props.canInstall ? "auto" : "manual";
      alternativesExpanded.value = false;
    },
  );

  watch(
    () => props.canInstall,
    (canInstall) => {
      if (!canInstall) {
        installMode.value = "manual";
      }
    },
  );

  watch(
    () => [job.value?.jobId, job.value?.status] as const,
    ([jobId, status]) => {
      if (!jobId || !status) {
        return;
      }
      if (status === "failed" || status === "cancelled") {
        resultLogsExpanded.value = true;
      } else if (status === "succeeded") {
        resultLogsExpanded.value = false;
      }
    },
    { immediate: true },
  );

  watch(
    () => props.logs.length,
    async () => {
      if (panelStage.value !== "running") {
        return;
      }
      await nextTick();
      const element = logBox.value;
      if (element) {
        element.scrollTop = element.scrollHeight;
      }
    },
  );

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

  function handleStart(action: "install" | "update"): void {
    if (props.startingInstall || props.controlsDisabled) {
      return;
    }
    emit("startInstall", { action });
  }
</script>

<style scoped>
  .agent-lifecycle-panel {
    display: grid;
    gap: 16px;
    max-width: 640px;
    min-width: 0;
  }

  .agent-lifecycle-subtabs {
    justify-self: start;
  }

  .agent-lifecycle-intro {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }

  .agent-lifecycle-prereqs {
    display: grid;
    gap: 8px;
    padding: 8px 12px;
    border: 1px solid hsl(var(--warning) / 0.35);
    border-radius: var(--radius-sm);
    background: hsl(var(--warning) / 0.08);
    color: hsl(var(--warning));
  }

  .agent-lifecycle-prereq-row {
    display: flex;
    align-items: flex-start;
    gap: 8px;
  }

  .agent-lifecycle-prereq-icon {
    flex-shrink: 0;
    margin-top: 3px;
  }

  .agent-lifecycle-prereq-body {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 10px;
    min-width: 0;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }

  .agent-lifecycle-meta {
    display: grid;
    gap: 6px;
    margin: 0;
  }

  .agent-lifecycle-meta-row {
    display: grid;
    grid-template-columns: 76px minmax(0, 1fr);
    gap: 12px;
    align-items: baseline;
  }

  .agent-lifecycle-meta-row dt {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }

  .agent-lifecycle-meta-row dd {
    margin: 0;
    min-width: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
    overflow-wrap: anywhere;
  }

  .agent-lifecycle-field-label {
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }

  .agent-lifecycle-block {
    display: grid;
    gap: 8px;
    min-width: 0;
  }

  .agent-lifecycle-divider {
    padding-top: 12px;
    border-top: 1px solid hsl(var(--border));
  }

  .agent-lifecycle-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: hsl(var(--primary));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
    text-decoration: none;
  }

  .agent-lifecycle-link:hover {
    text-decoration: underline;
  }

  .agent-lifecycle-link:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
    border-radius: var(--radius-xs);
  }

  .agent-lifecycle-cmd-pre {
    margin: 0;
    padding: 10px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.45);
    color: hsl(var(--foreground));
    font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: all;
  }

  .agent-lifecycle-cmd-list {
    display: grid;
    gap: 8px;
  }

  .agent-lifecycle-cmd-row {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    padding: 8px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.45);
  }

  .agent-lifecycle-cmd-tag {
    flex: none;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }

  .agent-lifecycle-cmd-code {
    flex: 1 1 auto;
    min-width: 0;
    color: hsl(var(--foreground));
    font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    overflow-wrap: anywhere;
    user-select: all;
  }

  .agent-lifecycle-copy-btn {
    flex: none;
    margin-inline: 0;
  }

  .agent-lifecycle-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px 16px;
  }

  .agent-lifecycle-action-link {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 2px 0;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--primary));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
    cursor: pointer;
    transition:
      color 120ms ease,
      opacity 120ms ease;
  }

  .agent-lifecycle-action-link:hover:not(:disabled) {
    text-decoration: underline;
  }

  .agent-lifecycle-action-link:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
  }

  .agent-lifecycle-action-link:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .agent-lifecycle-action-link.is-danger {
    color: hsl(var(--destructive));
  }

  .agent-lifecycle-action-link.is-muted {
    color: hsl(var(--muted-foreground));
  }

  .agent-lifecycle-action-link.is-muted:hover:not(:disabled) {
    color: hsl(var(--foreground));
  }

  .agent-lifecycle-text-action {
    padding: 2px 0;
    border: 0;
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
    cursor: pointer;
    transition: color 120ms ease;
  }

  .agent-lifecycle-text-action:hover {
    color: hsl(var(--foreground));
  }

  .agent-lifecycle-text-action:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
    border-radius: var(--radius-xs);
  }

  .agent-lifecycle-caption {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }

  .agent-lifecycle-collapse-btn {
    display: inline-flex;
    align-items: center;
    justify-self: start;
    gap: 4px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
    cursor: pointer;
  }

  .agent-lifecycle-collapse-btn:hover {
    color: hsl(var(--foreground));
  }

  .agent-lifecycle-collapse-btn:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
  }

  .agent-lifecycle-chevron {
    transition: transform 150ms ease;
  }

  .agent-lifecycle-chevron.expanded {
    transform: rotate(180deg);
  }

  .agent-lifecycle-status-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
  }

  .agent-lifecycle-status-badges {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .agent-lifecycle-status-badge {
    gap: 5px;
  }

  .agent-lifecycle-log-wrap {
    display: grid;
    gap: 6px;
    min-width: 0;
  }

  .agent-lifecycle-log-box {
    margin: 0;
    padding: 10px 12px;
    max-height: 280px;
    overflow: auto;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background));
    color: hsl(var(--foreground));
    font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    white-space: pre-wrap;
    word-break: break-word;
  }

  .agent-lifecycle-result-summary {
    display: grid;
    gap: 8px;
    min-width: 0;
  }

  .agent-lifecycle-result-version {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }

  .agent-lifecycle-result-text {
    margin: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }

  .agent-lifecycle-inline-link {
    display: inline;
    margin-inline-start: 8px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--primary));
    font: inherit;
    text-decoration: none;
    white-space: nowrap;
    cursor: pointer;
  }

  .agent-lifecycle-inline-link:hover {
    text-decoration: underline;
  }

  .agent-lifecycle-inline-link:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
  }

  .agent-lifecycle-result-path {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    overflow-wrap: anywhere;
  }

  .agent-lifecycle-error {
    margin: 0;
  }

  @media (hover: none), (pointer: coarse) {
    .agent-lifecycle-collapse-btn,
    .agent-lifecycle-action-link,
    .agent-lifecycle-text-action,
    .agent-lifecycle-link {
      min-height: 40px;
    }
  }

  @media (max-width: 480px) {
    .agent-lifecycle-meta-row {
      grid-template-columns: minmax(0, 1fr);
      gap: 2px;
    }

    .agent-lifecycle-cmd-row {
      flex-wrap: wrap;
    }
  }
</style>
