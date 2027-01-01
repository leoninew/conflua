import {
  getCurrentInstance,
  getCurrentScope,
  inject,
  onBeforeUnmount,
  onMounted,
  onScopeDispose,
  provide,
  ref,
  type InjectionKey,
} from "vue";

import { clientCacheKey } from "@/services/cacheKeys";
import { isAndroidShell } from "@/services/capacitorShell";
import { browserStorage, readJSON, writeJSON, type JSONStorage } from "@/services/storage";

export type ShortcutGroupId = "switch" | "chat" | "workspace";

export type ShortcutId =
  | "switch-project"
  | "switch-device"
  | "shuttle-project-device"
  | "prev-channel"
  | "next-channel"
  | "focus-composer"
  | "search-messages"
  | "switch-tab-chat"
  | "switch-tab-tasks"
  | "toggle-left-sidebar"
  | "toggle-right-panel"
  | "toggle-assistant"
  | "open-settings"
  | "show-shortcuts";

export interface ShortcutKeyCombo {
  code: string;
  keyFallback: string;
  mod?: boolean;
  shift?: boolean;
  alt?: boolean;
}

export interface ShortcutDefinition extends ShortcutKeyCombo {
  id: ShortcutId;
  group: ShortcutGroupId;
  labelKey: string;
}

/** 仅持久化与默认值不同的覆盖：null = 已取消/禁用；Combo = 自定义键位；缺失 = 沿用默认。 */
export type ShortcutOverrides = Partial<Record<ShortcutId, ShortcutKeyCombo | null>>;

export type ShortcutValidationErrorReason =
  "modifier_only" | "missing_modifier" | "reserved_browser" | "unsupported_key";

export type ShortcutValidationResult =
  { ok: true; combo: ShortcutKeyCombo } | { ok: false; reason: ShortcutValidationErrorReason };

export type ShortcutMutationResult =
  { ok: true; clearedConflictId?: ShortcutId } | { ok: false; conflictId: ShortcutId };

export interface ShortcutRegistrationOptions {
  enabled?: () => boolean;
  allowWhenModalOpen?: boolean | (() => boolean);
  priority?: number;
}

export type ShortcutHandler = (event: KeyboardEvent) => boolean | void;

export interface ShortcutsHelpController {
  open: () => void;
}

export const SHORTCUT_GROUPS: readonly ShortcutGroupId[] = ["switch", "chat", "workspace"];

export const PC_SHORTCUTS: readonly ShortcutDefinition[] = [
  {
    id: "switch-project",
    group: "switch",
    labelKey: "shortcuts.actions.switchProject",
    code: "KeyK",
    keyFallback: "k",
    mod: true,
  },
  {
    id: "switch-device",
    group: "switch",
    labelKey: "shortcuts.actions.switchDevice",
    code: "KeyJ",
    keyFallback: "j",
    mod: true,
  },
  {
    id: "shuttle-project-device",
    group: "switch",
    labelKey: "shortcuts.actions.shuttleProjectDevice",
    code: "KeyK",
    keyFallback: "k",
    mod: true,
    shift: true,
  },
  {
    id: "prev-channel",
    group: "switch",
    labelKey: "shortcuts.actions.prevChannel",
    code: "BracketLeft",
    keyFallback: "[",
    mod: true,
  },
  {
    id: "next-channel",
    group: "switch",
    labelKey: "shortcuts.actions.nextChannel",
    code: "BracketRight",
    keyFallback: "]",
    mod: true,
  },
  {
    id: "focus-composer",
    group: "chat",
    labelKey: "shortcuts.actions.focusComposer",
    code: "KeyI",
    keyFallback: "i",
    mod: true,
  },
  {
    id: "search-messages",
    group: "chat",
    labelKey: "shortcuts.actions.searchMessages",
    code: "KeyF",
    keyFallback: "f",
    mod: true,
  },
  {
    id: "switch-tab-chat",
    group: "chat",
    labelKey: "shortcuts.actions.switchTabChat",
    code: "Digit1",
    keyFallback: "1",
    alt: true,
  },
  {
    id: "switch-tab-tasks",
    group: "chat",
    labelKey: "shortcuts.actions.switchTabTasks",
    code: "Digit2",
    keyFallback: "2",
    alt: true,
  },
  {
    id: "toggle-left-sidebar",
    group: "workspace",
    labelKey: "shortcuts.actions.toggleLeftSidebar",
    code: "KeyB",
    keyFallback: "b",
    mod: true,
  },
  {
    id: "toggle-right-panel",
    group: "workspace",
    labelKey: "shortcuts.actions.toggleRightPanel",
    code: "Backslash",
    keyFallback: "\\",
    mod: true,
  },
  {
    id: "toggle-assistant",
    group: "workspace",
    labelKey: "shortcuts.actions.toggleAssistant",
    code: "KeyA",
    keyFallback: "a",
    mod: true,
    shift: true,
  },
  {
    id: "open-settings",
    group: "workspace",
    labelKey: "shortcuts.actions.openSettings",
    code: "Comma",
    keyFallback: ",",
    mod: true,
  },
  {
    id: "show-shortcuts",
    group: "workspace",
    labelKey: "shortcuts.actions.showShortcuts",
    code: "Slash",
    keyFallback: "/",
    mod: true,
  },
];

