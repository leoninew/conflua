import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { usePanelPreferencesStore } from "@/stores/panelPreferences";
import type * as storage from "@/services/storage";
import { appCacheKey } from "@/services/cacheKeys";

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
    saved.clear();
    setActivePinia(createPinia());
  });

  it("restores each panel's last state and task view mode in a new session", () => {
    const store = usePanelPreferencesStore();
    expect(store.taskView).toBe("list");
    store.setCollapsed("navigation", true);
    store.setCollapsed("details", true);
    store.setCollapsed("navigation", false);
    store.setTaskView("dag");

    setActivePinia(createPinia());
    const restored = usePanelPreferencesStore();
    expect(restored.collapsed).toEqual({ navigation: false, details: true });
    expect(restored.taskView).toBe("dag");
  });

  it("ignores invalid stored values", () => {
    saved.set(appCacheKey("panels"), '{"navigation":"false","details":true,"taskView":"board"}');
    const store = usePanelPreferencesStore();
    expect(store.collapsed).toEqual({ navigation: false, details: true });
    expect(store.taskView).toBe("list");
  });
});
