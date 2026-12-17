<template>
  <AppDialog
    :open="open"
    :title="t('shortcuts.title')"
    :busy="false"
    content-class="shortcuts-help-dialog"
    @close="handleClose"
    @update:open="handleUpdateOpen"
  >
    <div class="shortcuts-help-body">
      <section v-for="group in groups" :key="group.id" class="shortcuts-help-group">
        <h3 class="shortcuts-help-group-title">{{ group.title }}</h3>
        <ul class="shortcuts-help-list">
          <li v-for="item in group.items" :key="item.id" class="shortcuts-help-row">
            <span class="shortcuts-help-label">{{ item.label }}</span>
            <span v-if="item.keys.length > 0" class="shortcuts-help-keys">
              <kbd
                v-for="(key, index) in item.keys"
                :key="`${item.id}:${index}:${key}`"
                class="shortcuts-help-kbd"
              >
                {{ key }}
              </kbd>
            </span>
            <span v-else class="shortcuts-help-unset">{{ t("shortcuts.unset") }}</span>
          </li>
        </ul>
      </section>
    </div>

    <footer class="shortcuts-help-footer">
      <button type="button" class="shortcuts-help-settings-link" @click="openShortcutSettings">
        <span>{{ t("shortcuts.manageInSettings") }}</span>
        <AppIcon name="arrow" />
      </button>
    </footer>
  </AppDialog>
</template>

<script setup lang="ts">
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRouter } from "vue-router";

  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import {
    PC_SHORTCUTS,
    SHORTCUT_GROUPS,
    formatShortcutKeys,
    isMacPlatform,
  } from "@/services/keyboardShortcuts";
  import { isDesktopShell, useRemoteContext } from "@/services/remoteContext";

  defineProps<{ open: boolean }>();
  const emit = defineEmits<{ close: []; "update:open": [open: boolean] }>();

  const { t } = useI18n();
  const router = useRouter();
  const remote = useRemoteContext();
  const isMac = isMacPlatform();

  const composerStaticItems = computed(() => [
    {
      id: "composer-send-message",
      label: t("shortcuts.actions.sendMessage"),
      keys: ["Enter"],
    },
    {
      id: "composer-insert-newline",
      label: t("shortcuts.actions.insertNewline"),
      keys: [isMac ? "⇧" : "Shift", "Enter"],
    },
  ]);

  const groups = computed(() =>
    SHORTCUT_GROUPS.map((group) => ({
      id: group,
      title: t(`shortcuts.groups.${group}`),
      items: [
        ...PC_SHORTCUTS.filter((item) => item.group === group).map((item) => ({
          id: item.id,
          label: t(item.labelKey),
          keys: formatShortcutKeys(item.id, isMac),
        })),
        ...(group === "chat" ? composerStaticItems.value : []),
      ],
    })),
  );

  const settingsTarget = computed(() =>
    !isDesktopShell() && remote.accessMode.value !== "local"
      ? { name: "client-settings", hash: "#settings-shortcuts" }
      : { name: "preferences", hash: "#settings-shortcuts" },
  );

  function handleClose(): void {
    emit("update:open", false);
    emit("close");
  }

  function handleUpdateOpen(nextOpen: boolean): void {
    emit("update:open", nextOpen);
    if (!nextOpen) {
      emit("close");
    }
  }

  function openShortcutSettings(): void {
    handleClose();
    void router?.push(settingsTarget.value);
  }

  defineExpose({
    openShortcutSettings,
    settingsTarget,
  });
</script>

<style scoped>
  .shortcuts-help-body {
    display: grid;
    gap: 16px;
  }

  .shortcuts-help-group {
    display: grid;
    gap: 6px;
  }

  .shortcuts-help-group-title {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 600;
  }

  .shortcuts-help-list {
    display: grid;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .shortcuts-help-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    min-height: 28px;
    padding: 3px 0;
  }

  .shortcuts-help-label {
    min-width: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }

  .shortcuts-help-keys {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .shortcuts-help-kbd {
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

  .shortcuts-help-unset {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .shortcuts-help-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    flex-wrap: wrap;
    gap: 10px 16px;
    margin-top: 16px;
    padding-top: 12px;
    border-top: 1px solid hsl(var(--border));
  }

  .shortcuts-help-settings-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 0;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--primary));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
  }

  .shortcuts-help-settings-link:hover {
    text-decoration: underline;
  }

  .shortcuts-help-settings-link :deep(svg) {
    width: 14px;
    height: 14px;
  }
</style>

<style>
  .app-dialog.shortcuts-help-dialog {
    width: min(520px, calc(100vw - 32px));
  }

  .app-dialog.shortcuts-help-dialog .dialog-heading {
    margin-bottom: 14px;
  }
</style>
