import { defineStore } from "pinia";
import { ref } from "vue";

import { appCacheKey } from "@/services/cacheKeys";
import { browserStorage, readJSON, writeJSON } from "@/services/storage";

type Panel = "navigation" | "details";
export type TaskViewMode = "list" | "dag";
type PanelPreferences = Record<Panel, boolean>;
type StoredPreferences = PanelPreferences & { taskView: TaskViewMode };

function loadPreferences(): StoredPreferences {
  const defaults: StoredPreferences = { navigation: false, details: false, taskView: "list" };
  try {
    const storage = browserStorage();
    const saved = storage ? readJSON<unknown>(storage, appCacheKey("panels"), null) : null;
    if (!saved || typeof saved !== "object") {
      return defaults;
    }
    const value = saved as Partial<Record<keyof StoredPreferences, unknown>>;
    return {
      navigation: typeof value.navigation === "boolean" ? value.navigation : false,
      details: typeof value.details === "boolean" ? value.details : false,
      taskView: value.taskView === "dag" || value.taskView === "list" ? value.taskView : "list",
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

  function persist(): void {
    try {
      const storage = browserStorage();
      if (storage) {
        writeJSON(storage, appCacheKey("panels"), {
          ...collapsed.value,
          taskView: taskView.value,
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

  function reset(): void {
    const next = loadPreferences();
    collapsed.value = {
      navigation: next.navigation,
      details: next.details,
    };
    taskView.value = next.taskView;
  }

  return { collapsed, taskView, setCollapsed, setTaskView, reset };
});
