import { connectEndpointAction, refreshEndpointAction } from "./actions.ts";
import {
  createCopyIcon,
  createEditIcon,
  createGlobeIcon,
  createLanIcon,
  createMoreIcon,
  createRefreshIcon,
  createTrashIcon,
} from "./icons.ts";
import { openDeleteModal, openRenameModal } from "./renderModals.ts";
import { copyText, formatCompactOrigin, resolveEndpointShareUrl } from "./shared.ts";
import { byId, state, t } from "./state.ts";
import type { DeviceEndpoint, EndpointLiveStatus, HubDevice, HubNotice } from "./types.ts";

interface EndpointRowState {
  rowKey: string;
  active: boolean;
  switching: boolean;
  refreshing: boolean;
  menuOpen: boolean;
  liveStatus: EndpointLiveStatus | undefined;
}

interface FlatEndpointItem {
  device: HubDevice;
  endpoint: DeviceEndpoint;
  totalEndpoints: number;
}

let toastTimer: ReturnType<typeof setTimeout> | null = null;

function showHubToast(message: string, tone: "info" | "error" = "info"): void {
  const toast = document.getElementById("hub-toast");
  if (!toast) return;
  toast.textContent = message;
  if (tone === "error") {
    toast.dataset.tone = "error";
  } else {
    delete toast.dataset.tone;
  }
  toast.classList.remove("hidden");
  if (toastTimer !== null) {
    clearTimeout(toastTimer);
  }
  toastTimer = setTimeout(() => {
    toast.classList.add("hidden");
    toastTimer = null;
  }, 1800);
}

function resolveNoticeDeviceName(notice: HubNotice | null): string {
  if (!notice) return "";
  if (notice.deviceId) {
    const matched = state.devices.find((d) => d.id === notice.deviceId);
    if (matched && matched.label && !/^https?:\/\//i.test(matched.label.trim())) {
      return matched.label.trim();
    }
  }
  const raw = (notice.deviceLabel || "").trim();
  if (raw && !/^https?:\/\//i.test(raw)) {
    return raw;
  }
  return "";
}

export function renderNoticeBanner(): void {
  const banner = byId("notice-banner");
  const notice = state.notice;
  if (!notice) {
    banner.classList.add("hidden");
    return;
  }
  banner.classList.remove("hidden");
  const retryable = notice.retryable !== false;
  const retryBtn = byId("btn-notice-retry");
  retryBtn.classList.toggle("hidden", !retryable);
  retryBtn.textContent = notice.permissionDenied ? t("offlineRetryPerm") : t("offlineRetry");

  if (notice.permissionDenied) {
    byId("notice-message").textContent = t("errPermissionDenied") + (retryable ? " " : "");
    return;
  }

  const deviceName = resolveNoticeDeviceName(notice);
  if (deviceName) {
    const key = retryable ? "unreachableNotice" : "unreachableNoticeNoRetry";
    byId("notice-message").textContent = t(key).replace("{name}", deviceName);
  } else {
    const key = retryable ? "unreachableNoticeGeneric" : "unreachableNoticeGenericNoRetry";
    byId("notice-message").textContent = t(key);
  }
}

export function renderSwitchErrorBanner(): void {
  const banner = byId("switch-error-banner");
  if (!state.switchError || !state.switchError.message) {
    banner.classList.add("hidden");
    delete banner.dataset.tone;
    return;
  }
  banner.classList.remove("hidden");
  if (state.switchError.tone === "info") {
    banner.dataset.tone = "info";
  } else {
    delete banner.dataset.tone;
  }
  byId("switch-error-message").textContent = state.switchError.message;
  byId("switch-error-origin").textContent = state.switchError.origin || "";
}

function menuItem(
  label: string,
  icon: SVGSVGElement,
  action: () => void,
  danger = false,
  disabled = false,
): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "row-menu-item" + (danger ? " is-danger" : "");
  button.setAttribute("role", "menuitem");
  button.appendChild(icon);
  const text = document.createElement("span");
  text.textContent = label;
  button.appendChild(text);
  button.disabled = disabled;
  button.addEventListener("click", (event) => {
    event.stopPropagation();
    state.openMenuId = null;
    renderDeviceList();
    action();
  });
  return button;
}

