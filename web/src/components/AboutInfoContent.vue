<template>
  <div class="about-info">
    <dl class="about-meta">
      <div class="about-row">
        <dt>{{ t("appMenu.version") }}</dt>
        <dd>{{ versionDisplay }}</dd>
      </div>
      <div v-if="buildTimeDisplay" class="about-row">
        <dt>{{ t("appMenu.buildTime") }}</dt>
        <dd>{{ buildTimeDisplay }}</dd>
      </div>
      <div class="about-row">
        <dt>GitHub</dt>
        <dd>
          <a
            class="about-github-link"
            :href="GITHUB_REPOSITORY_URL"
            target="_blank"
            rel="noopener noreferrer"
            :aria-label="t('appMenu.githubRepository')"
          >
            <span>github.com/leoninew/conflua</span>
            <AppIcon name="external-link" class="about-github-icon" />
          </a>
        </dd>
      </div>
    </dl>

    <div
      v-if="appUpdate.available.value"
      class="about-update"
      :data-tone="updateStatus === 'error' ? 'error' : undefined"
    >
      <div class="about-update-row">
        <p class="about-update-status">{{ updateStatusText }}</p>
        <div v-if="updateActions.length" class="about-update-actions">
          <button
            v-for="action in updateActions"
            :key="action.id"
            type="button"
            class="about-update-link"
            @click="action.run"
          >
            {{ action.label }}
          </button>
        </div>
      </div>
      <div
        v-if="progressPercent !== null"
        class="about-progress-track"
        role="progressbar"
        aria-valuemin="0"
        aria-valuemax="100"
        :aria-valuenow="progressPercent"
      >
        <div class="about-progress-fill" :style="{ width: `${progressPercent}%` }" />
      </div>
      <p v-if="updateSubText" class="about-update-sub">{{ updateSubText }}</p>
    </div>

    <AppDialog
      v-if="props.showChangelog"
      :open="changelogOpen"
      :title="changelogTitle"
      :busy="false"
      content-class="about-changelog-dialog"
      @close="changelogOpen = false"
    >
      <!-- eslint-disable-next-line vue/no-v-html -->
      <div class="about-changelog-body" v-html="changelogHtml" />
    </AppDialog>
  </div>
</template>

