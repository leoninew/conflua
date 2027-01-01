import { reactive, readonly } from "vue";

import type { AppIconName } from "@/components/AppIcon.vue";
import { isAndroidShell } from "@/services/capacitorShell";

export type ContextMenuTone = "default" | "destructive";

export interface ContextMenuActionItem {
  kind?: "action";
  id: string;
  label: string;
  icon?: AppIconName;
  tone?: ContextMenuTone;
  disabled?: boolean;
  loading?: boolean;
  shortcut?: string;
  checked?: boolean;
  onSelect: () => void | Promise<void>;
}

export interface ContextMenuSeparatorItem {
  kind: "separator";
  id?: string;
}

export interface ContextMenuSubmenuItem {
  kind: "submenu";
  id: string;
  label: string;
  icon?: AppIconName;
  disabled?: boolean;
  items: readonly ContextMenuItem[];
}

export type ContextMenuItem =
  ContextMenuActionItem | ContextMenuSeparatorItem | ContextMenuSubmenuItem;

export type ContextMenuCloseReason =
  | "select"
  | "outside"
  | "escape"
  | "scroll"
  | "resize"
  | "blur"
  | "route"
  | "tab"
  | "replace"
  | "programmatic";

export type ContextMenuOpenSource = "pointer" | "keyboard";

export interface ContextMenuOptions {
  x: number;
  y: number;
  items: ContextMenuItem[];
  ariaLabel?: string;
  targetEl?: HTMLElement | null;
  restoreFocusEl?: HTMLElement | null;
  source?: ContextMenuOpenSource;
  onClose?: (reason: ContextMenuCloseReason) => void;
}

export type ContextMenuEventOptions = Omit<ContextMenuOptions, "x" | "y" | "source">;

export interface ContextMenuPosition {
  x: number;
  y: number;
}

export interface ContextMenuRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
  width?: number;
  height?: number;
}

export interface ContextMenuSubmenuPosition extends ContextMenuPosition {
  side: "right" | "left";
}

export interface ContextMenuState {
  open: boolean;
  x: number;
  y: number;
  items: ContextMenuItem[];
  ariaLabel: string;
  source: ContextMenuOpenSource;
  targetEl: HTMLElement | null;
  openSeq: number;
}

export const CONTEXT_MENU_HOST_ATTR = "data-context-menu-host";
export const CONTEXT_MENU_HOST_SELECTOR = `[${CONTEXT_MENU_HOST_ATTR}]`;
export const CONTEXT_MENU_TARGET_CLASS = "is-context-target";
export const CONTEXT_MENU_VIEWPORT_PADDING = 8;
export const CONTEXT_MENU_SUBMENU_GAP = 4;

const state = reactive<ContextMenuState>({
  open: false,
  x: 0,
  y: 0,
  items: [],
  ariaLabel: "",
  source: "pointer",
  targetEl: null,
  openSeq: 0,
});

const readonlyState = readonly(state);
const openListeners = new Set<() => void>();
let dismissedEvents = new WeakSet<Event>();

let activeTargetEl: HTMLElement | null = null;
let restoreFocusEl: HTMLElement | null = null;
let activeOnClose: ((reason: ContextMenuCloseReason) => void) | null = null;

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object";
}

function isFocusableElementLike(value: unknown): value is HTMLElement {
  return isRecord(value) && typeof value.focus === "function";
}

function isElementWithRectLike(value: unknown): value is HTMLElement {
  return isRecord(value) && typeof value.getBoundingClientRect === "function";
}

function matchesMedia(query: string): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return false;
  }
  return Boolean(window.matchMedia(query)?.matches);
}

function hasClosestTarget(target: unknown): target is { closest: (selector: string) => unknown } {
  return isRecord(target) && typeof target.closest === "function";
}

export function isEventTargetInContextMenuHost(target: EventTarget | null | undefined): boolean {
  if (!isRecord(target)) {
    return false;
  }
  if (hasClosestTarget(target)) {
    return target.closest(CONTEXT_MENU_HOST_SELECTOR) !== null;
  }
  if (hasClosestTarget(target.parentElement)) {
    return target.parentElement.closest(CONTEXT_MENU_HOST_SELECTOR) !== null;
  }
  return false;
}

export function isInteractionInContextMenuHost(event: Event): boolean {
  if (isEventTargetInContextMenuHost(event.target)) {
    return true;
  }
  const detail = (event as CustomEvent<{ originalEvent?: Event }>).detail;
  if (detail?.originalEvent) {
    return isEventTargetInContextMenuHost(detail.originalEvent.target);
  }
  return false;
}

