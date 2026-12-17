import { addDeviceAction } from "./actions.ts";
import { parseDeviceAddress } from "./shared.ts";
import { byId, state, t } from "./state.ts";
import type { DeviceEndpoint, HubDevice } from "./types.ts";

export function renderPreview(): void {
  const box = byId("origin-preview");
  const result = parseDeviceAddress(byId<HTMLInputElement>("input-origin").value);
  if (!result.ok && result.reason === "empty") {
    box.classList.add("hidden");
    return;
  }
  box.classList.remove("hidden");
  if (result.ok) {
    box.dataset.state = "ok";
    byId("origin-preview-title").textContent =
      result.mode === "lan" ? t("previewLan") : t("previewPublic");
    byId("origin-preview-code").textContent =
      result.mode === "gate" && result.serverDeviceId
        ? result.origin + " · " + result.serverDeviceId
        : result.origin;
  } else {
    box.dataset.state = "error";
    byId("origin-preview-title").textContent =
      result.reason === "missing_server_device_id" ? t("errPairingLink") : t("errInvalid");
    byId("origin-preview-code").textContent = "";
  }
}

export function setAddModalBusy(busy: boolean): void {
  state.addingDevice = Boolean(busy);
  byId<HTMLInputElement>("input-origin").disabled = state.addingDevice;
  byId<HTMLInputElement>("input-label").disabled = state.addingDevice;
  byId<HTMLButtonElement>("btn-add-scan-qr").disabled = state.addingDevice;
  byId<HTMLButtonElement>("btn-add-cancel").disabled = state.addingDevice;
  byId<HTMLButtonElement>("btn-add-save").disabled = state.addingDevice;
  byId("btn-add-save").textContent = state.addingDevice ? t("connecting") : t("save");
}

export function openAddModal(onCloseMenus: () => void): void {
  state.openMenuId = null;
  onCloseMenus();
  setAddModalBusy(false);
  byId<HTMLInputElement>("input-origin").value = "";
  byId<HTMLInputElement>("input-label").value = "";
  byId("origin-preview").classList.add("hidden");
  byId("modal-add").classList.remove("hidden");
  setTimeout(() => byId<HTMLInputElement>("input-origin").focus(), 40);
}

export function closeAddModal(force: boolean): void {
  if (state.addingDevice && !force) return;
  setAddModalBusy(false);
  byId("modal-add").classList.add("hidden");
}

export function showAddModalError(message: string): void {
  if (byId("modal-add").classList.contains("hidden")) {
    byId("modal-add").classList.remove("hidden");
  }
  const box = byId("origin-preview");
  box.classList.remove("hidden");
  box.dataset.state = "error";
  byId("origin-preview-title").textContent = message;
  byId("origin-preview-code").textContent = "";
}

export function submitAdd(callbacks: {
  onClearSwitchError: () => void;
  onInvalidAddress: (missingServerDeviceId: boolean) => void;
}): void {
  if (state.addingDevice) return;
  const rawOrigin = byId<HTMLInputElement>("input-origin").value.trim();
  const preview = parseDeviceAddress(rawOrigin);
  if (!preview.ok) {
    callbacks.onInvalidAddress(preview.reason === "missing_server_device_id");
    return;
  }
  const label = byId<HTMLInputElement>("input-label").value.trim();
  setAddModalBusy(true);
  state.switchError = null;
  callbacks.onClearSwitchError();
  addDeviceAction(rawOrigin, label);
}

export function openRenameModal(device: HubDevice): void {
  state.renamingId = device.id;
  const input = byId<HTMLInputElement>("rename-input");
  input.value = device.label || "";
  byId("rename-error").textContent = "";
  byId("rename-error").classList.add("hidden");
  byId("modal-rename").classList.remove("hidden");
  setTimeout(() => {
    input.focus();
    input.select();
  }, 30);
}

export function closeRenameModal(): void {
  state.renamingId = null;
  byId("rename-error").textContent = "";
  byId("rename-error").classList.add("hidden");
  byId("modal-rename").classList.add("hidden");
}

