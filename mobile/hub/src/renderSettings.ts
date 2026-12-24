import {
  cancelUpdateDownloadAction,
  checkForUpdateAction,
  downloadUpdateAction,
  installUpdateAction,
  mapUpdateErrorMessage,
} from "./actions.ts";
import type { TextKey } from "./i18n.ts";
import { closeChangelogModal, openChangelogModal } from "./renderModals.ts";
import { byId, state, t } from "./state.ts";

export function formatAppVersion(version: string | null | undefined): string {
  const trimmed = (version || "").trim();
  if (!trimmed) return "";
  return /^v/i.test(trimmed) ? "v" + trimmed.slice(1) : "v" + trimmed;
}

export function formatBytes(bytes: number | null | undefined): string {
  if (typeof bytes !== "number" || !Number.isFinite(bytes) || bytes < 0) return "";
  if (bytes < 1024) return bytes + " B";
  if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(1) + " KB";
  return (bytes / (1024 * 1024)).toFixed(1) + " MB";
}

export function isDeviceLabelDirty(): boolean {
  return byId<HTMLInputElement>("input-device-label").value.trim() !== (state.deviceLabel || "");
}

export function syncDeviceLabelInputFromState(): void {
  byId<HTMLInputElement>("input-device-label").value = state.deviceLabel || "";
  updateDeviceLabelControls();
}

export function updateDeviceLabelControls(): void {
  const input = byId<HTMLInputElement>("input-device-label");
  const hasText = input.value.length > 0;
  byId("btn-clear-device-label").classList.toggle("hidden", !hasText);
  byId<HTMLButtonElement>("btn-save-device-label").disabled = !isDeviceLabelDirty();
}

export function setDeviceLabelFeedback(
  kind: "error" | "ok" | null,
  key: TextKey | null,
): void {
  if (state.deviceLabelFeedbackTimer) {
    clearTimeout(state.deviceLabelFeedbackTimer);
    state.deviceLabelFeedbackTimer = null;
  }
  state.deviceLabelFeedback = kind && key ? { kind, key } : null;
  renderDeviceLabelFeedback();
  if (kind === "ok") {
    state.deviceLabelFeedbackTimer = setTimeout(() => {
      state.deviceLabelFeedback = null;
      renderDeviceLabelFeedback();
    }, 3000);
  }
}

export function renderDeviceLabelFeedback(): void {
  const errEl = byId("device-label-error");
  const okEl = byId("device-label-status");
  const input = byId<HTMLInputElement>("input-device-label");
  if (state.deviceLabelFeedback && state.deviceLabelFeedback.kind === "error") {
    errEl.textContent = t(state.deviceLabelFeedback.key);
    errEl.classList.remove("hidden");
    okEl.classList.add("hidden");
    input.classList.add("is-invalid");
  } else if (state.deviceLabelFeedback && state.deviceLabelFeedback.kind === "ok") {
    okEl.textContent = t(state.deviceLabelFeedback.key);
    okEl.classList.remove("hidden");
    errEl.classList.add("hidden");
    input.classList.remove("is-invalid");
  } else {
    errEl.textContent = "";
    errEl.classList.add("hidden");
    okEl.textContent = "";
    okEl.classList.add("hidden");
    input.classList.remove("is-invalid");
  }
}

function makeActionBtn(label: string, onClick: () => void): HTMLButtonElement {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "update-link-btn";
  btn.textContent = label;
  btn.addEventListener("click", onClick);
  return btn;
}

