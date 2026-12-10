<template>
  <div v-if="update.available.value" class="app-update-section" :class="{ 'is-compact': compact }">
    <div class="app-update-header">
      <div class="app-update-status-block">
        <span class="app-update-status-text">{{ statusSummary }}</span>
        <span v-if="sizeSummary" class="app-update-meta">{{ sizeSummary }}</span>
      </div>
      <div class="app-update-actions">
        <AppButton
          v-if="showCheckButton"
          type="button"
          variant="secondary"
          :disabled="isChecking"
          @click="handleCheck"
        >
          <AppIcon name="refresh" class="app-update-btn-icon" />
          {{ isChecking ? t("appUpdate.checking") : t("appUpdate.checkButton") }}
        </AppButton>

        <AppButton
          v-if="showDownloadButton"
          type="button"
          variant="primary"
          @click="handleDownload"
        >
          <AppIcon name="download" class="app-update-btn-icon" />
          {{ t("appUpdate.downloadButton") }}
        </AppButton>

        <AppButton v-if="showCancelButton" type="button" variant="secondary" @click="handleCancel">
          {{ t("common.cancel") }}
        </AppButton>

        <AppButton
          v-if="showInstallButton"
          type="button"
          variant="primary"
          :disabled="isInstalling"
          @click="handleInstall"
        >
          {{ installButtonLabel }}
        </AppButton>

        <AppButton
          v-if="showOpenFolderButton"
          type="button"
          :variant="canApplyInPlace ? 'secondary' : 'primary'"
          @click="handleOpenDownload"
        >
          <AppIcon name="folder-open" class="app-update-btn-icon" />
          {{ t("appUpdate.openFolderButton") }}
        </AppButton>
      </div>
    </div>

    <div
      v-if="showProgressBar"
      class="app-update-progress-wrap"
      role="progressbar"
      :aria-valuenow="progressValue"
      aria-valuemin="0"
      aria-valuemax="100"
    >
      <div class="app-update-progress-track">
        <div
          class="app-update-progress-fill"
          :class="{ 'is-indeterminate': state?.progress === null }"
          :style="state?.progress !== null ? { width: `${progressValue}%` } : undefined"
        />
      </div>
      <div class="app-update-progress-meta">
        <span>{{ progressLabel }}</span>
        <span v-if="downloadedMeta">{{ downloadedMeta }}</span>
      </div>
    </div>

    <p v-if="helperHint" class="app-update-hint">{{ helperHint }}</p>

    <p v-if="errorDetail" class="app-update-error" role="alert">{{ errorDetail }}</p>

    <div v-if="showReleaseNotes && state?.releaseNotes" class="app-update-notes">
      <div class="app-update-notes-title">{{ t("appUpdate.releaseNotesTitle") }}</div>
      <pre class="app-update-notes-body">{{ state.releaseNotes }}</pre>
    </div>

    <a
      v-if="releaseLinkUrl"
      class="app-update-link"
      :href="releaseLinkUrl"
      target="_blank"
      rel="noopener noreferrer"
    >
      <span>{{ t("appUpdate.viewOnGitHub") }}</span>
      <AppIcon name="external-link" class="app-update-link-icon" />
    </a>
  </div>
</template>

