import { connectEndpointAction, refreshEndpointAction } from "./actions.ts";
import { createGlobeIcon, createLanIcon, createMonitorCloudIcon, createMoreIcon } from "./icons.ts";
import { openDeleteModal, openRenameModal } from "./renderModals.ts";
import { formatCompactOrigin } from "./shared.ts";
import { byId, state, t } from "./state.ts";
import type { DeviceEndpoint, EndpointLiveStatus, HubDevice, HubNotice } from "./types.ts";

interface EndpointRowState {
  rowKey: string;
  active: boolean;
  switching: boolean;
  menuOpen: boolean;
  liveStatus: EndpointLiveStatus | undefined;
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
  action: () => void,
  danger = false,
  disabled = false,
): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "row-menu-item" + (danger ? " is-danger" : "");
  button.setAttribute("role", "menuitem");
  button.textContent = label;
  button.disabled = disabled;
  button.addEventListener("click", (event) => {
    event.stopPropagation();
    state.openMenuId = null;
    renderDeviceList();
    action();
  });
  return button;
}

function createStatusDot(liveStatus: EndpointLiveStatus): HTMLSpanElement {
  const dot = document.createElement("span");
  dot.className = "status-dot is-" + liveStatus;
  const label =
    liveStatus === "online"
      ? t("statusOnline")
      : liveStatus === "offline"
        ? t("statusOffline")
        : t("statusChecking");
  dot.title = label;
  dot.setAttribute("aria-label", label);
  return dot;
}

function appendEndpointStatusDot(
  parent: HTMLElement,
  switching: boolean,
  liveStatus: EndpointLiveStatus | undefined,
): void {
  if (
    !switching &&
    (liveStatus === "online" || liveStatus === "offline" || liveStatus === "checking")
  ) {
    parent.appendChild(createStatusDot(liveStatus));
  }
}

function getEndpointRowState(device: HubDevice, endpoint: DeviceEndpoint): EndpointRowState {
  const rowKey = device.id + ":" + endpoint.id;
  const active = device.id === state.activeDeviceId && endpoint.id === state.activeEndpointId;
  const switching = state.switchingEndpointId
    ? state.switchingEndpointId === endpoint.id
    : state.switchingId === device.id && active;
  return {
    rowKey,
    active,
    switching,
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
  baseClass: string,
  busyAny: boolean,
): HTMLButtonElement {
  const select = document.createElement("button");
  select.type = "button";
  select.className =
    baseClass + (!rowState.active && rowState.liveStatus === "offline" ? " is-offline" : "");
  select.disabled = busyAny;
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

function createConnectingStatus(): HTMLSpanElement {
  const status = document.createElement("span");
  status.className = "device-status";
  status.textContent = t("connecting");
  return status;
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
  }
  return wrap;
}

function createRefreshMenuItem(
  device: HubDevice,
  endpoint: DeviceEndpoint,
  active: boolean,
): HTMLButtonElement {
  return menuItem(t("refresh"), () => {
    refreshEndpointAction(device, endpoint, active, renderDeviceList);
  });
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
    () => openDeleteModal(device, targetEndpoint, displayOrigin),
    true,
    active,
  );
  deleteItem.title = active ? t("activeCannotDelete") : deleteLabel;
  return deleteItem;
}

function renderSingleEndpointCard(
  device: HubDevice,
  endpoint: DeviceEndpoint,
  totalEndpoints: number,
  busyAny: boolean,
): HTMLDivElement {
  const rowState = getEndpointRowState(device, endpoint);
  const { rowKey, active, switching, menuOpen, liveStatus } = rowState;
  const card = document.createElement("div");
  card.className =
    "device-card" + (active ? " is-active" : "") + (menuOpen ? " is-menu-open" : "");
  card.setAttribute("role", "listitem");

  const main = document.createElement("div");
  main.className = "device-main";
  const select = createEndpointSelectButton(device, endpoint, rowState, "device-select", busyAny);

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
  if (switching) nameRow.appendChild(createConnectingStatus());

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

  appendEndpointStatusDot(card, switching, liveStatus);
  const removeTargetEndpoint = totalEndpoints > 1 ? endpoint : null;
  card.appendChild(
    createRowMenu(rowKey, menuOpen, t("moreActions") + device.label, busyAny, () => [
      createRefreshMenuItem(device, endpoint, active),
      menuItem(t("rename"), () => openRenameModal(device)),
      createDeleteMenuItem(device, removeTargetEndpoint, endpoint.origin, active),
    ]),
  );
  return card;
}