export function refreshDeleteModalCopy(): void {
  if (state.deletingEndpointId) {
    const channelLabel = state.deleteEndpointMode === "lan" ? t("lanTag") : t("publicTag");
    byId("delete-title").textContent = t("deleteEndpointTitle");
    byId("delete-body").textContent = t("deleteEndpointBody")
      .replace("{name}", state.deleteLabel || "")
      .replace("{channel}", channelLabel)
      .replace("{origin}", state.deleteOrigin || "");
    return;
  }
  byId("delete-title").textContent = t("deleteTitle");
  byId("delete-body").textContent = (
    state.deleteOrigin ? t("deleteBody") : t("deleteBodyNoOrigin")
  )
    .replace("{name}", state.deleteLabel || "")
    .replace("{origin}", state.deleteOrigin || "");
}

export function openDeleteModal(
  device: HubDevice,
  endpoint: DeviceEndpoint | null,
  displayOrigin: string,
): void {
  state.deletingId = device.id;
  state.deletingEndpointId = endpoint ? endpoint.id : null;
  state.deleteEndpointMode = endpoint ? endpoint.mode : "";
  state.deleteLabel = device.label || "";
  const deviceOrigins = Array.isArray(device.endpoints)
    ? device.endpoints
        .map((item) => item.origin)
        .filter(Boolean)
        .join(" / ")
    : "";
  state.deleteOrigin = displayOrigin || (endpoint ? endpoint.origin : deviceOrigins);
  refreshDeleteModalCopy();
  byId("modal-delete").classList.remove("hidden");
}

export function closeDeleteModal(): void {
  state.deletingId = null;
  state.deletingEndpointId = null;
  state.deleteEndpointMode = "";
  byId("modal-delete").classList.add("hidden");
}

function formatVersionTag(version: string | null | undefined): string {
  const trimmed = (version || "").trim();
  if (!trimmed) return "";
  return /^v/i.test(trimmed) ? "v" + trimmed.slice(1) : "v" + trimmed;
}

function renderChangelogBlocks(container: HTMLElement, markdown: string): void {
  container.textContent = "";
  const lines = markdown.replace(/\r\n?/g, "\n").split("\n");
  let listEl: HTMLUListElement | null = null;
  let paragraphLines: string[] = [];

  const flushParagraph = (): void => {
    if (!paragraphLines.length) return;
    const p = document.createElement("p");
    p.textContent = paragraphLines.join("\n");
    container.appendChild(p);
    paragraphLines = [];
  };

  for (const rawLine of lines) {
    const trimmed = rawLine.trim();
    if (!trimmed) {
      flushParagraph();
      listEl = null;
      continue;
    }
    const headingMatch = /^#{1,6}\s+(.+)$/.exec(trimmed);
    if (headingMatch) {
      flushParagraph();
      listEl = null;
      const heading = document.createElement("h3");
      heading.textContent = headingMatch[1].trim();
      container.appendChild(heading);
      continue;
    }
    const listMatch = /^[-*+]\s+(.+)$/.exec(trimmed);
    if (listMatch) {
      flushParagraph();
      if (!listEl) {
        listEl = document.createElement("ul");
        container.appendChild(listEl);
      }
      const item = document.createElement("li");
      item.textContent = listMatch[1].trim();
      listEl.appendChild(item);
      continue;
    }
    listEl = null;
    paragraphLines.push(trimmed);
  }
  flushParagraph();
}

export function refreshChangelogModalCopy(): void {
  const snap = state.appUpdate;
  const notes = snap && snap.releaseNotes ? snap.releaseNotes.trim() : "";
  if (!notes) {
    closeChangelogModal();
    return;
  }
  const latestVer = formatVersionTag((snap && (snap.latestVersion || snap.releaseTag)) || "");
  byId("changelog-title").textContent = latestVer
    ? t("updateChangelogTitleVersion").replace("{version}", latestVer)
    : t("updateChangelogTitle");
  renderChangelogBlocks(byId("changelog-body"), notes);
}

export function openChangelogModal(): void {
  const snap = state.appUpdate;
  if (!snap || !snap.releaseNotes || !snap.releaseNotes.trim()) {
    return;
  }
  refreshChangelogModalCopy();
  byId("modal-changelog").classList.remove("hidden");
}

export function closeChangelogModal(): void {
  byId("modal-changelog").classList.add("hidden");
}