function createEndpointLiveStatusElement(
  switching: boolean,
  refreshing: boolean,
  liveStatus: EndpointLiveStatus | undefined,
): HTMLSpanElement | null {
  if (switching) {
    const status = document.createElement("span");
    status.className = "device-status";
    status.textContent = t("connecting");
    return status;
  }
  if (refreshing) {
    const status = document.createElement("span");
    status.className = "device-live-status is-refreshing";
    status.setAttribute("role", "status");
    status.setAttribute("aria-busy", "true");
    const spinner = document.createElement("span");
    spinner.className = "device-spinner";
    spinner.setAttribute("aria-hidden", "true");
    const label = document.createElement("span");
    label.className = "device-live-status-label";
    label.textContent = t("refreshing");
    status.appendChild(spinner);
    status.appendChild(label);
    return status;
  }
  if (liveStatus === "checking") {
    const status = document.createElement("span");
    status.className = "device-live-status";
    status.setAttribute("aria-busy", "true");
    status.setAttribute("aria-label", t("statusChecking"));
    status.title = t("statusChecking");
    const spinner = document.createElement("span");
    spinner.className = "device-spinner";
    spinner.setAttribute("aria-hidden", "true");
    status.appendChild(spinner);
    return status;
  }
  if (liveStatus === "offline") {
    const status = document.createElement("span");
    status.className = "device-live-status";
    status.textContent = t("statusOffline");
    status.title = t("statusOffline");
    return status;
  }
  return null;
}

function appendEndpointLiveStatus(
  parent: HTMLElement,
  switching: boolean,
  refreshing: boolean,
  liveStatus: EndpointLiveStatus | undefined,
): void {
  const statusEl = createEndpointLiveStatusElement(switching, refreshing, liveStatus);
  if (statusEl) {
    parent.appendChild(statusEl);
  }
}

function getEndpointRowState(device: HubDevice, endpoint: DeviceEndpoint): EndpointRowState {
  const rowKey = device.id + ":" + endpoint.id;
  const active = device.id === state.activeDeviceId && endpoint.id === state.activeEndpointId;
  const switching = state.switchingEndpointId
    ? state.switchingEndpointId === endpoint.id
    : state.switchingId === device.id && active;
  const refreshing = state.refreshingEndpointId
    ? state.refreshingEndpointId === endpoint.id && state.refreshingDeviceId === device.id
    : state.refreshingDeviceId === device.id && active;
  return {
    rowKey,
    active,
    switching,
    refreshing,
    menuOpen: state.openMenuId === rowKey,
    liveStatus: state.endpointStatuses[endpoint.id],
  };
}

function formatEndpointTitle(endpoint: DeviceEndpoint): string {
  return endpoint.mode === "gate" && endpoint.serverDeviceId
    ? endpoint.origin + " · " + endpoint.serverDeviceId
    : endpoint.origin;
}

function createEndpointSelectButton(
  device: HubDevice,
  endpoint: DeviceEndpoint,
  rowState: EndpointRowState,
  busyAny: boolean,
): HTMLButtonElement {
  const select = document.createElement("button");
  select.type = "button";
  select.className =
    "device-select" + (!rowState.active && rowState.liveStatus === "offline" ? " is-offline" : "");
  select.disabled = busyAny || rowState.refreshing;
  select.title = formatEndpointTitle(endpoint);
  if (rowState.active) select.setAttribute("aria-current", "true");
  select.addEventListener("click", () => {
    connectEndpointAction(device, endpoint, () => {
      renderNoticeBanner();
      renderSwitchErrorBanner();
      renderDeviceList();
    });
  });
  return select;
}

