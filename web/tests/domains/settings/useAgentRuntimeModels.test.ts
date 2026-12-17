import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, ref } from "vue";

import { useAgentRuntimeModels } from "@/domains/settings/useAgentRuntimeModels";
import { updatePreferences } from "@/services/preferencesApi";
import type * as preferencesApi from "@/services/preferencesApi";
import { resetRemoteContextForTest } from "@/services/remoteContext";
import { fetchSessionModels } from "@/services/roomApi";
import type * as roomApi from "@/services/roomApi";
import type { AgentRuntime, SessionModelOption } from "@/services/roomApi";
import { usePreferencesStore } from "@/stores/preferences";
import { useRuntimeModelsStore } from "@/stores/runtimeModels";

vi.mock("@/services/roomApi", async (importOriginal) => ({
  ...(await importOriginal<typeof roomApi>()),
  fetchSessionModels: vi.fn(),
}));

vi.mock("@/services/preferencesApi", async (importOriginal) => ({
  ...(await importOriginal<typeof preferencesApi>()),
  updatePreferences: vi.fn(),
}));

function flushPromises(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

const AGY_MODELS: SessionModelOption[] = [
  { id: "m1", model: "gemini-3-pro", displayName: "Gemini 3 Pro", description: "" },
  { id: "m2", model: "gemini-3-flash", displayName: "Gemini 3 Flash", description: "" },
];

describe("useAgentRuntimeModels", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
    setActivePinia(createPinia());
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.resetAllMocks();
  });

  it("defers loading until active, reuses shared runtime cache, and does not reload when toggling models", async () => {
    vi.mocked(fetchSessionModels).mockResolvedValue(AGY_MODELS);
    const runtimeModels = useRuntimeModelsStore();
    const preferences = usePreferencesStore();
    const active = ref(false);
    const runtime = ref<AgentRuntime>("antigravity");

    // Simulate member setup dialog already loading antigravity models
    await runtimeModels.load("antigravity");
    expect(fetchSessionModels).toHaveBeenCalledTimes(1);

    const scope = effectScope();
    const state = scope.run(() =>
      useAgentRuntimeModels({
        runtime: () => runtime.value,
        local: () => true,
        active: () => active.value,
      }),
    )!;

    try {
      await nextTick();
      expect(state.loaded.value).toBe(false);
      expect(state.allModels.value).toEqual([]);
      expect(fetchSessionModels).toHaveBeenCalledTimes(1);

      // Activating Agents tab reuses cached models synchronously without a new API request
      active.value = true;
      await nextTick();
      expect(state.loaded.value).toBe(true);
      expect(state.loading.value).toBe(false);
      expect(state.allModels.value).toEqual(AGY_MODELS);
      expect(fetchSessionModels).toHaveBeenCalledTimes(1);

      // Toggling a model saves preferences and replaces preferences.agents; models must NOT reload
      vi.mocked(updatePreferences).mockResolvedValueOnce({
        language: "en",
        resolvedLanguage: "en",
        theme: "system",
        agents: {
          codex: { path: "codex", permission: "full-access", models: [] },
          antigravity: { path: "agy", permission: "full-access", models: ["gemini-3-pro"] },
        },
      });
      await preferences.saveAgents({ antigravity: { models: ["gemini-3-pro"] } }, { local: true });
      await flushPromises();
      await nextTick();

      expect(state.loading.value).toBe(false);
      expect(state.allModels.value).toEqual(AGY_MODELS);
      expect(fetchSessionModels).toHaveBeenCalledTimes(1);
    } finally {
      scope.stop();
    }
  });

  it("reloads models when path or non-codex HTTPS_PROXY changes", async () => {
    const refreshedModels: SessionModelOption[] = [AGY_MODELS[0]!];
    vi.mocked(fetchSessionModels)
      .mockResolvedValueOnce(AGY_MODELS)
      .mockResolvedValueOnce(refreshedModels)
      .mockResolvedValueOnce(AGY_MODELS);
    const preferences = usePreferencesStore();
    const scope = effectScope();
    const state = scope.run(() =>
      useAgentRuntimeModels({
        runtime: () => "antigravity",
        local: () => true,
        active: () => true,
      }),
    )!;

    try {
      await flushPromises();
      expect(state.allModels.value).toEqual(AGY_MODELS);
      expect(fetchSessionModels).toHaveBeenCalledTimes(1);

      vi.mocked(updatePreferences).mockResolvedValueOnce({
        language: "en",
        resolvedLanguage: "en",
        theme: "system",
        agents: {
          codex: { path: "codex", permission: "full-access", models: [] },
          antigravity: { path: "/custom/agy", permission: "full-access", models: [] },
        },
      });
      await preferences.saveAgents({ antigravity: { path: "/custom/agy" } }, { local: true });
      await flushPromises();
      expect(state.allModels.value).toEqual(refreshedModels);
      expect(fetchSessionModels).toHaveBeenCalledTimes(2);

      vi.mocked(updatePreferences).mockResolvedValueOnce({
        language: "en",
        resolvedLanguage: "en",
        theme: "system",
        agents: {
          codex: { path: "codex", permission: "full-access", models: [] },
          antigravity: {
            path: "/custom/agy",
            permission: "full-access",
            models: [],
            HTTPS_PROXY: "http://127.0.0.1:7890",
          },
        },
      });
      await preferences.saveAgents(
        { antigravity: { HTTPS_PROXY: "http://127.0.0.1:7890" } },
        { local: true },
      );
      await flushPromises();
      expect(state.allModels.value).toEqual(AGY_MODELS);
      expect(fetchSessionModels).toHaveBeenCalledTimes(3);
    } finally {
      scope.stop();
    }
  });

  it("skips loading models when enabled is false and loads once enabled turns true", async () => {
    vi.mocked(fetchSessionModels).mockResolvedValueOnce(AGY_MODELS);
    const enabled = ref(false);
    const scope = effectScope();
    const state = scope.run(() =>
      useAgentRuntimeModels({
        runtime: () => "antigravity",
        local: () => true,
        active: () => true,
        enabled: () => enabled.value,
      }),
    )!;

    try {
      await flushPromises();
      await nextTick();
      expect(fetchSessionModels).not.toHaveBeenCalled();
      expect(state.loading.value).toBe(false);
      expect(state.loaded.value).toBe(false);
      expect(state.error.value).toBeNull();

      enabled.value = true;
      await flushPromises();
      await nextTick();
      expect(fetchSessionModels).toHaveBeenCalledTimes(1);
      expect(state.loaded.value).toBe(true);
      expect(state.allModels.value).toEqual(AGY_MODELS);
    } finally {
      scope.stop();
    }
  });
});
