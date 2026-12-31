import {
  closeHubAction,
  deleteDeviceOrEndpointAction,
  mapDeviceActionErrorMessage,
  openGithubAction,
  renameDeviceAction,
  retryNoticeAction,
  savePreferences,
  scanQrAction,
  setBackgroundKeepAliveAction,
} from "./actions.ts";
import { detectSystemLocale, normalizeLanguage, normalizeTheme } from "./i18n.ts";
import {
  renderDeviceList,
  renderNoticeBanner,
  renderSwitchErrorBanner,
  updateEndpointCardStatus,
} from "./renderDevices.ts";
import {
  closeAddModal,
  closeChangelogModal,
  closeDeleteModal,
  closeRenameModal,
  openAddModal,
  refreshChangelogModalCopy,
  refreshDeleteModalCopy,
  renderPreview,
  setAddModalBusy,
  showAddModalError,
  submitAdd,
} from "./renderModals.ts";
import {
  isDeviceLabelDirty,
  renderSettingsView,
  renderUpdateSection,
  setDeviceLabelFeedback,
  syncDeviceLabelInputFromState,
  updateDeviceLabelControls,
} from "./renderSettings.ts";
import { hasActionableUpdate } from "./shared.ts";
import {
  applyClientPreferencesPayload,
  applyDeviceStateUpdate,
  applyEndpointStatusUpdate,
  applyHubPayload,
  applyThemeAttribute,
  applyUpdateSnapshot,
  byId,
  getLastRenderedView,
  initSystemThemeListener,
  setLastRenderedView,
  state,
  t,
} from "./state.ts";

function applyStaticCopy(): void {
  document.documentElement.lang = state.locale;
  byId("btn-back-text").textContent = t("back");
  byId("btn-notice-dismiss").setAttribute("aria-label", t("closeLabel"));
  byId("btn-switch-error-close").setAttribute("aria-label", t("closeLabel"));
  const searchInput = byId<HTMLInputElement>("input-device-search");
  searchInput.placeholder = t("searchDevicesPlaceholder");
  searchInput.setAttribute("aria-label", t("searchDevices"));
  byId("btn-clear-device-search").setAttribute("aria-label", t("clearDeviceSearch"));
  byId("btn-list-add-text").textContent = t("addDevice");
  byId("btn-list-scan-qr-text").textContent = t("scanQr");
  byId("btn-list-scan-qr").setAttribute("aria-label", t("scanQrAriaLabel"));
  byId("btn-add-scan-qr-text").textContent = t("scanQr");
  byId("btn-add-scan-qr").setAttribute("aria-label", t("scanQrAriaLabel"));
  byId("add-title").textContent = t("titleAdd");
  byId("label-origin").textContent = t("labelOrigin");
  byId<HTMLInputElement>("input-origin").placeholder = t("originPlaceholder");
  byId("origin-hint").textContent = t("originHint");
  byId("label-name").textContent = t("labelName");
  byId<HTMLInputElement>("input-label").placeholder = t("namePlaceholder");
  byId("btn-add-save").textContent = state.addingDevice ? t("connecting") : t("save");
  byId("btn-add-cancel").textContent = t("cancel");
  byId("rename-title").textContent = t("renameTitle");
  byId("rename-field-label").textContent = t("renameField");
  byId("btn-rename-cancel").textContent = t("cancel");
  byId("btn-rename-save").textContent = t("save");
  byId("btn-delete-cancel").textContent = t("cancel");
  byId("btn-delete-confirm").textContent = t("confirmDelete");
  byId("btn-changelog-close").setAttribute("aria-label", t("closeLabel"));

  byId("settings-appearance-title").textContent = t("appearanceTitle");
  byId("theme-group").setAttribute("aria-label", t("appearanceTitle"));
  byId("theme-opt-system").textContent = t("themeSystem");
  byId("theme-opt-light").textContent = t("themeLight");
  byId("theme-opt-dark").textContent = t("themeDark");

  byId("settings-language-title").textContent = t("languageTitle");
  byId("language-group").setAttribute("aria-label", t("languageTitle"));
  byId("lang-opt-system").textContent = t("languageSystem");

  byId("settings-autoread-title").textContent = t("autoReadTitle");
  byId("auto-read-label").textContent = t("autoReadEnable");
  byId("auto-read-hint").textContent = t("autoReadHint");

  byId("settings-keepalive-title").textContent = t("keepAliveTitle");
  byId("background-keepalive-label").textContent = t("keepAliveEnable");
  byId("background-keepalive-hint").textContent = t("keepAliveHint");

  byId("settings-devicelabel-title").textContent = t("deviceLabelTitle");
  byId<HTMLInputElement>("input-device-label").placeholder =
    state.defaultDeviceLabel || "Conflua Android";
  byId("btn-clear-device-label").setAttribute("aria-label", t("clearDeviceLabel"));
  byId("btn-save-device-label").textContent = t("save");
  byId("device-label-hint").textContent = t("deviceLabelHint");

  byId("settings-about-title").textContent = t("aboutTitle");
  byId("about-version-label").textContent = t("versionLabel");
  byId("btn-open-github").setAttribute("aria-label", t("githubRepoLabel"));
}