<script setup lang="ts">
  import { computed, onMounted } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import { GITHUB_REPOSITORY_URL } from "@/services/appMeta";
  import { useAppUpdate } from "@/services/appUpdate";

  const props = withDefaults(defineProps<{ compact?: boolean }>(), {
    compact: false,
  });

  const { t } = useI18n();
  const update = useAppUpdate();
  const state = update.state;

  const isDesktop = computed(() => (state.value?.platform ?? update.platform.value) === "desktop");
  const canApplyInPlace = computed(() => Boolean(state.value?.canApplyInPlace));
  const isChecking = computed(() => state.value?.status === "checking");
  const isInstalling = computed(() => state.value?.status === "installing");

  const showCheckButton = computed(() => {
    const status = state.value?.status ?? "idle";
    return (
      status === "idle" || status === "checking" || status === "up_to_date" || status === "error"
    );
  });

  const showDownloadButton = computed(() => {
    const current = state.value;
    if (!current) {
      return false;
    }
    if (current.status === "available") {
      return true;
    }
    return current.status === "error" && Boolean(current.latestVersion) && !current.downloadedPath;
  });

  const showCancelButton = computed(() => state.value?.status === "downloading");

  const showInstallButton = computed(() => {
    const current = state.value;
    if (!current) {
      return false;
    }
    if (current.status === "permission_required") {
      return true;
    }
    if (current.status === "ready_to_install" || current.status === "installing") {
      return !isDesktop.value || current.canApplyInPlace;
    }
    return false;
  });

  const showOpenFolderButton = computed(() => {
    const current = state.value;
    if (!current || !isDesktop.value || !current.downloadedPath) {
      return false;
    }
    return (
      current.status === "ready_to_install" ||
      current.status === "installing" ||
      current.status === "error"
    );
  });

  const showProgressBar = computed(() => {
    const status = state.value?.status;
    return status === "downloading" || status === "verifying";
  });

  const showReleaseNotes = computed(() => {
    if (props.compact) {
      return false;
    }
    const status = state.value?.status;
    return (
      status === "available" ||
      status === "downloading" ||
      status === "verifying" ||
      status === "permission_required" ||
      status === "ready_to_install"
    );
  });

  const progressValue = computed(() => {
    if (state.value?.status === "verifying") {
      return 100;
    }
    return state.value?.progress ?? 0;
  });

  const progressLabel = computed(() => {
    if (state.value?.status === "verifying") {
      return t("appUpdate.verifying");
    }
    if (state.value?.progress !== null && state.value?.progress !== undefined) {
      return t("appUpdate.downloadingPercent", { percent: state.value.progress });
    }
    return t("appUpdate.downloading");
  });

  const downloadedMeta = computed(() => {
    const current = state.value;
    if (!current || current.downloadedBytes <= 0) {
      return "";
    }
    const downloaded = formatBytes(current.downloadedBytes);
    if (current.totalBytes && current.totalBytes > 0) {
      return `${downloaded} / ${formatBytes(current.totalBytes)}`;
    }
    return downloaded;
  });

  const sizeSummary = computed(() => {
    const current = state.value;
    if (!current?.assetSize || current.status === "up_to_date" || current.status === "idle") {
      return "";
    }
    return formatBytes(current.assetSize);
  });

  const installButtonLabel = computed(() => {
    const status = state.value?.status;
    if (status === "permission_required") {
      return t("appUpdate.authorizeInstallButton");
    }
    if (status === "installing") {
      return isDesktop.value ? t("appUpdate.restarting") : t("appUpdate.installing");
    }
    return isDesktop.value ? t("appUpdate.restartToUpdateButton") : t("appUpdate.installButton");
  });

  const statusSummary = computed(() => {
    const current = state.value;
    const version = current?.latestVersion ? `v${current.latestVersion}` : "";
    switch (current?.status) {
      case "checking":
        return t("appUpdate.checking");
      case "up_to_date":
        return t("appUpdate.upToDate");
      case "available":
        return t("appUpdate.available", { version });
      case "downloading":
        return t("appUpdate.downloadingVersion", { version });
      case "verifying":
        return t("appUpdate.verifying");
      case "permission_required":
        return t("appUpdate.permissionRequired", { version });
      case "ready_to_install":
        return t("appUpdate.readyToInstall", { version });
      case "installing":
        return isDesktop.value ? t("appUpdate.restarting") : t("appUpdate.installing");
      case "error":
        return current.latestVersion
          ? t("appUpdate.available", { version })
          : t("appUpdate.checkFailed");
      default:
        return t("appUpdate.idle");
    }
  });

  const helperHint = computed(() => {
    const current = state.value;
    if (!current) {
      return "";
    }
    if (current.status === "permission_required") {
      return t("appUpdate.permissionHint");
    }
    if (current.status === "ready_to_install" && isDesktop.value) {
      return current.canApplyInPlace
        ? t("appUpdate.desktopRestartHint")
        : t("appUpdate.desktopManualHint");
    }
    return "";
  });

  const errorDetail = computed(() => {
    const current = state.value;
    if (!current || current.status !== "error") {
      return "";
    }
    switch (current.errorCode) {
      case "rate_limited":
        return t("appUpdate.errorRateLimited");
      case "timeout":
        return t("appUpdate.errorTimeout");
      case "verification_failed":
        return t("appUpdate.errorVerificationFailed");
      case "unsupported_platform":
        return t("appUpdate.errorUnsupportedPlatform");
      default:
        return current.errorMessage || t("appUpdate.errorGeneric");
    }
  });

  const releaseLinkUrl = computed(() => {
    const current = state.value;
    if (!current) {
      return null;
    }
    if (current.releaseUrl) {
      return current.releaseUrl;
    }
    if (current.status === "error") {
      return `${GITHUB_REPOSITORY_URL}/releases`;
    }
    return null;
  });

  function formatBytes(bytes: number): string {
    if (bytes < 1024) {
      return `${bytes} B`;
    }
    const kb = bytes / 1024;
    if (kb < 1024) {
      return `${kb.toFixed(1)} KB`;
    }
    const mb = kb / 1024;
    return `${mb.toFixed(1)} MB`;
  }

  function handleCheck(): void {
    void update.checkForUpdate(true);
  }

  function handleDownload(): void {
    void update.downloadUpdate();
  }

  function handleCancel(): void {
    void update.cancelDownload();
  }

  function handleInstall(): void {
    void update.installUpdate();
  }

  function handleOpenDownload(): void {
    void update.openDownload();
  }

  onMounted(() => {
    void update.refresh();
  });
