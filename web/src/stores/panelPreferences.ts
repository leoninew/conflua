import { defineStore } from "pinia";
import { ref } from "vue";

import { appCacheKey } from "@/services/cacheKeys";
import { browserStorage, readJSON, writeJSON } from "@/services/storage";

type Panel = "navigation" | "details";
export type DrawerWidthKey = "assistant" | "memberActivity" | "detailsDrawer" | "detailsPanel";
export type TaskViewMode = "list" | "dag";
type PanelPreferences = Record<Panel, boolean>;
type PanelWidths = Partial<Record<DrawerWidthKey, number>>;
type StoredPreferences = PanelPreferences & { taskView: TaskViewMode; widths: PanelWidths };

const DRAWER_WIDTH_KEYS: readonly DrawerWidthKey[] = [
  "assistant",
  "memberActivity",
  "detailsDrawer",
  "detailsPanel",
];

function parseWidths(raw: unknown): PanelWidths {
  if (!raw || typeof raw !== "object") {
    return {};
  }
  const source = raw as Partial<Record<DrawerWidthKey, unknown>>;
  const result: PanelWidths = {};
  for (const key of DRAWER_WIDTH_KEYS) {
    const candidate = source[key];
    if (typeof candidate === "number" && Number.isFinite(candidate) && candidate > 0) {
      result[key] = Math.round(candidate);
    }
  }
  return result;
}

function loadPreferences(): StoredPreferences {
  const defaults: StoredPreferences = {
    navigation: false,
    details: true,
    taskView: "list",
    widths: {},
  };
  try {
    const storage = browserStorage();
    const saved = storage ? readJSON<unknown>(storage, appCacheKey("panels"), null) : null;
    if (!saved || typeof saved !== "object") {
      return defaults;
    }
    const value = saved as Partial<Record<keyof StoredPreferences, unknown>>;
    return {
      navigation: typeof value.navigation === "boolean" ? value.navigation : false,
      details: typeof value.details === "boolean" ? value.details : true,
      taskView: value.taskView === "dag" || value.taskView === "list" ? value.taskView : "list",
      widths: parseWidths(value.widths),
    };
  } catch {
    return defaults;
  }
}

export const usePanelPreferencesStore = defineStore("panelPreferences", () => {
  const initial = loadPreferences();
  const collapsed = ref<PanelPreferences>({
    navigation: initial.navigation,
    details: initial.details,
  });
  const taskView = ref<TaskViewMode>(initial.taskView);
  const widths = ref<PanelWidths>(initial.widths);

  function persist(): void {
    try {
      const storage = browserStorage();
      if (storage) {
        writeJSON(storage, appCacheKey("panels"), {
          ...collapsed.value,
          taskView: taskView.value,
          widths: widths.value,
        });
      }
    } catch {
      // Keep the current session usable when browser storage is unavailable.
    }
  }

  function setCollapsed(panel: Panel, value: boolean): void {
    if (collapsed.value[panel] === value) {
      return;
    }
    collapsed.value[panel] = value;
    persist();
  }

  function setTaskView(mode: TaskViewMode): void {
    if (taskView.value === mode) {
      return;
    }
    taskView.value = mode;
    persist();
  }

  function setWidth(key: DrawerWidthKey, value: number): void {
    if (!Number.isFinite(value) || value <= 0) {
      return;
    }
    const rounded = Math.round(value);
    if (widths.value[key] === rounded) {
      return;
    }
    widths.value = { ...widths.value, [key]: rounded };
    persist();
  }

  function reset(): void {
    const next = loadPreferences();
    collapsed.value = {
      navigation: next.navigation,
      details: next.details,
    };
    taskView.value = next.taskView;
    widths.value = next.widths;
  }

  return { collapsed, taskView, widths, setCollapsed, setTaskView, setWidth, reset };
});