function renderHeader(): void {
  const inSettings = state.view === "settings";
  byId("bar-title").textContent = inSettings ? t("titleSettings") : t("titleConnections");

  const showBack = inSettings || state.canReturn;
  const showSettingsGear = !inSettings && !state.canReturn;

  byId("btn-back").classList.toggle("hidden", !showBack);
  byId("btn-open-settings").classList.toggle("hidden", !showSettingsGear);

  const hasUpdate = hasActionableUpdate(state.appUpdate);
  byId("settings-update-dot").classList.toggle("hidden", !hasUpdate);
  const gearLabel = hasUpdate
    ? t("settingsLabel") + " (" + t("updateBadgeHint") + ")"
    : t("settingsLabel");
  const gearBtn = byId("btn-open-settings");
  gearBtn.setAttribute("aria-label", gearLabel);
  gearBtn.title = gearLabel;
}

function renderViewsVisibility(): void {
  const inSettings = state.view === "settings";
  const connectionsEl = byId("view-connections");
  const settingsEl = byId("view-settings");
  const prevView = getLastRenderedView();
  const changed = prevView !== null && prevView !== state.view;
  setLastRenderedView(state.view);

  connectionsEl.classList.toggle("hidden", inSettings);
  settingsEl.classList.toggle("hidden", !inSettings);
  connectionsEl.classList.remove("view-entering");
  settingsEl.classList.remove("view-entering");

  if (changed) {
    const targetEl = inSettings ? settingsEl : connectionsEl;
    const expectedView = state.view;
    requestAnimationFrame(() => {
      if (state.view === expectedView) {
        targetEl.classList.add("view-entering");
      }
    });
    window.scrollTo(0, 0);
  }
}

function renderAll(): void {
  applyStaticCopy();
  renderHeader();
  renderViewsVisibility();
  renderNoticeBanner();
  renderSwitchErrorBanner();
  renderDeviceList();
  renderSettingsView();
  if (!byId("modal-add").classList.contains("hidden")) {
    renderPreview();
  }
  if (!byId("modal-delete").classList.contains("hidden") && state.deletingId) {
    refreshDeleteModalCopy();
  }
  if (!byId("modal-changelog").classList.contains("hidden")) {
    refreshChangelogModalCopy();
  }
}