const SHORTCUT_BY_ID: ReadonlyMap<ShortcutId, ShortcutDefinition> = new Map(
  PC_SHORTCUTS.map((definition) => [definition.id, definition]),
);

interface CodeDescriptor {
  label: string;
  keyFallback: string;
  aria: string;
}

const CODE_DESCRIPTORS: Record<string, CodeDescriptor> = {
  BracketLeft: { label: "[", keyFallback: "[", aria: "[" },
  BracketRight: { label: "]", keyFallback: "]", aria: "]" },
  Backslash: { label: "\\", keyFallback: "\\", aria: "\\" },
  Comma: { label: ",", keyFallback: ",", aria: "," },
  Period: { label: ".", keyFallback: ".", aria: "." },
  Slash: { label: "/", keyFallback: "/", aria: "/" },
  Semicolon: { label: ";", keyFallback: ";", aria: ";" },
  Quote: { label: "'", keyFallback: "'", aria: "'" },
  Backquote: { label: "`", keyFallback: "`", aria: "`" },
  Minus: { label: "-", keyFallback: "-", aria: "-" },
  Equal: { label: "=", keyFallback: "=", aria: "=" },
  ArrowUp: { label: "↑", keyFallback: "arrowup", aria: "ArrowUp" },
  ArrowDown: { label: "↓", keyFallback: "arrowdown", aria: "ArrowDown" },
  ArrowLeft: { label: "←", keyFallback: "arrowleft", aria: "ArrowLeft" },
  ArrowRight: { label: "→", keyFallback: "arrowright", aria: "ArrowRight" },
  Home: { label: "Home", keyFallback: "home", aria: "Home" },
  End: { label: "End", keyFallback: "end", aria: "End" },
  PageUp: { label: "PgUp", keyFallback: "pageup", aria: "PageUp" },
  PageDown: { label: "PgDn", keyFallback: "pagedown", aria: "PageDown" },
};

for (let codePoint = 65; codePoint <= 90; codePoint += 1) {
  const letter = String.fromCharCode(codePoint);
  CODE_DESCRIPTORS[`Key${letter}`] = {
    label: letter,
    keyFallback: letter.toLowerCase(),
    aria: letter,
  };
}

for (let digit = 0; digit <= 9; digit += 1) {
  const char = String(digit);
  CODE_DESCRIPTORS[`Digit${char}`] = {
    label: char,
    keyFallback: char,
    aria: char,
  };
}