export function markContextMenuDismissEvent(event: Event | null | undefined): void {
  if (event && typeof event === "object") {
    dismissedEvents.add(event);
  }
}

export function isContextMenuDismissEvent(event: Event | null | undefined): boolean {
  if (!event || typeof event !== "object") {
    return false;
  }
  if (dismissedEvents.has(event)) {
    return true;
  }
  const originalEvent = (event as CustomEvent<{ originalEvent?: Event }>).detail?.originalEvent;
  return Boolean(
    originalEvent && typeof originalEvent === "object" && dismissedEvents.has(originalEvent),
  );
}

export function isContextMenuEnabled(): boolean {
  if (typeof window === "undefined") {
    return false;
  }
  if (isAndroidShell()) {
    return false;
  }
  if (typeof window.matchMedia === "function") {
    if (matchesMedia("(max-width: 720px)") || matchesMedia("(pointer: coarse)")) {
      return false;
    }
    return true;
  }
  if (typeof window.innerWidth === "number" && window.innerWidth <= 720) {
    return false;
  }
  return true;
}

function hasNonSeparatorItem(items: readonly ContextMenuItem[]): boolean {
  return items.some((item) => item.kind !== "separator");
}

export function normalizeContextMenuItems(items: readonly ContextMenuItem[]): ContextMenuItem[] {
  const normalized: ContextMenuItem[] = [];

  for (const rawItem of items) {
    if (rawItem.kind === "separator") {
      if (normalized.length === 0 || normalized[normalized.length - 1]?.kind === "separator") {
        continue;
      }
      normalized.push(rawItem);
      continue;
    }

    if (rawItem.kind === "submenu") {
      const childItems = normalizeContextMenuItems(rawItem.items);
      const hasChildren = hasNonSeparatorItem(childItems);
      normalized.push({
        ...rawItem,
        items: hasChildren ? childItems : [],
        disabled: rawItem.disabled || !hasChildren ? true : false,
      });
      continue;
    }

    normalized.push(rawItem);
  }

  while (normalized[normalized.length - 1]?.kind === "separator") {
    normalized.pop();
  }

  return normalized;
}

export function computeContextMenuPosition(params: {
  x: number;
  y: number;
  menuWidth: number;
  menuHeight: number;
  viewportWidth: number;
  viewportHeight: number;
  padding?: number;
}): ContextMenuPosition {
  const padding = params.padding ?? CONTEXT_MENU_VIEWPORT_PADDING;
  const menuWidth = Math.max(0, params.menuWidth);
  const menuHeight = Math.max(0, params.menuHeight);
  const maxX = Math.max(padding, params.viewportWidth - menuWidth - padding);
  const maxY = Math.max(padding, params.viewportHeight - menuHeight - padding);

  let x = params.x;
  if (x + menuWidth > params.viewportWidth - padding) {
    x = params.x - menuWidth;
  }
  x = Math.min(Math.max(x, padding), maxX);

  let y = params.y;
  if (y + menuHeight > params.viewportHeight - padding) {
    y = params.y - menuHeight;
  }
  y = Math.min(Math.max(y, padding), maxY);

  return { x: Math.round(x), y: Math.round(y) };
}

export function computeSubmenuPosition(params: {
  parentRect: ContextMenuRect;
  submenuWidth: number;
  submenuHeight: number;
  viewportWidth: number;
  viewportHeight: number;
  padding?: number;
  gap?: number;
}): ContextMenuSubmenuPosition {
  const padding = params.padding ?? CONTEXT_MENU_VIEWPORT_PADDING;
  const gap = params.gap ?? CONTEXT_MENU_SUBMENU_GAP;
  const submenuWidth = Math.max(0, params.submenuWidth);
  const submenuHeight = Math.max(0, params.submenuHeight);
  const maxX = Math.max(padding, params.viewportWidth - submenuWidth - padding);
  const maxY = Math.max(padding, params.viewportHeight - submenuHeight - padding);

  const rightCandidate = params.parentRect.right + gap;
  const leftCandidate = params.parentRect.left - submenuWidth - gap;
  const fitsRight = rightCandidate + submenuWidth <= params.viewportWidth - padding;
  const spaceRight = params.viewportWidth - padding - params.parentRect.right - gap;
  const spaceLeft = params.parentRect.left - gap - padding;

  let side: "right" | "left" = "right";
  let x = rightCandidate;
  if (!fitsRight && (leftCandidate >= padding || spaceLeft > spaceRight)) {
    side = "left";
    x = leftCandidate;
  }
  x = Math.min(Math.max(x, padding), maxX);

  let y = params.parentRect.top;
  if (y + submenuHeight > params.viewportHeight - padding) {
    y = params.viewportHeight - submenuHeight - padding;
  }
  y = Math.min(Math.max(y, padding), maxY);

  return { x: Math.round(x), y: Math.round(y), side };
}