export function renderUpdateSection(): void {
  const snap = state.appUpdate;
  const card = byId("update-card");
  const statusEl = byId("update-status-text");
  const trackEl = byId("update-progress-track");
  const fillEl = byId("update-progress-fill");
  const subEl = byId("update-sub-text");
  const actionsEl = byId("update-actions");

  const ver = formatAppVersion(state.appVersion || (snap && snap.currentVersion) || "");
  byId("about-version-value").textContent = ver || t("versionUnavailable");

  delete card.dataset.tone;
  trackEl.classList.add("hidden");
  subEl.classList.add("hidden");
  subEl.textContent = "";
  actionsEl.textContent = "";

  const status = snap ? snap.status : "idle";
  const latestVer = formatAppVersion((snap && (snap.latestVersion || snap.releaseTag)) || "");

  if (!snap || !snap.releaseNotes || !snap.releaseNotes.trim()) {
    closeChangelogModal();
  }

  if (status === "checking") {
    statusEl.textContent = t("updateChecking");
    return;
  }
  if (status === "up_to_date") {
    statusEl.textContent = t("updateUpToDate");
    actionsEl.appendChild(makeActionBtn(t("updateCheckBtn"), checkForUpdateAction));
    return;
  }
  if (status === "available") {
    statusEl.textContent = t("updateAvailable").replace("{version}", latestVer || "");
    actionsEl.appendChild(makeActionBtn(t("updateDownloadBtn"), downloadUpdateAction));
    if (snap && snap.releaseNotes && snap.releaseNotes.trim()) {
      actionsEl.appendChild(makeActionBtn(t("updateViewChangelogBtn"), openChangelogModal));
    }
    return;
  }
  if (status === "downloading") {
    const pct = snap && typeof snap.progress === "number" ? snap.progress : null;
    if (pct !== null) {
      statusEl.textContent = t("updateDownloadingPercent").replace("{percent}", String(pct));
      trackEl.classList.remove("hidden");
      trackEl.setAttribute("aria-valuenow", String(pct));
      fillEl.style.width = pct + "%";
    } else {
      statusEl.textContent = latestVer
        ? t("updateDownloadingVersion").replace("{version}", latestVer)
        : t("updateDownloading");
      trackEl.classList.remove("hidden");
      trackEl.setAttribute("aria-valuenow", "0");
      fillEl.style.width = "15%";
    }
    if (snap && snap.downloadedBytes > 0) {
      const dlText = formatBytes(snap.downloadedBytes);
      const totalText = snap.totalBytes ? " / " + formatBytes(snap.totalBytes) : "";
      subEl.textContent = dlText + totalText;
      subEl.classList.remove("hidden");
    }
    actionsEl.appendChild(makeActionBtn(t("cancel"), cancelUpdateDownloadAction));
    return;
  }
  if (status === "verifying") {
    statusEl.textContent = t("updateVerifying");
    trackEl.classList.remove("hidden");
    trackEl.setAttribute("aria-valuenow", "100");
    fillEl.style.width = "100%";
    return;
  }
  if (status === "permission_required") {
    statusEl.textContent = t("updatePermissionRequired").replace("{version}", latestVer || "");
    subEl.textContent = t("updatePermissionHint");
    subEl.classList.remove("hidden");
    actionsEl.appendChild(makeActionBtn(t("updateAuthorizeInstallBtn"), installUpdateAction));
    return;
  }
  if (status === "ready_to_install") {
    statusEl.textContent = t("updateReadyToInstall").replace("{version}", latestVer || "");
    actionsEl.appendChild(makeActionBtn(t("updateInstallBtn"), installUpdateAction));
    return;
  }
  if (status === "installing") {
    statusEl.textContent = t("updateInstalling");
    actionsEl.appendChild(makeActionBtn(t("updateInstallBtn"), installUpdateAction));
    return;
  }
  if (status === "error") {
    card.dataset.tone = "error";
    statusEl.textContent = mapUpdateErrorMessage(snap);
    const canRetryDownload = Boolean(
      snap &&
        snap.latestVersion &&
        (snap.errorCode === "download_failed" ||
          snap.errorCode === "download_interrupted" ||
          snap.errorCode === "network_error" ||
          snap.errorCode === "timeout" ||
          snap.errorCode === "verification_failed" ||
          snap.errorCode === "download_missing" ||
          snap.errorCode === "storage_error"),
    );
    if (canRetryDownload) {
      actionsEl.appendChild(makeActionBtn(t("updateRetryBtn"), downloadUpdateAction));
      actionsEl.appendChild(makeActionBtn(t("updateCheckBtn"), checkForUpdateAction));
    } else {
      actionsEl.appendChild(makeActionBtn(t("updateCheckBtn"), checkForUpdateAction));
    }
    return;
  }

  statusEl.textContent = t("updateIdle");
  actionsEl.appendChild(makeActionBtn(t("updateCheckBtn"), checkForUpdateAction));
}

export function renderSettingsView(): void {
  for (const btn of document.querySelectorAll<HTMLElement>("[data-theme-value]")) {
    const checked = btn.dataset.themeValue === state.theme;
    btn.setAttribute("aria-checked", checked ? "true" : "false");
  }
  for (const btn of document.querySelectorAll<HTMLElement>("[data-lang-value]")) {
    const checked = btn.dataset.langValue === state.language;
    btn.setAttribute("aria-checked", checked ? "true" : "false");
  }
  const autoBtn = byId("btn-auto-read");
  autoBtn.setAttribute("aria-checked", state.autoReadAloud ? "true" : "false");
  const keepAliveBtn = byId("btn-background-keepalive");
  keepAliveBtn.setAttribute("aria-checked", state.backgroundKeepAlive ? "true" : "false");
  updateDeviceLabelControls();
  renderDeviceLabelFeedback();
  renderUpdateSection();
}