for (let fn = 1; fn <= 12; fn += 1) {
  const name = `F${fn}`;
  CODE_DESCRIPTORS[name] = {
    label: name,
    keyFallback: name.toLowerCase(),
    aria: name,
  };
}

const MODIFIER_CODES = new Set([
  "ControlLeft",
  "ControlRight",
  "MetaLeft",
  "MetaRight",
  "ShiftLeft",
  "ShiftRight",
  "AltLeft",
  "AltRight",
  "OSLeft",
  "OSRight",
]);

const MODIFIER_KEYS = new Set(["Control", "Meta", "Shift", "Alt", "OS", "AltGraph"]);

const UNSUPPORTED_PRIMARY_CODES = new Set([
  "Escape",
  "Tab",
  "Enter",
  "NumpadEnter",
  "Space",
  "CapsLock",
  "Backspace",
  "Delete",
  "Insert",
  "ContextMenu",
  "PrintScreen",
  "ScrollLock",
  "Pause",
  "NumLock",
]);

const RESERVED_MOD_CODES = new Set(["KeyW", "KeyT", "KeyN", "KeyR", "KeyQ", "Tab"]);
const RESERVED_MOD_SHIFT_CODES = new Set(["KeyT", "KeyN", "KeyW", "KeyR"]);

const SHORTCUTS_HELP_KEY: InjectionKey<ShortcutsHelpController> =
  Symbol.for("conflua:shortcuts-help");

export function provideShortcutsHelp(controller: ShortcutsHelpController): void {
  provide(SHORTCUTS_HELP_KEY, controller);
}

export function useOptionalShortcutsHelp(): ShortcutsHelpController | null {
  return inject(SHORTCUTS_HELP_KEY, null);
}

export function isMacPlatform(
  nav: Pick<Navigator, "platform" | "userAgent"> | undefined = typeof navigator !== "undefined"
    ? navigator
    : undefined,
): boolean {
  if (!nav) {
    return false;
  }
  const platform = nav.platform ?? "";
  if (/mac/i.test(platform)) {
    return true;
  }
  const ua = nav.userAgent ?? "";
  return /macintosh|mac os x/i.test(ua) && !/iphone|ipad|ipod/i.test(ua);
}

export function isMobileViewport(): boolean {
  if (typeof window === "undefined") {
    return false;
  }
  if (typeof window.matchMedia === "function") {
    return window.matchMedia("(max-width: 720px)").matches;
  }
  return typeof window.innerWidth === "number" ? window.innerWidth <= 720 : false;
}

function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

function isReservedBrowserCombo(combo: ShortcutKeyCombo): boolean {
  if (!combo.mod || combo.alt) {
    return false;
  }
  if (combo.shift) {
    return RESERVED_MOD_SHIFT_CODES.has(combo.code);
  }
  return RESERVED_MOD_CODES.has(combo.code);
}

export function normalizeShortcutCombo(combo: ShortcutKeyCombo): ShortcutKeyCombo {
  const descriptor = CODE_DESCRIPTORS[combo.code];
  return {
    code: combo.code,
    keyFallback: descriptor?.keyFallback ?? combo.keyFallback.toLowerCase(),
    ...(combo.mod ? { mod: true } : {}),
    ...(combo.shift ? { shift: true } : {}),
    ...(combo.alt ? { alt: true } : {}),
  };
}

export function areShortcutCombosEqual(
  a: ShortcutKeyCombo | null | undefined,
  b: ShortcutKeyCombo | null | undefined,
): boolean {
  if (!a || !b) {
    return a === b;
  }
  return (
    a.code === b.code &&
    Boolean(a.mod) === Boolean(b.mod) &&
    Boolean(a.shift) === Boolean(b.shift) &&
    Boolean(a.alt) === Boolean(b.alt)
  );
}

