<template>
  <SettingsCard :title="t('shortcuts.settings.title')" :section-id="props.sectionId">
    <template #actions>
      <button
        type="button"
        class="remote-text-link shortcuts-reset-all-btn"
        :disabled="!hasOverrides"
        @mousedown.prevent
        @click="handleResetAll"
      >
        {{ t("shortcuts.settings.resetAll") }}
      </button>
    </template>

    <div class="shortcuts-settings">
      <p class="shortcuts-settings-description">{{ t("shortcuts.settings.description") }}</p>

      <section
        v-for="group in groups"
        :key="group.id"
        class="shortcuts-settings-group"
        :data-shortcut-group="group.id"
      >
        <h3 class="shortcuts-settings-group-title">{{ group.title }}</h3>
        <ul class="shortcuts-settings-list">
          <li
            v-for="item in group.items"
            :key="item.id"
            :ref="(el) => setRowRef(item.id, el)"
            class="shortcuts-settings-item"
            :data-shortcut-id="item.id"
            @focusout="handleRecordBlur(item.id, $event)"
          >
            <div class="shortcuts-settings-row">
              <div class="shortcuts-settings-meta">
                <span class="shortcuts-settings-label">{{ item.label }}</span>
                <span
                  v-if="item.disabled"
                  class="status-badge shortcuts-settings-badge"
                  data-status="disabled"
                >
                  {{ t("shortcuts.disabled") }}
                </span>
                <span
                  v-else-if="item.customized"
                  class="status-badge shortcuts-settings-badge"
                  data-tone="info"
                  data-status="customized"
                >
                  {{ t("shortcuts.customized") }}
                </span>
              </div>

              <div class="shortcuts-settings-controls">
                <button
                  :ref="(el) => setRecordButtonRef(item.id, el)"
                  type="button"
                  class="shortcuts-record-trigger"
                  :data-recording="recordingId === item.id ? 'true' : undefined"
                  :aria-label="
                    recordingId === item.id
                      ? t('shortcuts.settings.recordingHint')
                      : t('shortcuts.settings.editAria', { action: item.label })
                  "
                  @click="startRecording(item.id)"
                  @keydown="handleRecordKeydown(item.id, $event)"
                  @blur="handleRecordBlur(item.id, $event)"
                >
                  <span v-if="recordingId === item.id" class="shortcuts-recording-prompt">
                    {{ t("shortcuts.settings.recordingPrompt") }}
                  </span>
                  <span v-else-if="item.keys.length > 0" class="shortcuts-settings-keys">
                    <kbd
                      v-for="(key, index) in item.keys"
                      :key="`${item.id}:${index}:${key}`"
                      class="shortcuts-settings-kbd"
                    >
                      {{ key }}
                    </kbd>
                  </span>
                  <span v-else class="shortcuts-settings-unset">
                    {{ t("shortcuts.unset") }}
                  </span>
                </button>

                <div class="shortcuts-row-actions">
                  <button
                    type="button"
                    class="shortcuts-row-action"
                    data-action="edit"
                    :aria-label="t('shortcuts.settings.editAria', { action: item.label })"
                    :aria-pressed="recordingId === item.id"
                    @mousedown.prevent
                    @click="toggleRecording(item.id)"
                  >
                    {{ t("shortcuts.settings.editAction") }}
                  </button>
                  <button
                    type="button"
                    class="shortcuts-row-action"
                    data-action="clear"
                    :disabled="item.disabled"
                    :aria-label="t('shortcuts.settings.clearAria', { action: item.label })"
                    @mousedown.prevent
                    @click="handleClear(item.id)"
                  >
                    {{ t("shortcuts.settings.clearAction") }}
                  </button>
                  <button
                    type="button"
                    class="shortcuts-row-action"
                    data-action="reset"
                    :disabled="!item.customized"
                    :aria-label="t('shortcuts.settings.resetAria', { action: item.label })"
                    @mousedown.prevent
                    @click="handleReset(item.id)"
                  >
                    {{ t("shortcuts.settings.resetAction") }}
                  </button>
                </div>
              </div>
            </div>

            <div
              v-if="pendingConflict?.id === item.id"
              class="shortcuts-settings-conflict"
              role="alert"
            >
              <div class="shortcuts-settings-conflict-info">
                <span class="shortcuts-settings-conflict-combo">
                  <kbd
                    v-for="(key, index) in pendingConflictKeys"
                    :key="`conflict:${item.id}:${index}:${key}`"
                    class="shortcuts-settings-kbd"
                  >
                    {{ key }}
                  </kbd>
                </span>
                <span class="shortcuts-settings-conflict-text">
                  <span>
                    {{
                      t("shortcuts.settings.conflictMessage", {
                        action: conflictActionLabel,
                      })
                    }}
                  </span>
                  <button
                    type="button"
                    class="shortcuts-conflict-link"
                    data-action="replace-conflict"
                    @mousedown.prevent
                    @click="confirmConflict"
                  >
                    {{ t("shortcuts.settings.replaceAction") }}
                  </button>
                  <button
                    type="button"
                    class="shortcuts-conflict-link is-muted"
                    data-action="cancel-conflict"
                    @mousedown.prevent
                    @click="cancelConflict"
                  >
                    {{ t("shortcuts.settings.cancelAction") }}
                  </button>
                </span>
              </div>
            </div>

            <p
              v-else-if="inlineError?.id === item.id"
              class="shortcuts-settings-error field-error"
              role="alert"
            >
              {{ formatValidationError(inlineError.reason) }}
            </p>

            <p v-else-if="recordingId === item.id" class="shortcuts-settings-hint">
              {{ t("shortcuts.settings.recordingHint") }}
            </p>
          </li>
        </ul>
      </section>
    </div>
  </SettingsCard>