function createRowMenu(
  menuKey: string,
  menuOpen: boolean,
  ariaLabel: string,
  disabled: boolean,
  buildItems: () => HTMLButtonElement[],
): HTMLDivElement {
  const wrap = document.createElement("div");
  wrap.className = "row-menu-wrap";
  const more = document.createElement("button");
  more.type = "button";
  more.className = "row-more-btn";
  more.disabled = disabled;
  more.setAttribute("aria-label", ariaLabel);
  more.setAttribute("aria-haspopup", "menu");
  more.setAttribute("aria-expanded", menuOpen ? "true" : "false");
  more.appendChild(createMoreIcon());
  more.addEventListener("click", (event) => {
    event.stopPropagation();
    state.openMenuId = menuOpen ? null : menuKey;
    renderDeviceList();
  });
  wrap.appendChild(more);

  if (menuOpen) {
    const menu = document.createElement("div");
    menu.className = "row-menu";
    menu.setAttribute("role", "menu");
    menu.addEventListener("click", (event) => event.stopPropagation());
    for (const item of buildItems()) {
      menu.appendChild(item);
    }
    wrap.appendChild(menu);
    requestAnimationFrame(() => {
      if (!menu.isConnected) return;
      const rect = menu.getBoundingClientRect();
      const footerEl = document.querySelector(".connections-footer");
      const bottomLimit = footerEl
        ? footerEl.getBoundingClientRect().top - 8
        : window.innerHeight - 76;
      if (rect.bottom > bottomLimit) {
        menu.classList.add("is-upward");
      }
    });
  }
  return wrap;
}

function createCopyMenuItem(shareUrl: string): HTMLButtonElement {
  return menuItem(t("copyAddress"), createCopyIcon(), () => {
    void copyText(shareUrl).then(
      () => showHubToast(t("copied")),
      () => showHubToast(t("copyFailed"), "error"),
    );
  });
}

function createRefreshMenuItem(
  device: HubDevice,
  endpoint: DeviceEndpoint,
  active: boolean,
  disabled: boolean,
): HTMLButtonElement {
  return menuItem(
    t("refresh"),
    createRefreshIcon(),
    () => {
      refreshEndpointAction(device, endpoint, active, () => {
        renderSwitchErrorBanner();
        renderDeviceList();
      });
    },
    false,
    disabled,
  );
}

function createDeleteMenuItem(
  device: HubDevice,
  targetEndpoint: DeviceEndpoint | null,
  displayOrigin: string,
  active: boolean,
): HTMLButtonElement {
  const deleteLabel = targetEndpoint ? t("deleteEndpointTitle") : t("delete");
  const deleteItem = menuItem(
    deleteLabel,
    createTrashIcon(),
    () => openDeleteModal(device, targetEndpoint, displayOrigin),
    true,
    active,
  );
  deleteItem.title = active ? t("activeCannotDelete") : deleteLabel;
  return deleteItem;
}

function renderEndpointCard(item: FlatEndpointItem, busyAny: boolean): HTMLDivElement {
  const { device, endpoint, totalEndpoints } = item;
  const rowState = getEndpointRowState(device, endpoint);
  const { rowKey, active, switching, refreshing, menuOpen, liveStatus } = rowState;
  const card = document.createElement("div");
  card.className =
    "device-card" +
    (active ? " is-active" : "") +
    (refreshing ? " is-refreshing" : "") +
    (menuOpen ? " is-menu-open" : "");
  card.dataset.endpointId = endpoint.id;
  card.dataset.deviceId = device.id;
  card.setAttribute("role", "listitem");

  const main = document.createElement("div");
  main.className = "device-main";
  const select = createEndpointSelectButton(device, endpoint, rowState, busyAny);

  const icon = endpoint.mode === "lan" ? createLanIcon() : createGlobeIcon();
  icon.classList.add("device-icon");

  const meta = document.createElement("div");
  meta.className = "device-meta";
  const nameRow = document.createElement("div");
  nameRow.className = "device-name-row";

  const name = document.createElement("span");
  name.className = "device-name";
  name.textContent = device.label;
  nameRow.appendChild(name);

  const compactOrigin = formatCompactOrigin(endpoint.origin);
  meta.appendChild(nameRow);
  if (compactOrigin) {
    const subtitle = document.createElement("span");
    subtitle.className = "device-subtitle";
    subtitle.textContent = compactOrigin;
    meta.appendChild(subtitle);
  }
  select.appendChild(icon);
  select.appendChild(meta);
  main.appendChild(select);
  card.appendChild(main);

  appendEndpointLiveStatus(card, switching, refreshing, liveStatus);

  const shareUrl = resolveEndpointShareUrl(endpoint);
  const removeTargetEndpoint = totalEndpoints > 1 ? endpoint : null;
  card.appendChild(
    createRowMenu(
      rowKey,
      menuOpen,
      t("moreActions") + device.label,
      busyAny || refreshing,
      () => {
        const items: HTMLButtonElement[] = [];
        if (shareUrl) {
          items.push(createCopyMenuItem(shareUrl));
        }
        items.push(
          createRefreshMenuItem(device, endpoint, active, refreshing),
          menuItem(t("rename"), createEditIcon(), () => openRenameModal(device)),
          createDeleteMenuItem(device, removeTargetEndpoint, endpoint.origin, active),
        );
        return items;
      },
    ),
  );
  return card;
}