</script>

<style scoped>
  .app-update-section {
    display: grid;
    gap: 10px;
    margin-top: 12px;
    padding-top: 12px;
    border-top: 1px solid hsl(var(--border));
    text-align: left;
  }
  .app-update-section.is-compact {
    width: 100%;
    margin-top: 14px;
    padding-top: 14px;
  }
  .app-update-header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px 12px;
  }
  .app-update-status-block {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 6px 10px;
    min-width: 0;
  }
  .app-update-status-text {
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 500;
    color: hsl(var(--foreground));
  }
  .app-update-meta {
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
    font-variant-numeric: tabular-nums;
  }
  .app-update-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .app-update-btn-icon {
    width: 15px;
    height: 15px;
  }
  .app-update-progress-wrap {
    display: grid;
    gap: 6px;
  }
  .app-update-progress-track {
    position: relative;
    height: 6px;
    overflow: hidden;
    border-radius: 999px;
    background: hsl(var(--muted));
  }
  .app-update-progress-fill {
    height: 100%;
    border-radius: 999px;
    background: hsl(var(--primary));
    transition: width 180ms ease;
  }
  .app-update-progress-fill.is-indeterminate {
    width: 38%;
    animation: app-update-indeterminate 1.2s ease-in-out infinite;
  }
  .app-update-progress-meta {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
    font-variant-numeric: tabular-nums;
  }
  .app-update-hint {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
  }
  .app-update-error {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--destructive));
  }
  .app-update-notes {
    display: grid;
    gap: 4px;
    padding: 8px 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.35);
  }
  .app-update-notes-title {
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
    color: hsl(var(--muted-foreground));
  }
  .app-update-notes-body {
    margin: 0;
    max-height: 140px;
    overflow-y: auto;
    white-space: pre-wrap;
    word-break: break-word;
    font-family: inherit;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--foreground));
  }
  .app-update-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    width: fit-content;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--primary));
    text-decoration: none;
  }
  .app-update-link:hover {
    text-decoration: underline;
  }
  .app-update-link-icon {
    width: 13px;
    height: 13px;
  }
  @keyframes app-update-indeterminate {
    0% {
      transform: translateX(-100%);
    }
    100% {
      transform: translateX(300%);
    }
  }
</style>
