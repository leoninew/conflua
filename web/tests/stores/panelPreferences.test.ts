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

    setActivePinia(createPinia());
    const restored = usePanelPreferencesStore();
    expect(restored.collapsed).toEqual({ navigation: false, details: false });
    expect(restored.taskView).toBe("dag");
  });

  it("ignores invalid stored values", () => {
    saved.set(appCacheKey("panels"), '{"navigation":"false","details":false,"taskView":"board"}');
    const store = usePanelPreferencesStore();
    expect(store.collapsed).toEqual({ navigation: false, details: false });
    expect(store.taskView).toBe("list");
  });

  it("reloads instance-scoped panel preferences on switch and reset()", () => {
    enableRemoteMode("pc-home-01");
    const store = usePanelPreferencesStore();
    store.setCollapsed("navigation", true);
    store.setTaskView("dag");

    selectInstance("pc-work-02");
    store.reset();
    expect(store.collapsed).toEqual({ navigation: false, details: true });
    expect(store.taskView).toBe("list");

    store.setCollapsed("details", false);
    selectInstance("pc-home-01");
    store.reset();
    expect(store.collapsed).toEqual({ navigation: true, details: true });
    expect(store.taskView).toBe("dag");
  });
});