export function renderDeviceList(): void {
  const container = byId("device-list");
  container.textContent = "";
  const groups: Array<{ device: HubDevice; endpoints: DeviceEndpoint[] }> = [];
  for (const device of state.devices) {
    const sortedEndpoints = [...(device.endpoints || [])].sort(
      (a, b) => (a.mode === "lan" ? 0 : 1) - (b.mode === "lan" ? 0 : 1),
    );
    if (sortedEndpoints.length) {
      groups.push({ device, endpoints: sortedEndpoints });
    }
  }
  if (!groups.length) {
    const empty = document.createElement("p");
    empty.className = "empty-state";
    empty.textContent = t("emptyDevices");
    container.appendChild(empty);
    return;
  }
  const query = (state.searchQuery || "").trim().toLowerCase();
  const visibleItems: FlatEndpointItem[] = [];
  for (const group of groups) {
    const labelMatch =
      !query ||
      String(group.device.label || "")
        .toLowerCase()
        .includes(query);
    const matchedEndpoints = labelMatch
      ? group.endpoints
      : group.endpoints.filter((endpoint) => {
          const cleanOrigin = (endpoint.origin || "")
            .replace(/[?#].*$/, "")
            .replace(/\/+$/, "");
          const modeText = endpoint.mode === "lan" ? t("lanTag") : t("publicTag");
          return [cleanOrigin, modeText, endpoint.serverDeviceId]
            .filter(Boolean)
            .some((part) => String(part).toLowerCase().includes(query));
        });
    for (const endpoint of matchedEndpoints) {
      visibleItems.push({
        device: group.device,
        endpoint,
        totalEndpoints: group.endpoints.length,
      });
    }
  }
  if (!visibleItems.length) {
    const empty = document.createElement("p");
    empty.className = "empty-state";
    empty.setAttribute("role", "status");
    empty.textContent = t("noMatchingDevices");
    container.appendChild(empty);
    return;
  }

  const busyAny = state.switchingId !== null;
  for (const item of visibleItems) {
    container.appendChild(renderEndpointCard(item, busyAny));
  }
}

export function updateEndpointCardStatus(endpointId: string): boolean {
  if (!endpointId) return false;
  const container = byId("device-list");
  let targetCard: HTMLElement | null = null;
  for (let i = 0; i < container.children.length; i += 1) {
    const child = container.children[i];
    if (child instanceof HTMLElement && child.dataset.endpointId === endpointId) {
      targetCard = child;
      break;
    }
  }
  if (!targetCard) return false;

  let matchedDevice: HubDevice | null = null;
  let matchedEndpoint: DeviceEndpoint | null = null;
  for (const device of state.devices) {
    const found = (device.endpoints || []).find((ep) => ep.id === endpointId);
    if (found) {
      matchedDevice = device;
      matchedEndpoint = found;
      break;
    }
  }
  if (!matchedDevice || !matchedEndpoint) return false;

  const rowState = getEndpointRowState(matchedDevice, matchedEndpoint);
  const selectBtn = targetCard.querySelector<HTMLButtonElement>(".device-select");
  if (selectBtn) {
    selectBtn.classList.toggle("is-offline", !rowState.active && rowState.liveStatus === "offline");
  }

  for (const existing of targetCard.querySelectorAll(":scope > .device-status, :scope > .device-live-status")) {
    existing.remove();
  }
  const nextStatusEl = createEndpointLiveStatusElement(
    rowState.switching,
    rowState.refreshing,
    rowState.liveStatus,
  );
  if (nextStatusEl) {
    const menuWrap = targetCard.querySelector(":scope > .row-menu-wrap");
    if (menuWrap) {
      targetCard.insertBefore(nextStatusEl, menuWrap);
    } else {
      targetCard.appendChild(nextStatusEl);
    }
  }
  return true;
}
