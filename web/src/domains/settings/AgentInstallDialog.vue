<template>
  <AppDialog
    :open="open"
    :title="dialogTitle"
    :busy="submitting"
    content-class="agent-install-dialog"
    initial-focus="[data-agent-install-cancel]"
    @close="emit('close')"
  >
    <div class="setup-form">
      <div class="setup-form-content agent-install-dialog-body">
        <p class="agent-install-dialog-intro">
          {{
            t(
              isReinstall
                ? "settings.agentSetup.dialogReinstallIntro"
                : "settings.agentSetup.dialogInstallIntro",
              { name: agentName },
            )
          }}
        </p>

        <dl class="agent-install-meta">
          <div class="agent-install-meta-row">
            <dt>{{ t("settings.agentSetup.dialogSourceDomain") }}</dt>
            <dd>
              <code class="agent-install-inline-code">{{ guide.recommended.sourceDomain }}</code>
            </dd>
          </div>
          <div class="agent-install-meta-row">
            <dt>{{ t("settings.agentSetup.dialogTargetDir") }}</dt>
            <dd>
              <code class="agent-install-inline-code">{{ guide.recommended.targetDir }}</code>
            </dd>
          </div>
          <div class="agent-install-meta-row">
            <dt>{{ t("settings.agentSetup.dialogProxy") }}</dt>
            <dd>
              <template v-if="draftProxyInvalid">
                <span class="agent-install-proxy-invalid">
                  {{ t("settings.agentSetup.dialogProxyInvalidShort") }}
                </span>
              </template>
              <template v-else-if="effectiveProxy">
                <code class="agent-install-inline-code">{{ effectiveProxy }}</code>
              </template>
              <template v-else>
                <span>{{ t("settings.agentSetup.dialogProxyDirect") }}</span>
              </template>
            </dd>
          </div>
        </dl>

        <div class="agent-install-command-section">
          <span class="agent-install-command-label">
            {{
              t("settings.agentSetup.dialogCommandLabel", {
                platform: platformLabel,
                shell: guide.recommended.shell,
              })
            }}
          </span>
          <pre class="agent-install-command-pre"><code>{{ guide.recommended.command }}</code></pre>
        </div>

        <p v-if="draftProxyInvalid" class="field-error agent-install-dialog-notice" role="alert">
          {{ t("settings.agentSetup.dialogProxyInvalidHint") }}
        </p>
        <p v-else-if="hasUnsavedProxy" class="agent-install-proxy-notice" role="status">
          {{
            draftProxy
              ? t("settings.agentSetup.dialogUnsavedProxySet", { proxy: draftProxy })
              : t("settings.agentSetup.dialogUnsavedProxyCleared")
          }}
        </p>

        <p v-if="error" class="field-error agent-install-dialog-notice" role="alert">
          {{ translateMessage(error) }}
        </p>
      </div>

      <footer class="dialog-actions">
        <AppButton
          variant="secondary"
          data-agent-install-cancel
          :disabled="submitting"
          @click="emit('close')"
        >
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          variant="primary"
          :disabled="draftProxyInvalid || submitting"
          :loading="submitting"
          :loading-label="t('settings.agentSetup.startingInstall')"
          @click="handleConfirm"
        >
          {{ confirmLabel }}
        </AppButton>
      </footer>
    </div>
  </AppDialog>
</template>

<script setup lang="ts">
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";
  import type { AgentSetupGuide, AgentSetupPlatform } from "@/services/agentSetupApi";

  const props = defineProps<{
    open: boolean;
    agentName: string;
    isReinstall: boolean;
    guide: AgentSetupGuide;
    platform: AgentSetupPlatform | null;
    savedProxy: string;
    draftProxy: string;
    draftProxyInvalid: boolean;
    submitting: boolean;
    error: MessageDescriptor | null;
  }>();

  const emit = defineEmits<{
    close: [];
    confirm: [payload: { saveDraftProxy: boolean }];
  }>();

  const { t } = useI18n();

  const hasUnsavedProxy = computed(
    () => !props.draftProxyInvalid && props.draftProxy !== props.savedProxy,
  );
  const effectiveProxy = computed(() =>
    hasUnsavedProxy.value ? props.draftProxy : props.savedProxy,
  );

  const dialogTitle = computed(() =>
    t(
      props.isReinstall
        ? "settings.agentSetup.dialogReinstallTitle"
        : "settings.agentSetup.dialogInstallTitle",
      { name: props.agentName },
    ),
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

  const confirmLabel = computed(() => {
    if (hasUnsavedProxy.value) {
      return props.draftProxy
        ? t("settings.agentSetup.dialogSaveProxyAndInstall")
        : t("settings.agentSetup.dialogSaveAndInstall");
    }
    return t("settings.agentSetup.dialogConfirmInstall");
  });

  function handleConfirm(): void {
    if (props.draftProxyInvalid || props.submitting) {
      return;
    }
    emit("confirm", { saveDraftProxy: hasUnsavedProxy.value });
  }
</script>

<style scoped>
  .agent-install-dialog-body {
    gap: 14px;
  }

  .agent-install-dialog-intro {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }

  .agent-install-meta {
    display: grid;
    gap: 8px;
    margin: 0;
    padding: 10px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.45);
  }

  .agent-install-meta-row {
    display: grid;
    grid-template-columns: 104px minmax(0, 1fr);
    gap: 8px;
    align-items: baseline;
  }

  .agent-install-meta-row dt {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }

  .agent-install-meta-row dd {
    margin: 0;
    min-width: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    overflow-wrap: anywhere;
  }

  .agent-install-inline-code {
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    word-break: break-all;
  }

  .agent-install-proxy-invalid {
    color: hsl(var(--destructive));
  }

  .agent-install-command-section {
    display: grid;
    gap: 6px;
    min-width: 0;
  }

  .agent-install-command-label {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }

  .agent-install-command-pre {
    margin: 0;
    padding: 10px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.55);
    color: hsl(var(--foreground));
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: all;
  }

  .agent-install-proxy-notice {
    margin: 0;
    padding: 8px 10px;
    border: 1px solid hsl(var(--warning) / 0.35);
    border-radius: var(--radius-sm);
    background: hsl(var(--warning) / 0.1);
    color: hsl(var(--warning));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }

  .agent-install-dialog-notice {
    margin: 0;
  }

  @media (max-width: 480px) {
    .agent-install-meta-row {
      grid-template-columns: minmax(0, 1fr);
      gap: 2px;
    }
  }
</style>
