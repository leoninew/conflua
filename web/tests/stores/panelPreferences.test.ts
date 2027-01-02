import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { usePanelPreferencesStore } from "@/stores/panelPreferences";
import type * as storage from "@/services/storage";
import { appCacheKey } from "@/services/cacheKeys";
import {
  enableRemoteMode,
  resetRemoteContextForTest,
  selectInstance,
} from "@/services/remoteContext";

const saved = vi.hoisted(() => new Map<string, string>());
vi.mock("@/services/storage", async (importOriginal) => ({
  ...(await importOriginal<typeof storage>()),
  browserStorage: () => ({
    getItem: (key: string) => saved.get(key) ?? null,
    setItem: (key: string, value: string) => saved.set(key, value),
    removeItem: (key: string) => saved.delete(key),
  }),
}));

describe("panel preferences", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
    saved.clear();
    setActivePinia(createPinia());
  });

  afterEach(() => {
    resetRemoteContextForTest();
  });

  it("restores each panel's last state and task view mode in a new session", () => {
    const store = usePanelPreferencesStore();
    expect(store.collapsed).toEqual({ navigation: false, details: true });
    expect(store.taskView).toBe("list");
    store.setCollapsed("navigation", true);
    store.setCollapsed("details", false);
    store.setCollapsed("navigation", false);
    store.setTaskView("dag");
    store.setWidth("assistant", 520.4);
    store.setWidth("memberActivity", 980);
    store.setWidth("detailsDrawer", 410);
    store.setWidth("detailsPanel", 360);

    setActivePinia(createPinia());
    const restored = usePanelPreferencesStore();
    expect(restored.collapsed).toEqual({ navigation: false, details: false });
    expect(restored.taskView).toBe("dag");
    expect(restored.widths).toEqual({
      assistant: 520,
      memberActivity: 980,
      detailsDrawer: 410,
      detailsPanel: 360,
    });
  });

  it("ignores invalid stored values", () => {
    saved.set(
      appCacheKey("panels"),
      '{"navigation":"false","details":false,"taskView":"board","widths":{"assistant":"bad","memberActivity":-5,"detailsDrawer":420}}',
    );
    const store = usePanelPreferencesStore();
    expect(store.collapsed).toEqual({ navigation: false, details: false });
    expect(store.taskView).toBe("list");
    expect(store.widths).toEqual({ detailsDrawer: 420 });
  });

  it("reloads instance-scoped panel preferences on switch and reset()", () => {
    enableRemoteMode("pc-home-01");
    const store = usePanelPreferencesStore();
    store.setCollapsed("navigation", true);
    store.setTaskView("dag");
    store.setWidth("assistant", 600);

    selectInstance("pc-work-02");
    store.reset();
    expect(store.collapsed).toEqual({ navigation: false, details: true });
    expect(store.taskView).toBe("list");
    expect(store.widths).toEqual({});

    store.setCollapsed("details", false);
    store.setWidth("assistant", 480);
    selectInstance("pc-home-01");
    store.reset();
    expect(store.collapsed).toEqual({ navigation: true, details: true });
    expect(store.taskView).toBe("dag");
    expect(store.widths).toEqual({ assistant: 600 });
  });
});