function parseStoredCombo(raw: unknown): ShortcutKeyCombo | undefined {
  if (!isPlainRecord(raw)) {
    return undefined;
  }
  if (typeof raw.code !== "string" || typeof raw.keyFallback !== "string") {
    return undefined;
  }
  if (
    (raw.mod !== undefined && typeof raw.mod !== "boolean") ||
    (raw.shift !== undefined && typeof raw.shift !== "boolean") ||
    (raw.alt !== undefined && typeof raw.alt !== "boolean")
  ) {
    return undefined;
  }
  if (!CODE_DESCRIPTORS[raw.code]) {
    return undefined;
  }
  const normalized = normalizeShortcutCombo({
    code: raw.code,
    keyFallback: raw.keyFallback,
    mod: raw.mod,
    shift: raw.shift,
    alt: raw.alt,
  });
  if (!normalized.mod && !normalized.alt) {
    return undefined;
  }
  if (isReservedBrowserCombo(normalized)) {
    return undefined;
  }
  return normalized;
}

export function getShortcutDefinition(id: ShortcutId): ShortcutDefinition {
  const definition = SHORTCUT_BY_ID.get(id);
  if (!definition) {
    throw new Error(`Unknown shortcut id: ${String(id)}`);
  }
  return definition;
}

export function getDefaultShortcutBinding(id: ShortcutId): ShortcutKeyCombo {
  const { code, keyFallback, mod, shift, alt } = getShortcutDefinition(id);
  return normalizeShortcutCombo({ code, keyFallback, mod, shift, alt });
}

export function loadStoredShortcutOverrides(
  storage: JSONStorage | null = browserStorage(),
): ShortcutOverrides {
  if (!storage) {
    return {};
  }
  const raw = readJSON<unknown>(storage, clientCacheKey("keyboard-shortcuts"), {});
  if (!isPlainRecord(raw)) {
    return {};
  }
  const result: ShortcutOverrides = {};
  for (const [key, value] of Object.entries(raw)) {
    const id = key as ShortcutId;
    if (!SHORTCUT_BY_ID.has(id)) {
      continue;
    }
    if (value === null) {
      result[id] = null;
      continue;
    }
    const parsed = parseStoredCombo(value);
    if (!parsed) {
      continue;
    }
    if (areShortcutCombosEqual(parsed, getDefaultShortcutBinding(id))) {
      continue;
    }
    result[id] = parsed;
  }
  return result;
}

const overrides = ref<ShortcutOverrides>(loadStoredShortcutOverrides());
const recordingActive = ref(false);

function persistOverrides(
  next: ShortcutOverrides,
  storage: JSONStorage | null = browserStorage(),
): void {
  if (!storage) {
    return;
  }
  const key = clientCacheKey("keyboard-shortcuts");
  if (Object.keys(next).length === 0) {
    storage.removeItem(key);
    return;
  }
  writeJSON(storage, key, next);
}

export function getEffectiveShortcutBinding(id: ShortcutId): ShortcutKeyCombo | null {
  if (Object.prototype.hasOwnProperty.call(overrides.value, id)) {
    const override = overrides.value[id];
    if (override === null) {
      return null;
    }
    if (override) {
      return override;
    }
  }
  return getDefaultShortcutBinding(id);
}

export function isShortcutCustomized(id: ShortcutId): boolean {
  if (!Object.prototype.hasOwnProperty.call(overrides.value, id)) {
    return false;
  }
  const override = overrides.value[id];
  if (override === null) {
    return true;
  }
  return Boolean(override && !areShortcutCombosEqual(override, getDefaultShortcutBinding(id)));
}

export function hasAnyShortcutOverrides(): boolean {
  return PC_SHORTCUTS.some((definition) => isShortcutCustomized(definition.id));
}