<script setup lang="ts">
  import { computed, onMounted, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import {
    GITHUB_REPOSITORY_URL,
    formatAppVersion,
    getBuildTimeIso,
    getCachedAppVersion,
    loadAppVersion,
  } from "@/services/appMeta";
  import { useAppUpdate, type AppUpdateSnapshot } from "@/services/appUpdate";
  import { renderChangelogMarkdown } from "@/services/changelogMarkdown";
  import { formatDateTime } from "@/utils/time";

  interface UpdateLinkAction {
    id: string;
    label: string;
    run: () => void;
  }

  const props = withDefaults(defineProps<{ showChangelog?: boolean }>(), {
    showChangelog: false,
  });

  const { t } = useI18n();
  const appUpdate = useAppUpdate();

  const version = ref<string | null>(getCachedAppVersion());
  const loadingVersion = ref(false);
  const buildTimeIso = getBuildTimeIso();
  const buildTimeDisplay = computed(() => (buildTimeIso ? formatDateTime(buildTimeIso) : ""));

  const versionDisplay = computed(() => {
    if (loadingVersion.value) {
      return t("common.loading");
    }
    const raw = version.value || appUpdate.state.value?.currentVersion || "";
    const formatted = raw ? formatAppVersion(raw) : "";
    return formatted || t("appMenu.versionUnavailable");
  });

  const updateSnapshot = computed(() => appUpdate.state.value);
  const updateStatus = computed(() => updateSnapshot.value?.status ?? "idle");
  const latestVersion = computed(() => {
    const raw = updateSnapshot.value?.latestVersion || updateSnapshot.value?.releaseTag || "";
    return raw ? formatAppVersion(raw) : "";
  });
  const isDesktop = computed(() => appUpdate.platform.value === "desktop");
  const changelogOpen = ref(false);
  const changelogNotes = computed(() => updateSnapshot.value?.releaseNotes?.trim() || "");
  const changelogHtml = computed(() => renderChangelogMarkdown(changelogNotes.value));
  const changelogTitle = computed(() =>
    latestVersion.value
      ? t("appUpdate.changelogTitleVersion", { version: latestVersion.value })
      : t("appUpdate.changelogTitle"),
  );

  function openChangelog(): void {
    if (!changelogNotes.value) {
      return;
    }
    changelogOpen.value = true;
  }

  watch(changelogNotes, (notes) => {
    if (!notes) {
      changelogOpen.value = false;
    }
  });

  function formatBytes(bytes: number): string {
    if (!Number.isFinite(bytes) || bytes <= 0) {
      return "0 B";
    }
    if (bytes < 1024) {
      return `${bytes} B`;
    }
    if (bytes < 1024 * 1024) {
      return `${(bytes / 1024).toFixed(1)} KB`;
    }
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  function mapUpdateErrorMessage(snap: AppUpdateSnapshot | null): string {
    if (!snap) {
      return t("appUpdate.errorGeneric");
    }
    switch (snap.errorCode) {
      case "rate_limited":
        return t("appUpdate.errorRateLimited");
      case "timeout":
        return t("appUpdate.errorTimeout");
      case "network_error":
        return t("appUpdate.errorNetwork");
      case "download_interrupted":
        return t("appUpdate.errorDownloadInterrupted");
      case "verification_failed":
        return t("appUpdate.errorVerificationFailed");
      case "install_dir_locked":
        return t("appUpdate.errorInstallDirLocked");
      case "install_failed":
        return t("appUpdate.errorInstallFailed");
      case "unsupported_platform":
        return t("appUpdate.errorUnsupportedPlatform");
      default:
        return t("appUpdate.errorGeneric");
    }
  }

  const updateStatusText = computed(() => {
    const snap = updateSnapshot.value;
    switch (updateStatus.value) {
      case "checking":
        return t("appUpdate.checking");
      case "up_to_date":
        return t("appUpdate.upToDate");
      case "available":
        return t("appUpdate.available", { version: latestVersion.value });
      case "downloading":
        if (snap && typeof snap.progress === "number") {
          return t("appUpdate.downloadingPercent", { percent: snap.progress });
        }
        return latestVersion.value
          ? t("appUpdate.downloadingVersion", { version: latestVersion.value })
          : t("appUpdate.downloading");
      case "verifying":
        return t("appUpdate.verifying");
      case "permission_required":
        return t("appUpdate.permissionRequired", { version: latestVersion.value });
      case "ready_to_install":
        return t("appUpdate.readyToInstall", { version: latestVersion.value });
      case "installing":
        return isDesktop.value ? t("appUpdate.restarting") : t("appUpdate.installing");
      case "error":
        return mapUpdateErrorMessage(snap);
      default:
        return t("appUpdate.idle");
    }
  });

  const progressPercent = computed<number | null>(() => {
    const snap = updateSnapshot.value;
    if (updateStatus.value === "downloading") {
      return snap && typeof snap.progress === "number" ? snap.progress : 15;
    }
    if (updateStatus.value === "verifying") {
      return 100;
    }
    return null;
  });

  const updateSubText = computed(() => {
    const snap = updateSnapshot.value;
    if (!snap) {
      return "";
    }
    if (updateStatus.value === "downloading" && snap.downloadedBytes > 0) {
      const dl = formatBytes(snap.downloadedBytes);
      return snap.totalBytes ? `${dl} / ${formatBytes(snap.totalBytes)}` : dl;
    }
    if (updateStatus.value === "permission_required") {
      return t("appUpdate.permissionHint");
    }
    if (updateStatus.value === "ready_to_install" && isDesktop.value) {
      return snap.canApplyInPlace
        ? t("appUpdate.desktopRestartHint")
        : t("appUpdate.desktopManualHint");
    }
    return "";
  });

  const updateActions = computed<UpdateLinkAction[]>(() => {
    const snap = updateSnapshot.value;
    switch (updateStatus.value) {
      case "checking":
      case "verifying":
        return [];
      case "up_to_date":
      case "idle":
        return [
          {
            id: "check",
            label: t("appUpdate.checkButton"),
            run: () => void appUpdate.checkForUpdate(true),
          },
        ];
      case "available": {
        const actions: UpdateLinkAction[] = [
          {
            id: "download",
            label: t("appUpdate.downloadButton"),
            run: () => void appUpdate.downloadUpdate(),
          },
        ];
        if (props.showChangelog && changelogNotes.value) {
          actions.push({
            id: "changelog",
            label: t("appUpdate.viewChangelogButton"),
            run: openChangelog,
          });
        }
        return actions;
      }
      case "downloading":
        return [
          {
            id: "cancel",
            label: t("common.cancel"),
            run: () => void appUpdate.cancelDownload(),
          },
        ];
      case "permission_required":
        return [
          {
            id: "authorize-install",
            label: t("appUpdate.authorizeInstallButton"),
            run: () => void appUpdate.installUpdate(),
          },
        ];
      case "ready_to_install":
        if (isDesktop.value) {
          return snap?.canApplyInPlace
            ? [
                {
                  id: "restart-update",
                  label: t("appUpdate.restartToUpdateButton"),
                  run: () => void appUpdate.installUpdate(),
                },
              ]
            : [
                {
                  id: "open-folder",
                  label: t("appUpdate.openFolderButton"),
                  run: () => void appUpdate.openDownload(),
                },
              ];
        }
        return [
          {
            id: "install",
            label: t("appUpdate.installButton"),
            run: () => void appUpdate.installUpdate(),
          },
        ];
      case "installing":
        return isDesktop.value
          ? []
          : [
              {
                id: "install",
                label: t("appUpdate.installButton"),
                run: () => void appUpdate.installUpdate(),
              },
            ];
      case "error": {
        const canRetryDownload =
          Boolean(snap?.latestVersion) &&
          (snap?.errorCode === "download_failed" ||
            snap?.errorCode === "download_interrupted" ||
            snap?.errorCode === "network_error" ||
            snap?.errorCode === "timeout" ||
            snap?.errorCode === "verification_failed" ||
            snap?.errorCode === "download_missing" ||
            snap?.errorCode === "storage_error");
        if (canRetryDownload) {
          return [
            {
              id: "retry-download",
              label: t("common.retry"),
              run: () => void appUpdate.downloadUpdate(),
            },
            {
              id: "check",
              label: t("appUpdate.checkButton"),
              run: () => void appUpdate.checkForUpdate(true),
            },
          ];
        }
        return [
          {
            id: "check",
            label: t("appUpdate.checkButton"),
            run: () => void appUpdate.checkForUpdate(true),
          },
        ];
      }
      default:
        return [];
    }
  });

  async function refreshVersion(): Promise<void> {
    const cached = getCachedAppVersion();
    if (cached !== null) {
      version.value = cached;
      loadingVersion.value = false;
      return;
    }
    loadingVersion.value = true;
    try {
      version.value = await loadAppVersion();
    } finally {
      loadingVersion.value = false;
    }
  }

  function refresh(): void {
    void refreshVersion();
    void appUpdate.refresh();
  }

  onMounted(refresh);

  defineExpose({ refresh });
</script>

<style scoped>
  .about-info {
    display: grid;
    gap: 10px;
    width: 100%;
    text-align: left;
  }
  .about-meta {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    column-gap: 16px;
    row-gap: 8px;
    margin: 0;
    align-items: center;
  }
  .about-row {
    display: contents;
  }
  .about-meta dt {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .about-meta dd {
    min-width: 0;
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
  }
  .about-github-link {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: hsl(var(--primary));
    text-decoration: none;
    overflow-wrap: anywhere;
  }
  .about-github-link:hover {
    text-decoration: underline;
  }
  .about-github-link:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
    border-radius: 3px;
  }
  .about-github-icon {
    flex: none;
    width: 14px;
    height: 14px;
    color: hsl(var(--muted-foreground));
  }
  .about-update {
    display: grid;
    gap: 6px;
    padding-top: 2px;
  }
  .about-update-row {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 10px;
  }
  .about-update-status {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }
  .about-update[data-tone="error"] .about-update-status {
    color: hsl(var(--destructive));
  }
  .about-update-actions {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 10px;
  }
  .about-update-link {
    display: inline-flex;
    align-items: center;
    padding: 0;
    border: 0;
    background: transparent;
    color: hsl(var(--primary));
    font: inherit;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    text-decoration: none;
    white-space: nowrap;
    cursor: pointer;
  }
  .about-update-link:hover {
    text-decoration: underline;
  }
  .about-update-link:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
    border-radius: 3px;
  }
  .about-progress-track {
    width: 100%;
    height: 6px;
    border-radius: 999px;
    background: hsl(var(--muted));
    overflow: hidden;
  }
  .about-progress-fill {
    height: 100%;
    border-radius: 999px;
    background: hsl(var(--primary));
    transition: width 150ms ease;
  }
  .about-update-sub {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    overflow-wrap: anywhere;
  }
  .about-changelog-body {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    color: hsl(var(--foreground) / 0.88);
    overflow-wrap: anywhere;
  }
  .about-changelog-body :deep(> :first-child) {
    margin-top: 0;
  }
  .about-changelog-body :deep(> :not(:first-child)) {
    margin-top: 0.7em;
  }
  .about-changelog-body :deep(p),
  .about-changelog-body :deep(h1),
  .about-changelog-body :deep(h2),
  .about-changelog-body :deep(h3),
  .about-changelog-body :deep(h4),
  .about-changelog-body :deep(h5),
  .about-changelog-body :deep(h6),
  .about-changelog-body :deep(ul),
  .about-changelog-body :deep(ol),
  .about-changelog-body :deep(blockquote),
  .about-changelog-body :deep(pre) {
    margin-bottom: 0;
  }
  .about-changelog-body :deep(h1),
  .about-changelog-body :deep(h2),
  .about-changelog-body :deep(h3),
  .about-changelog-body :deep(h4),
  .about-changelog-body :deep(h5),
  .about-changelog-body :deep(h6) {
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 600;
  }
  .about-changelog-body :deep(h1) {
    font-size: var(--font-size-title);
    line-height: var(--line-height-title);
  }
  .about-changelog-body :deep(ul),
  .about-changelog-body :deep(ol) {
    padding-left: 1.6em;
    list-style-position: outside;
  }
  .about-changelog-body :deep(ul) {
    list-style-type: disc;
  }
  .about-changelog-body :deep(ul ul) {
    list-style-type: circle;
  }
  .about-changelog-body :deep(ol) {
    list-style-type: decimal;
  }
  .about-changelog-body :deep(li + li),
  .about-changelog-body :deep(li > ul),
  .about-changelog-body :deep(li > ol) {
    margin-top: 0.25em;
  }
  .about-changelog-body :deep(blockquote) {
    margin-left: 0;
    padding-left: 0.8em;
    border-left: 2px solid hsl(var(--border));
    color: hsl(var(--muted-foreground));
  }
  .about-changelog-body :deep(pre) {
    max-width: 100%;
    overflow-x: auto;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    background: hsl(var(--muted));
    font-size: var(--font-size-caption);
    line-height: 1.5;
  }
  .about-changelog-body :deep(:not(pre) > code) {
    padding: 1px 4px;
    border-radius: 3px;
    background: hsl(var(--muted));
    font-size: 0.92em;
  }
  .about-changelog-body :deep(pre code) {
    padding: 0;
    background: transparent;
    font-size: inherit;
  }
  .about-changelog-body :deep(hr) {
    border: 0;
    border-top: 1px solid hsl(var(--border));
  }
  .about-changelog-body :deep(a) {
    color: hsl(var(--primary));
    text-decoration: underline;
    text-underline-offset: 2px;
  }
</style>

<style>
  .app-dialog.about-changelog-dialog {
    display: flex;
    flex-direction: column;
    width: min(560px, calc(100vw - 32px));
    max-height: min(76dvh, calc(100dvh - 48px));
    overflow: hidden;
  }
  .app-dialog.about-changelog-dialog > .dialog-heading {
    flex-shrink: 0;
    margin-bottom: 12px;
  }
</style>