function getActiveElement(): HTMLElement | null {
  if (typeof document === "undefined") {
    return null;
  }
  return isFocusableElementLike(document.activeElement) ? document.activeElement : null;
}

function clearTargetHighlight(target: HTMLElement | null): void {
  target?.classList?.remove(CONTEXT_MENU_TARGET_CLASS);
}

function findSafeDismissDispatchTarget(openMenus: readonly Element[]): EventTarget | null {
  if (typeof document === "undefined") {
    return null;
  }
  if (typeof document.querySelectorAll === "function") {
    const dialogs = Array.from(document.querySelectorAll('[role="dialog"][data-state="open"]'));
    for (let index = dialogs.length - 1; index >= 0; index -= 1) {
      const dialog = dialogs[index];
      if (!dialog || typeof dialog.dispatchEvent !== "function") {
        continue;
      }
      const insideMenu =
        (typeof dialog.closest === "function" && dialog.closest('[role="menu"]') !== null) ||
        openMenus.some((menu) => typeof menu.contains === "function" && menu.contains(dialog));
      if (!insideMenu) {
        return dialog;
      }
    }
  }
  if (document.body && typeof document.body.dispatchEvent === "function") {
    return document.body;
  }
  if (document.documentElement && typeof document.documentElement.dispatchEvent === "function") {
    return document.documentElement;
  }
  return null;
}

function createPointerDownDismissEvent(): Event | null {
  if (typeof PointerEvent === "function") {
    return new PointerEvent("pointerdown", {
      bubbles: true,
      cancelable: true,
      button: 0,
      pointerType: "mouse",
    });
  }
  if (typeof Event === "function") {
    return new Event("pointerdown", {
      bubbles: true,
      cancelable: true,
    });
  }
  return null;
}

function dismissOtherOpenMenus(): void {
  for (const listener of [...openListeners]) {
    listener();
  }
  if (typeof document === "undefined" || typeof document.querySelectorAll !== "function") {
    return;
  }
  const openMenus = Array.from(
    document.querySelectorAll(
      `[role="menu"][data-state="open"]:not(${CONTEXT_MENU_HOST_SELECTOR})`,
    ),
  );
  if (openMenus.length === 0) {
    return;
  }
  const dispatchTarget = findSafeDismissDispatchTarget(openMenus);
  const dismissEvent = createPointerDownDismissEvent();
  if (!dispatchTarget || !dismissEvent || typeof dispatchTarget.dispatchEvent !== "function") {
    return;
  }
  // 冒泡 pointerdown 可触发 Reka usePointerDownOutside；先标记事件，避免误伤底层 AppDialog，绝不向 window 广播裸 Escape。
  markContextMenuDismissEvent(dismissEvent);
  dispatchTarget.dispatchEvent(dismissEvent);
}

export function isContextMenuOpen(): boolean {
  return state.open;
}

export function onContextMenuOpen(listener: () => void): () => void {
  openListeners.add(listener);
  return () => {
    openListeners.delete(listener);
  };
}

export function closeContextMenu(options?: {
  reason?: ContextMenuCloseReason;
  restoreFocus?: boolean;
}): void {
  if (!state.open && !activeTargetEl) {
    return;
  }
  const reason = options?.reason ?? "programmatic";
  const shouldRestoreFocus = options?.restoreFocus ?? reason === "escape";
  const targetToClear = activeTargetEl;
  const focusTarget = restoreFocusEl;
  const onClose = activeOnClose;

  activeTargetEl = null;
  restoreFocusEl = null;
  activeOnClose = null;

  clearTargetHighlight(targetToClear);

  state.open = false;
  state.items = [];
  state.ariaLabel = "";
  state.targetEl = null;

  if (
    shouldRestoreFocus &&
    focusTarget &&
    focusTarget.isConnected !== false &&
    typeof focusTarget.focus === "function"
  ) {
    focusTarget.focus({ preventScroll: true });
  }

  onClose?.(reason);
}