export function findShortcutConflict(
  combo: ShortcutKeyCombo,
  excludeId?: ShortcutId,
): ShortcutId | undefined {
  const normalized = normalizeShortcutCombo(combo);
  for (const definition of PC_SHORTCUTS) {
    if (definition.id === excludeId) {
      continue;
    }
    const effective = getEffectiveShortcutBinding(definition.id);
    if (effective && areShortcutCombosEqual(effective, normalized)) {
      return definition.id;
    }
  }
  return undefined;
}

export function setShortcutBinding(
  id: ShortcutId,
  combo: ShortcutKeyCombo,
  options?: { replaceConflict?: boolean },
): ShortcutMutationResult {
  const normalized = normalizeShortcutCombo(combo);
  const conflictId = findShortcutConflict(normalized, id);
  if (conflictId && !options?.replaceConflict) {
    return { ok: false, conflictId };
  }
  const next: ShortcutOverrides = { ...overrides.value };
  if (conflictId && options?.replaceConflict) {
    next[conflictId] = null;
  }
  if (areShortcutCombosEqual(normalized, getDefaultShortcutBinding(id))) {
    delete next[id];
  } else {
    next[id] = normalized;
  }
  overrides.value = next;
  persistOverrides(next);
  return conflictId ? { ok: true, clearedConflictId: conflictId } : { ok: true };
}

export function clearShortcutBinding(id: ShortcutId): void {
  const next: ShortcutOverrides = { ...overrides.value, [id]: null };
  overrides.value = next;
  persistOverrides(next);
}

export function resetShortcutBinding(
  id: ShortcutId,
  options?: { replaceConflict?: boolean },
): ShortcutMutationResult {
  return setShortcutBinding(id, getDefaultShortcutBinding(id), options);
}

export function resetAllShortcuts(): void {
  overrides.value = {};
  persistOverrides({});
}

export function setShortcutRecording(active: boolean): void {
  recordingActive.value = active;
}

export function isShortcutRecording(): boolean {
  return recordingActive.value;
}

export function captureShortcutFromEvent(
  event: KeyboardEvent,
  isMac: boolean = isMacPlatform(),
): ShortcutValidationResult {
  if (MODIFIER_CODES.has(event.code) || MODIFIER_KEYS.has(event.key)) {
    return { ok: false, reason: "modifier_only" };
  }
  if (
    !event.code ||
    event.code === "Unidentified" ||
    event.code === "Dead" ||
    event.key === "Dead" ||
    event.key === "Unidentified"
  ) {
    return { ok: false, reason: "unsupported_key" };
  }

  const mod = isMac ? event.metaKey : event.ctrlKey;
  const extraPlatformModifier = isMac ? event.ctrlKey : event.metaKey;
  const shift = event.shiftKey;
  const alt = event.altKey;

  const candidate: ShortcutKeyCombo = {
    code: event.code,
    keyFallback: CODE_DESCRIPTORS[event.code]?.keyFallback ?? event.key.toLowerCase(),
    ...(mod ? { mod: true } : {}),
    ...(shift ? { shift: true } : {}),
    ...(alt ? { alt: true } : {}),
  };

  if (isReservedBrowserCombo(candidate)) {
    return { ok: false, reason: "reserved_browser" };
  }
  if (UNSUPPORTED_PRIMARY_CODES.has(event.code)) {
    return { ok: false, reason: "unsupported_key" };
  }
  if (!mod && !alt) {
    return { ok: false, reason: "missing_modifier" };
  }
  if (extraPlatformModifier || !CODE_DESCRIPTORS[event.code]) {
    return { ok: false, reason: "unsupported_key" };
  }

  return { ok: true, combo: normalizeShortcutCombo(candidate) };
}

function getPrimaryKeyLabel(combo: ShortcutKeyCombo): string {
  return CODE_DESCRIPTORS[combo.code]?.label ?? combo.keyFallback.toUpperCase();
}

function getPrimaryAriaKey(combo: ShortcutKeyCombo): string {
  return CODE_DESCRIPTORS[combo.code]?.aria ?? combo.keyFallback.toUpperCase();
}