</template>

<script setup lang="ts">
  import { computed, nextTick, onBeforeUnmount, onDeactivated, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import {
    PC_SHORTCUTS,
    SHORTCUT_GROUPS,
    captureShortcutFromEvent,
    clearShortcutBinding,
    formatShortcutComboKeys,
    getDefaultShortcutBinding,
    getEffectiveShortcutBinding,
    getShortcutDefinition,
    hasAnyShortcutOverrides,
    isMacPlatform,
    isShortcutCustomized,
    resetAllShortcuts,
    resetShortcutBinding,
    setShortcutBinding,
    setShortcutRecording,
    type ShortcutId,
    type ShortcutKeyCombo,
    type ShortcutValidationErrorReason,
  } from "@/services/keyboardShortcuts";
  import { useToastsStore } from "@/stores/toasts";

  interface InlineErrorState {
    id: ShortcutId;
    reason: ShortcutValidationErrorReason;
  }

  interface PendingConflictState {
    id: ShortcutId;
    combo: ShortcutKeyCombo;
    conflictId: ShortcutId;
    source: "record" | "reset";
  }

  const props = withDefaults(defineProps<{ sectionId?: string }>(), {
    sectionId: "settings-shortcuts",
  });

  const { t } = useI18n();
  const toasts = useToastsStore();
  const isMac = isMacPlatform();

  const recordingId = ref<ShortcutId | null>(null);
  const inlineError = ref<InlineErrorState | null>(null);
  const pendingConflict = ref<PendingConflictState | null>(null);

  const rowRefs = new Map<ShortcutId, HTMLElement>();
  const recordButtonRefs = new Map<ShortcutId, HTMLButtonElement>();
  let globalListenersAttached = false;

  function setRowRef(id: ShortcutId, el: unknown): void {
    if (el && typeof el === "object") {
      rowRefs.set(id, el as HTMLElement);
    } else {
      rowRefs.delete(id);
    }
  }

  function setRecordButtonRef(id: ShortcutId, el: unknown): void {
    if (el && typeof el === "object") {
      recordButtonRefs.set(id, el as HTMLButtonElement);
    } else {
      recordButtonRefs.delete(id);
    }
  }

  function rowContains(id: ShortcutId, target: EventTarget | null): boolean {
    const row = rowRefs.get(id);
    if (!row || typeof row.contains !== "function" || !target) {
      return false;
    }
    return typeof Node !== "undefined" ? target instanceof Node && row.contains(target) : false;
  }

  function setRecordingTarget(nextId: ShortcutId | null): void {
    recordingId.value = nextId;
    setShortcutRecording(nextId !== null);
  }

  function stopRecording(): void {
    setRecordingTarget(null);
    inlineError.value = null;
    pendingConflict.value = null;
  }

  function handleWindowBlur(): void {
    if (recordingId.value !== null) {
      stopRecording();
    }
  }

  function handleOutsidePointerDown(event: PointerEvent): void {
    if (recordingId.value === null) {
      return;
    }
    if (!rowContains(recordingId.value, event.target)) {
      stopRecording();
    }
  }

  function attachGlobalListeners(): void {
    if (globalListenersAttached) {
      return;
    }
    if (typeof window !== "undefined" && typeof window.addEventListener === "function") {
      window.addEventListener("blur", handleWindowBlur);
    }
    if (typeof document !== "undefined" && typeof document.addEventListener === "function") {
      document.addEventListener("pointerdown", handleOutsidePointerDown, true);
    }
    globalListenersAttached = true;
  }

  function detachGlobalListeners(): void {
    if (!globalListenersAttached) {
      return;
    }
    if (typeof window !== "undefined" && typeof window.removeEventListener === "function") {
      window.removeEventListener("blur", handleWindowBlur);
    }
    if (typeof document !== "undefined" && typeof document.removeEventListener === "function") {
      document.removeEventListener("pointerdown", handleOutsidePointerDown, true);
    }
    globalListenersAttached = false;
  }

  watch(recordingId, (nextId) => {
    if (nextId !== null) {
      attachGlobalListeners();
    } else {
      detachGlobalListeners();
    }
  });

  onDeactivated(() => {
    stopRecording();
    detachGlobalListeners();
  });

  onBeforeUnmount(() => {
    stopRecording();
    detachGlobalListeners();
  });

  const hasOverrides = computed(() => hasAnyShortcutOverrides());

  const groups = computed(() =>
    SHORTCUT_GROUPS.map((group) => ({
      id: group,
      title: t(`shortcuts.groups.${group}`),
      items: PC_SHORTCUTS.filter((item) => item.group === group).map((item) => {
        const binding = getEffectiveShortcutBinding(item.id);
        const customized = isShortcutCustomized(item.id);
        const keys = binding ? formatShortcutComboKeys(binding, isMac) : [];
        return {
          id: item.id,
          label: t(item.labelKey),
          binding,
          keys,
          customized,
          disabled: binding === null,
        };
      }),
    })),
  );

  const pendingConflictKeys = computed(() =>
    pendingConflict.value ? formatShortcutComboKeys(pendingConflict.value.combo, isMac) : [],
  );

  const conflictActionLabel = computed(() =>
    pendingConflict.value
      ? t(getShortcutDefinition(pendingConflict.value.conflictId).labelKey)
      : "",
  );

  function formatValidationError(reason: ShortcutValidationErrorReason): string {
    if (reason === "missing_modifier") {
      return t("shortcuts.settings.errors.missing_modifier", {
        modifier: isMac ? "⌘" : "Ctrl",
        alt: isMac ? "⌥" : "Alt",
      });
    }
    return t(`shortcuts.settings.errors.${reason}`);
  }

  function startRecording(id: ShortcutId): void {
    inlineError.value = null;
    pendingConflict.value = null;
    setRecordingTarget(id);
    void nextTick(() => {
      recordButtonRefs.get(id)?.focus?.();
    });
  }

  function toggleRecording(id: ShortcutId): void {
    if (recordingId.value === id) {
      stopRecording();
      return;
    }
    startRecording(id);
  }

  function handleRecordBlur(id: ShortcutId, event?: FocusEvent): void {
    if (recordingId.value !== id) {
      return;
    }
    if (event?.relatedTarget && rowContains(id, event.relatedTarget)) {
      return;
    }
    stopRecording();
  }

  function handleRecordKeydown(id: ShortcutId, event: KeyboardEvent): void {
    if (recordingId.value !== id) {
      return;
    }
    event.preventDefault?.();
    event.stopPropagation?.();

    if (event.isComposing || event.keyCode === 229) {
      return;
    }

    const noModifiers = !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
    if (noModifiers && (event.code === "Escape" || event.key === "Escape")) {
      stopRecording();
      return;
    }
    if (
      noModifiers &&
      (event.code === "Backspace" ||
        event.code === "Delete" ||
        event.key === "Backspace" ||
        event.key === "Delete")
    ) {
      clearShortcutBinding(id);
      stopRecording();
      toasts.info({ key: "shortcuts.settings.clearedToast" });
      return;
    }

    const validation = captureShortcutFromEvent(event, isMac);
    if (!validation.ok) {
      pendingConflict.value = null;
      if (validation.reason === "modifier_only") {
        return;
      }
      inlineError.value = { id, reason: validation.reason };
      return;
    }

    inlineError.value = null;
    const result = setShortcutBinding(id, validation.combo);
    if (!result.ok) {
      pendingConflict.value = {
        id,
        combo: validation.combo,
        conflictId: result.conflictId,
        source: "record",
      };
      return;
    }

    stopRecording();
    toasts.success({ key: "shortcuts.settings.savedToast" });
  }

  function confirmConflict(): void {
    const conflict = pendingConflict.value;
    if (!conflict) {
      return;
    }
    if (conflict.source === "reset") {
      resetShortcutBinding(conflict.id, { replaceConflict: true });
      stopRecording();
      toasts.success({ key: "shortcuts.settings.resetToast" });
      return;
    }
    setShortcutBinding(conflict.id, conflict.combo, { replaceConflict: true });
    stopRecording();
    toasts.success({ key: "shortcuts.settings.savedToast" });
  }

  function cancelConflict(): void {
    stopRecording();
  }

  function handleClear(id: ShortcutId): void {
    clearShortcutBinding(id);
    if (recordingId.value === id) {
      stopRecording();
    } else {
      inlineError.value = null;
      pendingConflict.value = null;
    }
    toasts.info({ key: "shortcuts.settings.clearedToast" });
  }

  function handleReset(id: ShortcutId): void {
    if (recordingId.value === id) {
      stopRecording();
    }
    inlineError.value = null;
    pendingConflict.value = null;
    const result = resetShortcutBinding(id);
    if (!result.ok) {
      pendingConflict.value = {
        id,
        combo: getDefaultShortcutBinding(id),
        conflictId: result.conflictId,
        source: "reset",
      };
      return;
    }
    toasts.success({ key: "shortcuts.settings.resetToast" });
  }

  function handleResetAll(): void {
    stopRecording();
    resetAllShortcuts();
    toasts.success({ key: "shortcuts.settings.resetAllDone" });
  }

  defineExpose({
    recordingId,
    inlineError,
    pendingConflict,
    startRecording,
    toggleRecording,
    stopRecording,
    handleRecordKeydown,
    handleRecordBlur,
    confirmConflict,
    cancelConflict,
    handleClear,
    handleReset,
    handleResetAll,
    formatValidationError,
  });
</script>

<style scoped>
  .shortcuts-settings {
    display: grid;
    gap: 16px;
  }

  .shortcuts-settings-description {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .shortcuts-settings-group {
    display: grid;
    gap: 6px;
  }

  .shortcuts-settings-group-title {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 600;
  }

  .shortcuts-settings-list {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
    border-top: 1px solid hsl(var(--border) / 0.65);
  }

  .shortcuts-settings-item {
    display: grid;
    gap: 6px;
    padding: 8px 0;
    border-bottom: 1px solid hsl(var(--border) / 0.65);
  }

  .shortcuts-settings-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px 12px;
    min-height: 32px;
  }

  .shortcuts-settings-meta {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px 8px;
    min-width: 0;
    flex: 1 1 180px;
  }

  .shortcuts-settings-label {
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }

  .shortcuts-settings-badge {
    flex-shrink: 0;
  }

  .shortcuts-settings-controls {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
    margin-inline-start: auto;
  }

  .shortcuts-record-trigger {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 112px;
    min-height: 30px;
    padding: 3px 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    transition:
      border-color 120ms ease,
      background-color 120ms ease;
  }

  .shortcuts-record-trigger:hover {
    border-color: hsl(var(--muted-foreground) / 0.55);
    background: hsl(var(--muted) / 0.5);
  }

  .shortcuts-record-trigger:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 1px;
  }

  .shortcuts-record-trigger[data-recording="true"] {
    border-color: hsl(var(--primary));
    background: hsl(var(--primary) / 0.08);
    color: hsl(var(--primary));
  }

  .shortcuts-recording-prompt {
    font-weight: 500;
    white-space: nowrap;
  }

  .shortcuts-settings-keys {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .shortcuts-settings-kbd {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 22px;
    height: 22px;
    padding: 0 6px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--muted) / 0.7);
    color: hsl(var(--foreground));
    font-family: inherit;
    font-size: var(--font-size-caption);
    line-height: 1;
    font-weight: 500;
  }

  .shortcuts-settings-unset {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .shortcuts-row-actions {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .shortcuts-row-action {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-height: 28px;
    padding: 3px 8px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    white-space: nowrap;
    transition:
      color 120ms ease,
      background-color 120ms ease,
      border-color 120ms ease;
  }

  .shortcuts-row-action:hover:not(:disabled) {
    border-color: hsl(var(--border));
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .shortcuts-row-action[aria-pressed="true"] {
    color: hsl(var(--primary));
    background: hsl(var(--primary) / 0.08);
  }

  .shortcuts-row-action:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 1px;
  }

  .shortcuts-row-action:disabled {
    opacity: 0.45;
  }

  .shortcuts-settings-hint,
  .shortcuts-settings-error {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .shortcuts-settings-hint {
    color: hsl(var(--muted-foreground));
  }

  .shortcuts-settings-conflict {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px 12px;
    padding: 8px 10px;
    border: 1px solid hsl(var(--warning) / 0.35);
    border-radius: var(--radius-sm);
    background: hsl(var(--warning) / 0.08);
  }

  .shortcuts-settings-conflict-info {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px 8px;
    min-width: 0;
    flex: 1 1 220px;
  }

  .shortcuts-settings-conflict-combo {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .shortcuts-settings-conflict-text {
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .shortcuts-conflict-link {
    display: inline;
    margin-inline-start: 8px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--primary));
    font: inherit;
    text-decoration: none;
    white-space: nowrap;
    cursor: pointer;
  }

  .shortcuts-conflict-link:hover {
    text-decoration: underline;
  }

  .shortcuts-conflict-link:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
  }

  .shortcuts-conflict-link.is-muted {
    color: hsl(var(--muted-foreground));
  }

  .shortcuts-conflict-link.is-muted:hover {
    color: hsl(var(--foreground));
  }
</style>