export function openContextMenu(options: ContextMenuOptions): boolean {
  if (!isContextMenuEnabled()) {
    return false;
  }
  const normalizedItems = normalizeContextMenuItems(options.items);
  if (!hasNonSeparatorItem(normalizedItems)) {
    return false;
  }

  if (state.open || activeTargetEl) {
    closeContextMenu({ reason: "replace", restoreFocus: false });
  }

  dismissOtherOpenMenus();

  const targetEl = options.targetEl ?? null;
  activeTargetEl = targetEl;
  restoreFocusEl = options.restoreFocusEl ?? targetEl ?? getActiveElement();
  activeOnClose = options.onClose ?? null;
  targetEl?.classList?.add(CONTEXT_MENU_TARGET_CLASS);

  state.x = options.x;
  state.y = options.y;
  state.items = normalizedItems;
  state.ariaLabel = options.ariaLabel ?? "";
  state.source = options.source ?? "pointer";
  state.targetEl = targetEl;
  state.openSeq += 1;
  state.open = true;

  return true;
}

export function openContextMenuFromEvent(
  event: Pick<MouseEvent, "clientX" | "clientY" | "currentTarget"> &
    Partial<Pick<Event, "preventDefault" | "stopPropagation">>,
  options: ContextMenuEventOptions,
): boolean {
  if (!isContextMenuEnabled()) {
    return false;
  }
  const normalizedItems = normalizeContextMenuItems(options.items);
  if (!hasNonSeparatorItem(normalizedItems)) {
    return false;
  }
  event.preventDefault?.();
  event.stopPropagation?.();

  const fallbackTarget = isElementWithRectLike(event.currentTarget) ? event.currentTarget : null;
  return openContextMenu({
    ...options,
    items: normalizedItems,
    x: event.clientX,
    y: event.clientY,
    source: "pointer",
    targetEl: options.targetEl === undefined ? fallbackTarget : options.targetEl,
  });
}

export function isContextMenuKeyboardTrigger(
  event: Pick<
    KeyboardEvent,
    "key" | "code" | "shiftKey" | "ctrlKey" | "metaKey" | "altKey" | "isComposing" | "keyCode"
  >,
): boolean {
  if (event.isComposing || event.keyCode === 229) {
    return false;
  }
  if (event.key === "ContextMenu" || event.code === "ContextMenu") {
    return true;
  }
  return (
    event.shiftKey &&
    !event.ctrlKey &&
    !event.metaKey &&
    !event.altKey &&
    (event.key === "F10" || event.code === "F10")
  );
}

export function openContextMenuFromKeyboard(
  event: Pick<
    KeyboardEvent,
    | "key"
    | "code"
    | "shiftKey"
    | "ctrlKey"
    | "metaKey"
    | "altKey"
    | "isComposing"
    | "keyCode"
    | "currentTarget"
    | "target"
  > &
    Partial<Pick<Event, "preventDefault" | "stopPropagation">>,
  options: ContextMenuEventOptions,
): boolean {
  if (!isContextMenuKeyboardTrigger(event) || !isContextMenuEnabled()) {
    return false;
  }
  const normalizedItems = normalizeContextMenuItems(options.items);
  if (!hasNonSeparatorItem(normalizedItems)) {
    return false;
  }

  const fallbackTarget = isElementWithRectLike(event.currentTarget)
    ? event.currentTarget
    : isElementWithRectLike(event.target)
      ? event.target
      : null;
  const anchorEl = options.targetEl ?? fallbackTarget;
  const rect =
    anchorEl && typeof anchorEl.getBoundingClientRect === "function"
      ? anchorEl.getBoundingClientRect()
      : null;

  const x = rect ? rect.left + Math.min(Math.max(rect.width, 0) / 2, 24) : 16;
  const y = rect ? rect.top + Math.min(Math.max(rect.height, 0), 28) : 16;

  event.preventDefault?.();
  event.stopPropagation?.();

  return openContextMenu({
    ...options,
    items: normalizedItems,
    x,
    y,
    source: "keyboard",
    targetEl: options.targetEl === undefined ? fallbackTarget : options.targetEl,
    restoreFocusEl: options.restoreFocusEl ?? (isFocusableElementLike(anchorEl) ? anchorEl : null),
  });
}

export function useContextMenu() {
  return {
    state: readonlyState,
    open: openContextMenu,
    close: closeContextMenu,
    openFromEvent: openContextMenuFromEvent,
    openFromKeyboard: openContextMenuFromKeyboard,
    isOpen: isContextMenuOpen,
    isEnabled: isContextMenuEnabled,
    onOpen: onContextMenuOpen,
  };
}

export function resetContextMenuForTest(): void {
  clearTargetHighlight(activeTargetEl);
  activeTargetEl = null;
  restoreFocusEl = null;
  activeOnClose = null;
  openListeners.clear();
  dismissedEvents = new WeakSet<Event>();
  state.open = false;
  state.x = 0;
  state.y = 0;
  state.items = [];
  state.ariaLabel = "";
  state.source = "pointer";
  state.targetEl = null;
  state.openSeq = 0;
}