export function formatShortcutComboKeys(
  combo: ShortcutKeyCombo,
  isMac: boolean = isMacPlatform(),
): string[] {
  const keys: string[] = [];
  if (isMac) {
    if (combo.mod) {
      keys.push("⌘");
    }
    if (combo.alt) {
      keys.push("⌥");
    }
    if (combo.shift) {
      keys.push("⇧");
    }
  } else {
    if (combo.mod) {
      keys.push("Ctrl");
    }
    if (combo.alt) {
      keys.push("Alt");
    }
    if (combo.shift) {
      keys.push("Shift");
    }
  }
  keys.push(getPrimaryKeyLabel(combo));
  return keys;
}

export function formatShortcutComboText(
  combo: ShortcutKeyCombo,
  isMac: boolean = isMacPlatform(),
): string {
  const keys = formatShortcutComboKeys(combo, isMac);
  return isMac ? keys.join("") : keys.join(" + ");
}

export function formatShortcutKeys(id: ShortcutId, isMac: boolean = isMacPlatform()): string[] {
  const combo = getEffectiveShortcutBinding(id);
  return combo ? formatShortcutComboKeys(combo, isMac) : [];
}

export function formatShortcutText(id: ShortcutId, isMac: boolean = isMacPlatform()): string {
  const combo = getEffectiveShortcutBinding(id);
  return combo ? formatShortcutComboText(combo, isMac) : "";
}

export function formatAriaKeyshortcuts(
  id: ShortcutId,
  isMac: boolean = isMacPlatform(),
): string | undefined {
  const combo = getEffectiveShortcutBinding(id);
  if (!combo) {
    return undefined;
  }
  const parts: string[] = [];
  if (combo.mod) {
    parts.push(isMac ? "Meta" : "Control");
  }
  if (combo.alt) {
    parts.push("Alt");
  }
  if (combo.shift) {
    parts.push("Shift");
  }
  parts.push(getPrimaryAriaKey(combo));
  return parts.join("+");
}

export function matchesShortcutEvent(
  event: KeyboardEvent,
  combo: ShortcutKeyCombo,
  isMac: boolean = isMacPlatform(),
): boolean {
  if (event.isComposing || event.keyCode === 229 || event.repeat) {
    return false;
  }
  const expectedMod = Boolean(combo.mod);
  const expectedShift = Boolean(combo.shift);
  const expectedAlt = Boolean(combo.alt);

  if (isMac) {
    if (event.metaKey !== expectedMod || event.ctrlKey) {
      return false;
    }
  } else if (event.ctrlKey !== expectedMod || event.metaKey) {
    return false;
  }

  if (event.shiftKey !== expectedShift || event.altKey !== expectedAlt) {
    return false;
  }

  if (event.code && event.code !== "Unidentified") {
    return event.code === combo.code;
  }
  return event.key.toLowerCase() === combo.keyFallback.toLowerCase();
}

export function hasBlockingModalOpen(
  doc: Pick<Document, "querySelector"> | undefined = typeof document !== "undefined"
    ? document
    : undefined,
): boolean {
  if (!doc || typeof doc.querySelector !== "function") {
    return false;
  }
  return doc.querySelector('[role="dialog"][data-state="open"]:not(.model-popover)') !== null;
}

export function isEventInMonacoEditor(
  event: Pick<KeyboardEvent, "target">,
  doc: Pick<Document, "activeElement"> | undefined = typeof document !== "undefined"
    ? document
    : undefined,
): boolean {
  const target = event.target;
  if (typeof Element !== "undefined" && target instanceof Element) {
    if (target.closest(".monaco-editor") !== null) {
      return true;
    }
  }
  const active = doc?.activeElement;
  if (typeof Element !== "undefined" && active instanceof Element) {
    return active.closest(".monaco-editor") !== null;
  }
  return false;
}