function registerWindowHooks(): void {
  window.applyClientPreferences = function (prefs) {
    if (!prefs || typeof prefs !== "object") return;
    const wasDirty = isDeviceLabelDirty();
    const { deviceLabelUpdated } = applyClientPreferencesPayload(prefs);
    if (deviceLabelUpdated && !wasDirty) {
      syncDeviceLabelInputFromState();
    }
    renderAll();
  };

  window.showHub = function (payload) {
    if (!payload || typeof payload !== "object") return;
    if (state.deviceLabelFeedbackTimer) {
      clearTimeout(state.deviceLabelFeedbackTimer);
      state.deviceLabelFeedbackTimer = null;
    }
    applyHubPayload(payload, mapDeviceActionErrorMessage);
    byId<HTMLInputElement>("input-device-search").value = "";
    byId("btn-clear-device-search").classList.add("hidden");
    closeAddModal(true);
    closeRenameModal();
    closeDeleteModal();
    closeChangelogModal();
    syncDeviceLabelInputFromState();
    renderAll();
  };

  window.updateDeviceState = function (devices, activeDeviceId, activeEndpointId) {
    applyDeviceStateUpdate(devices, activeDeviceId, activeEndpointId);
    renderNoticeBanner();
    renderDeviceList();
  };

  window.updateEndpointStatus = function (endpointId, status) {
    if (applyEndpointStatusUpdate(endpointId, status)) {
      updateEndpointCardStatus(endpointId);
    }
  };

  window.showDeviceActionResult = function (detail) {
    if (detail && detail.shellInfo) {
      applyDeviceStateUpdate(
        detail.shellInfo.devices,
        detail.shellInfo.activeDeviceId,
        detail.shellInfo.activeEndpointId,
      );
    }
    const actionEndpointId =
      (detail && detail.endpoint && typeof detail.endpoint.id === "string" && detail.endpoint.id) ||
      state.switchingEndpointId ||
      "";
    if (actionEndpointId && detail) {
      if (!detail.ok || detail.reachable === false) {
        state.endpointStatuses[actionEndpointId] = "offline";
      } else {
        state.endpointStatuses[actionEndpointId] = "online";
      }
    }
    state.switchingId = null;
    state.switchingEndpointId = null;
    state.refreshingDeviceId = null;
    state.refreshingEndpointId = null;
    if (detail && detail.action === "add") {
      setAddModalBusy(false);
      if (!detail.ok) {
        const nextMessage = mapDeviceActionErrorMessage(detail.error, detail.message);
        showAddModalError(nextMessage);
        state.switchError = null;
        renderDeviceList();
        renderSwitchErrorBanner();
        byId<HTMLInputElement>("input-origin").focus();
        return;
      }
      closeAddModal(true);
      state.switchError = null;
      state.notice = null;
      renderAll();
      return;
    }
    if (detail && !detail.ok) {
      const nextMessage = mapDeviceActionErrorMessage(detail.error, detail.message);
      const detailDeviceId =
        detail.device && typeof detail.device.id === "string" ? detail.device.id : "";
      const detailDeviceLabel =
        detail.device && typeof detail.device.label === "string"
          ? detail.device.label.trim()
          : "";
      if (state.notice && (!detailDeviceId || detailDeviceId === state.notice.deviceId)) {
        state.notice = {
          ...state.notice,
          deviceLabel: detailDeviceLabel || state.notice.deviceLabel,
          errorCode: typeof detail.error === "string" ? detail.error : state.notice.errorCode,
          message: nextMessage,
          permissionDenied: detail.error === "local_network_permission_denied",
          retryable: true,
        };
        state.switchError = null;
      } else if (detailDeviceId) {
        state.notice = {
          deviceId: detailDeviceId,
          deviceLabel: detailDeviceLabel,
          origin: detail.endpoint?.origin || "",
          errorCode: typeof detail.error === "string" ? detail.error : "unreachable",
          message: nextMessage,
          permissionDenied: detail.error === "local_network_permission_denied",
          retryable: true,
        };
        state.switchError = null;
      } else {
        state.notice = null;
        state.switchError = {
          tone: "error",
          message: nextMessage,
          origin: "",
        };
      }
    } else {
      state.switchError = null;
      state.notice = null;
    }
    renderAll();
  };

  window.setDeviceActionPending = function (deviceId) {
    state.switchingId = deviceId || null;
    if (!deviceId) {
      state.switchingEndpointId = null;
    }
    state.refreshingDeviceId = null;
    state.refreshingEndpointId = null;
    state.switchError = null;
    renderSwitchErrorBanner();
    renderDeviceList();
  };

  window.setDeviceRefreshing = function (deviceId, endpointId) {
    const nextDeviceId =
      typeof deviceId === "string" && deviceId.trim() ? deviceId.trim() : null;
    const nextEndpointId =
      nextDeviceId && typeof endpointId === "string" && endpointId.trim()
        ? endpointId.trim()
        : null;
    state.refreshingDeviceId = nextDeviceId;
    state.refreshingEndpointId = nextEndpointId;
    if (nextDeviceId) {
      state.openMenuId = null;
      state.switchError = null;
    }
    renderSwitchErrorBanner();
    renderDeviceList();
  };

  window.showInvalidDeviceAddress = function (missingServerDeviceId) {
    setAddModalBusy(false);
    if (state.view !== "connections") {
      state.view = "connections";
      state.enteredSettingsFromConnections = false;
      renderAll();
    }
    showAddModalError(missingServerDeviceId ? t("errPairingLink") : t("errInvalid"));
    byId<HTMLInputElement>("input-origin").focus();
  };

  window.applyScannedDeviceAddress = function (address) {
    setAddModalBusy(false);
    state.openMenuId = null;
    closeRenameModal();
    closeDeleteModal();
    closeChangelogModal();
    if (state.view !== "connections") {
      state.view = "connections";
      state.enteredSettingsFromConnections = false;
    }
    const modalAdd = byId("modal-add");
    if (modalAdd.classList.contains("hidden")) {
      byId<HTMLInputElement>("input-label").value = "";
      modalAdd.classList.remove("hidden");
    }
    byId<HTMLInputElement>("input-origin").value =
      typeof address === "string" ? address.trim() : "";
    renderAll();
    submitAdd({
      onClearSwitchError: renderSwitchErrorBanner,
      onInvalidAddress: (missingServerDeviceId) =>
        window.showInvalidDeviceAddress(missingServerDeviceId),
    });
  };

  window.showQrScanError = function (code, message) {
    setAddModalBusy(false);
    state.openMenuId = null;
    closeRenameModal();
    closeDeleteModal();
    closeChangelogModal();
    if (state.view !== "connections") {
      state.view = "connections";
      state.enteredSettingsFromConnections = false;
    }
    const modalAdd = byId("modal-add");
    if (modalAdd.classList.contains("hidden")) {
      byId<HTMLInputElement>("input-origin").value = "";
      byId<HTMLInputElement>("input-label").value = "";
      modalAdd.classList.remove("hidden");
    }
    renderAll();
    const trimmedMessage = typeof message === "string" ? message.trim() : "";
    let resolved = trimmedMessage;
    if (!resolved) {
      if (code === "camera_permission_denied") resolved = t("qrScanPermissionDenied");
      else if (code === "camera_unavailable") resolved = t("qrScanCameraUnavailable");
      else if (code === "missing_server_device_id") resolved = t("errPairingLink");
      else resolved = t("qrScanErrorGeneric");
    }
    showAddModalError(resolved);
    byId<HTMLInputElement>("input-origin").focus();
  };

  window.updateAppUpdateState = function (snapshot) {
    applyUpdateSnapshot(snapshot);
    renderHeader();
    renderUpdateSection();
  };

  window.__confluaPanelBack = function () {
    if (!byId("modal-changelog").classList.contains("hidden")) {
      closeChangelogModal();
      return true;
    }
    if (!byId("modal-delete").classList.contains("hidden")) {
      closeDeleteModal();
      return true;
    }
    if (!byId("modal-rename").classList.contains("hidden")) {
      closeRenameModal();
      return true;
    }
    if (!byId("modal-add").classList.contains("hidden")) {
      if (!state.addingDevice) {
        closeAddModal(false);
      }
      return true;
    }
    if (state.openMenuId !== null) {
      state.openMenuId = null;
      renderDeviceList();
      return true;
    }
    if (state.view === "settings" && (state.enteredSettingsFromConnections || !state.canReturn)) {
      state.view = "connections";
      state.enteredSettingsFromConnections = false;
      renderAll();
      return true;
    }
    return false;
  };
}