function renderDeviceGroupCard(
  device: HubDevice,
  endpoints: DeviceEndpoint[],
  busyAny: boolean,
): HTMLDivElement {
  const groupMenuKey = "device:" + device.id;
  const groupMenuOpen = state.openMenuId === groupMenuKey;
  const anyEndpointMenuOpen = endpoints.some((ep) => state.openMenuId === device.id + ":" + ep.id);
  const card = document.createElement("div");
  card.className =
    "device-card is-device-group" +
    (groupMenuOpen || anyEndpointMenuOpen ? " is-menu-open" : "");
  card.setAttribute("role", "listitem");

  const header = document.createElement("div");
  header.className = "device-group-header";

  const titleWrap = document.createElement("div");
  titleWrap.className = "device-group-title";
  const groupIcon = createMonitorCloudIcon();
  groupIcon.classList.add("device-icon");
  const groupName = document.createElement("span");
  groupName.className = "device-name";
  groupName.textContent = device.label;
  titleWrap.appendChild(groupIcon);
  titleWrap.appendChild(groupName);
  header.appendChild(titleWrap);

  header.appendChild(
    createRowMenu(groupMenuKey, groupMenuOpen, t("moreActions") + device.label, busyAny, () => [
      menuItem(t("rename"), () => openRenameModal(device)),
    ]),
  );
  card.appendChild(header);

  const epList = document.createElement("div");
  epList.className = "device-endpoints";

  for (const endpoint of endpoints) {
    const rowState = getEndpointRowState(device, endpoint);
    const { rowKey, active, switching, menuOpen, liveStatus } = rowState;
    const compactOrigin = formatCompactOrigin(endpoint.origin);

    const epRow = document.createElement("div");
    epRow.className =
      "device-endpoint-row" +
      (active ? " is-active" : "") +
      (menuOpen ? " is-menu-open" : "");

    const epSelect = createEndpointSelectButton(
      device,
      endpoint,
      rowState,
      "device-endpoint-select",
      busyAny,
    );
    const epIcon = endpoint.mode === "lan" ? createLanIcon() : createGlobeIcon();
    epIcon.classList.add("device-endpoint-icon");

    const epAddr = document.createElement("span");
    epAddr.className = "device-endpoint-address";
    epAddr.textContent = compactOrigin;

    epSelect.appendChild(epIcon);
    epSelect.appendChild(epAddr);
    if (switching) epSelect.appendChild(createConnectingStatus());
    epRow.appendChild(epSelect);

    appendEndpointStatusDot(epRow, switching, liveStatus);
    epRow.appendChild(
      createRowMenu(
        rowKey,
        menuOpen,
        t("moreActions") + device.label + " " + compactOrigin,
        busyAny,
        () => [
          createRefreshMenuItem(device, endpoint, active),
          createDeleteMenuItem(device, endpoint, endpoint.origin, active),
        ],
      ),
    );
    epList.appendChild(epRow);
  }

  card.appendChild(epList);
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
  const visibleGroups: Array<{
    device: HubDevice;
    endpoints: DeviceEndpoint[];
    totalEndpoints: number;
  }> = [];
  for (const group of groups) {
    if (!query) {
      visibleGroups.push({
        device: group.device,
        endpoints: group.endpoints,
        totalEndpoints: group.endpoints.length,
      });
      continue;
    }
    const labelMatch = String(group.device.label || "")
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
    if (matchedEndpoints.length) {
      visibleGroups.push({
        device: group.device,
        endpoints: matchedEndpoints,
        totalEndpoints: group.endpoints.length,
      });
    }
  }
  if (!visibleGroups.length) {
    const empty = document.createElement("p");
    empty.className = "empty-state";
    empty.setAttribute("role", "status");
    empty.textContent = t("noMatchingDevices");
    container.appendChild(empty);
    return;
  }

  const busyAny = state.switchingId !== null;
  for (const { device, endpoints, totalEndpoints } of visibleGroups) {
    const card =
      endpoints.length === 1
        ? renderSingleEndpointCard(device, endpoints[0], totalEndpoints, busyAny)
        : renderDeviceGroupCard(device, endpoints, busyAny);
    container.appendChild(card);
  }
}