interface RegisteredShortcut {
  id: ShortcutId;
  handler: ShortcutHandler;
  options: ShortcutRegistrationOptions;
  order: number;
}

const registrations: RegisteredShortcut[] = [];
let nextOrder = 1;
let listenerAttached = false;

function handleGlobalKeydown(event: KeyboardEvent): void {
  if (isShortcutRecording() || isAndroidShell() || isMobileViewport()) {
    return;
  }
  const isMac = isMacPlatform();
  const modalOpen = hasBlockingModalOpen();
  const inMonaco = isEventInMonacoEditor(event);
  const ordered = [...registrations].sort((a, b) => {
    const priorityDiff = (b.options.priority ?? 0) - (a.options.priority ?? 0);
    return priorityDiff !== 0 ? priorityDiff : b.order - a.order;
  });

  for (const entry of ordered) {
    const combo = getEffectiveShortcutBinding(entry.id);
    if (!combo || !matchesShortcutEvent(event, combo, isMac)) {
      continue;
    }
    if (inMonaco && combo.mod) {
      continue;
    }
    if (entry.options.enabled && !entry.options.enabled()) {
      continue;
    }
    if (modalOpen) {
      const allowWhenModalOpen =
        typeof entry.options.allowWhenModalOpen === "function"
          ? entry.options.allowWhenModalOpen()
          : Boolean(entry.options.allowWhenModalOpen);
      if (!allowWhenModalOpen) {
        continue;
      }
    }
    const result = entry.handler(event);
    if (result !== false) {
      event.preventDefault();
      event.stopPropagation();
      return;
    }
  }
}

function attachGlobalListener(): void {
  if (
    listenerAttached ||
    typeof window === "undefined" ||
    typeof window.addEventListener !== "function"
  ) {
    return;
  }
  window.addEventListener("keydown", handleGlobalKeydown);
  listenerAttached = true;
}

function detachGlobalListener(): void {
  if (
    !listenerAttached ||
    typeof window === "undefined" ||
    typeof window.removeEventListener !== "function"
  ) {
    return;
  }
  window.removeEventListener("keydown", handleGlobalKeydown);
  listenerAttached = false;
}

export function registerKeyboardShortcut(
  id: ShortcutId,
  handler: ShortcutHandler,
  options: ShortcutRegistrationOptions = {},
): () => void {
  const entry: RegisteredShortcut = {
    id,
    handler,
    options,
    order: nextOrder++,
  };
  registrations.push(entry);
  attachGlobalListener();

  let removed = false;
  return () => {
    if (removed) {
      return;
    }
    removed = true;
    const index = registrations.indexOf(entry);
    if (index !== -1) {
      registrations.splice(index, 1);
    }
    if (registrations.length === 0) {
      detachGlobalListener();
    }
  };
}

export function useKeyboardShortcut(
  id: ShortcutId,
  handler: ShortcutHandler,
  options: ShortcutRegistrationOptions = {},
): () => void {
  let stop: (() => void) | undefined;
  const start = () => {
    if (!stop) {
      stop = registerKeyboardShortcut(id, handler, options);
    }
  };
  const cleanup = () => {
    stop?.();
    stop = undefined;
  };

  if (getCurrentInstance()) {
    onMounted(start);
    onBeforeUnmount(cleanup);
  } else {
    start();
    if (getCurrentScope()) {
      onScopeDispose(cleanup);
    }
  }

  return cleanup;
}

export function reloadKeyboardShortcutsFromStorage(
  storage: JSONStorage | null = browserStorage(),
): void {
  overrides.value = loadStoredShortcutOverrides(storage);
}

export function resetKeyboardShortcutsForTest(options?: { reloadFromStorage?: boolean }): void {
  registrations.length = 0;
  detachGlobalListener();
  recordingActive.value = false;
  overrides.value = options?.reloadFromStorage ? loadStoredShortcutOverrides() : {};
}