function bindEventListeners(): void {
  document.addEventListener("click", () => {
    if (state.openMenuId !== null) {
      state.openMenuId = null;
      renderDeviceList();
    }
  });

  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      window.__confluaPanelBack();
    }
  });

  byId("btn-back").addEventListener("click", () => {
    if (state.view === "settings") {
      if (state.enteredSettingsFromConnections || !state.canReturn) {
        state.view = "connections";
        state.enteredSettingsFromConnections = false;
        renderAll();
      } else {
        closeHubAction();
      }
      return;
    }
    if (state.canReturn) {
      closeHubAction();
    }
  });

  byId("btn-open-settings").addEventListener("click", () => {
    state.openMenuId = null;
    state.view = "settings";
    state.enteredSettingsFromConnections = true;
    renderAll();
  });

  byId("btn-notice-retry").addEventListener("click", retryNoticeAction);

  byId("btn-notice-dismiss").addEventListener("click", () => {
    state.notice = null;
    renderNoticeBanner();
  });

  byId("btn-switch-error-close").addEventListener("click", () => {
    state.switchError = null;
    renderSwitchErrorBanner();
  });

  const searchInput = byId<HTMLInputElement>("input-device-search");
  searchInput.addEventListener("input", () => {
    state.searchQuery = searchInput.value;
    byId("btn-clear-device-search").classList.toggle("hidden", !state.searchQuery.length);
    renderDeviceList();
  });

  byId("btn-clear-device-search").addEventListener("click", () => {
    state.searchQuery = "";
    searchInput.value = "";
    byId("btn-clear-device-search").classList.add("hidden");
    renderDeviceList();
    searchInput.focus();
  });

  byId("btn-list-scan-qr").addEventListener("click", (e) => {
    e.stopPropagation();
    state.openMenuId = null;
    scanQrAction();
  });

  byId("btn-list-add").addEventListener("click", (e) => {
    e.stopPropagation();
    openAddModal(renderDeviceList);
  });

  byId("btn-add-scan-qr").addEventListener("click", (e) => {
    e.stopPropagation();
    if (!state.addingDevice) {
      scanQrAction();
    }
  });

  byId("btn-add-cancel").addEventListener("click", () => closeAddModal(false));
  byId("modal-add").addEventListener("click", (e) => {
    if (e.target === byId("modal-add")) closeAddModal(false);
  });
  byId("modal-rename").addEventListener("click", (e) => {
    if (e.target === byId("modal-rename")) closeRenameModal();
  });
  byId("modal-delete").addEventListener("click", (e) => {
    if (e.target === byId("modal-delete")) closeDeleteModal();
  });
  byId("modal-changelog").addEventListener("click", (e) => {
    if (e.target === byId("modal-changelog")) closeChangelogModal();
  });
  byId("btn-changelog-close").addEventListener("click", closeChangelogModal);

  byId("input-origin").addEventListener("input", renderPreview);
  byId("add-form").addEventListener("submit", (e) => {
    e.preventDefault();
    submitAdd({
      onClearSwitchError: renderSwitchErrorBanner,
      onInvalidAddress: (missingServerDeviceId) =>
        window.showInvalidDeviceAddress(missingServerDeviceId),
    });
  });

  byId("btn-rename-cancel").addEventListener("click", closeRenameModal);
  const renameInput = byId<HTMLInputElement>("rename-input");
  renameInput.addEventListener("input", () => {
    byId("rename-error").textContent = "";
    byId("rename-error").classList.add("hidden");
  });
  byId("rename-form").addEventListener("submit", (e) => {
    e.preventDefault();
    const nextLabel = renameInput.value.trim();
    if (!state.renamingId) return;
    if (!nextLabel) {
      byId("rename-error").textContent = t("errRequiredName");
      byId("rename-error").classList.remove("hidden");
      renameInput.focus();
      return;
    }
    const id = state.renamingId;
    closeRenameModal();
    renameDeviceAction(id, nextLabel);
  });

  byId("btn-delete-cancel").addEventListener("click", closeDeleteModal);
  byId("btn-delete-confirm").addEventListener("click", () => {
    if (!state.deletingId) return;
    const id = state.deletingId;
    const endpointId = state.deletingEndpointId;
    closeDeleteModal();
    deleteDeviceOrEndpointAction(id, endpointId);
  });

  // Settings view interactions
  for (const btn of document.querySelectorAll<HTMLElement>("[data-theme-value]")) {
    btn.addEventListener("click", () => {
      const nextTheme = normalizeTheme(btn.dataset.themeValue);
      if (nextTheme === state.theme) return;
      state.theme = nextTheme;
      applyThemeAttribute();
      renderSettingsView();
      savePreferences();
    });
  }

  for (const btn of document.querySelectorAll<HTMLElement>("[data-lang-value]")) {
    btn.addEventListener("click", () => {
      const nextLang = normalizeLanguage(btn.dataset.langValue);
      if (nextLang === state.language) return;
      state.language = nextLang;
      state.locale =
        nextLang === "system" ? state.systemLocale || detectSystemLocale() : nextLang;
      renderAll();
      savePreferences();
    });
  }

  byId("btn-auto-read").addEventListener("click", () => {
    state.autoReadAloud = !state.autoReadAloud;
    renderSettingsView();
    savePreferences();
  });

  byId("btn-background-keepalive").addEventListener("click", () => {
    const next = !state.backgroundKeepAlive;
    state.backgroundKeepAlive = next;
    renderSettingsView();
    setBackgroundKeepAliveAction(next);
  });

  const deviceLabelInput = byId<HTMLInputElement>("input-device-label");
  deviceLabelInput.addEventListener("input", () => {
    setDeviceLabelFeedback(null, null);
    updateDeviceLabelControls();
  });

  byId("btn-clear-device-label").addEventListener("click", () => {
    deviceLabelInput.value = "";
    setDeviceLabelFeedback(null, null);
    updateDeviceLabelControls();
    deviceLabelInput.focus();
  });

  byId("device-label-form").addEventListener("submit", (e) => {
    e.preventDefault();
    const raw = deviceLabelInput.value;
    if (/[\u0000-\u001f\u007f]/.test(raw)) {
      setDeviceLabelFeedback("error", "deviceLabelControlChars");
      deviceLabelInput.focus();
      return;
    }
    const next = raw.trim().slice(0, 64);
    if (next === (state.deviceLabel || "")) {
      updateDeviceLabelControls();
      return;
    }
    state.deviceLabel = next;
    deviceLabelInput.value = next;
    updateDeviceLabelControls();
    setDeviceLabelFeedback("ok", next ? "deviceLabelSaved" : "deviceLabelReset");
    savePreferences();
  });

  byId("btn-open-github").addEventListener("click", openGithubAction);
}

initSystemThemeListener();
registerWindowHooks();
bindEventListeners();
