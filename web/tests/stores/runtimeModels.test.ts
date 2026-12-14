import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  enableRemoteMode,
  resetRemoteContextForTest,
  selectDesktopPeer,
} from "@/services/remoteContext";
import { applyCodexProxy, updatePreferences } from "@/services/preferencesApi";
import type * as preferencesApi from "@/services/preferencesApi";
import { fetchSessionModels } from "@/services/roomApi";
import type * as roomApi from "@/services/roomApi";
import type { SessionModelOption } from "@/services/roomApi";
import { usePreferencesStore } from "@/stores/preferences";
import {
  RUNTIME_MODEL_CACHE_TTL_MS,
  filterAllowedSessionModels,
  runtimeModelCacheKey,
  useRuntimeModelsStore,
} from "@/stores/runtimeModels";

import { desktopPeer } from "../fixtures/desktopPeer";

vi.mock("@/services/roomApi", async (importOriginal) => ({
  ...(await importOriginal<typeof roomApi>()),
  fetchSessionModels: vi.fn(),
}));

vi.mock("@/services/preferencesApi", async (importOriginal) => ({
  ...(await importOriginal<typeof preferencesApi>()),
  updatePreferences: vi.fn(),
  applyCodexProxy: vi.fn(),
}));

const AGY_MODELS: SessionModelOption[] = [
  { id: "m1", model: "gemini-3-pro", displayName: "Gemini 3 Pro", description: "" },
  { id: "m2", model: "gemini-3-flash", displayName: "Gemini 3 Flash", description: "" },
  { id: "m3", model: "claude-sonnet-4", displayName: "Claude Sonnet 4", description: "" },
];

describe("useRuntimeModelsStore", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
    setActivePinia(createPinia());
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.useRealTimers();
    vi.resetAllMocks();
  });

  it("shares cached models across member setup and local settings and deduplicates in-flight loads", async () => {
    let resolveLoad!: (value: SessionModelOption[]) => void;
    vi.mocked(fetchSessionModels).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveLoad = resolve;
        }),
    );

    const store = useRuntimeModelsStore();
    const fromSetup = store.load("antigravity");
    const fromSettings = store.load("antigravity", { local: true });

    expect(fetchSessionModels).toHaveBeenCalledTimes(1);
    expect(fetchSessionModels).toHaveBeenCalledWith(expect.any(AbortSignal), "antigravity", {
      all: true,
    });

    resolveLoad(AGY_MODELS);
    const [setupResult, settingsResult] = await Promise.all([fromSetup, fromSettings]);

    expect(setupResult).toEqual(AGY_MODELS);
    expect(settingsResult).toEqual(AGY_MODELS);
    expect(store.getCached("antigravity")).toEqual(AGY_MODELS);
    expect(store.getCached("antigravity", { local: true })).toEqual(AGY_MODELS);

    // Subsequent loads reuse the cache without hitting the API again
    await expect(store.load("antigravity", { local: true })).resolves.toEqual(AGY_MODELS);
    expect(fetchSessionModels).toHaveBeenCalledTimes(1);
  });

  it("refreshes on force or after TTL expiration", async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-12-14T10:00:00Z"));
    const updatedModels: SessionModelOption[] = [AGY_MODELS[0]!];
    vi.mocked(fetchSessionModels)
      .mockResolvedValueOnce(AGY_MODELS)
      .mockResolvedValueOnce(updatedModels)
      .mockResolvedValueOnce(AGY_MODELS);

    const store = useRuntimeModelsStore();
    await expect(store.load("antigravity")).resolves.toEqual(AGY_MODELS);
    expect(fetchSessionModels).toHaveBeenCalledTimes(1);

    await expect(store.load("antigravity", { force: true })).resolves.toEqual(updatedModels);
    expect(fetchSessionModels).toHaveBeenCalledTimes(2);
    expect(store.getCached("antigravity")).toEqual(updatedModels);

    vi.advanceTimersByTime(RUNTIME_MODEL_CACHE_TTL_MS);
    expect(store.getCached("antigravity")).toBeUndefined();

    await expect(store.load("antigravity")).resolves.toEqual(AGY_MODELS);
    expect(fetchSessionModels).toHaveBeenCalledTimes(3);
  });

  it("isolates cache entries between desktop local settings and active remote peers or gate devices", async () => {
    const localModels = [AGY_MODELS[0]!];
    const remoteModels = [AGY_MODELS[1]!];
    vi.mocked(fetchSessionModels)
      .mockResolvedValueOnce(localModels)
      .mockResolvedValueOnce(remoteModels);

    selectDesktopPeer(desktopPeer({ targetId: "peer-1" }));
    const store = useRuntimeModelsStore();

    await expect(store.load("antigravity", { local: true })).resolves.toEqual(localModels);
    await expect(store.load("antigravity")).resolves.toEqual(remoteModels);

    expect(fetchSessionModels).toHaveBeenNthCalledWith(1, expect.any(AbortSignal), "antigravity", {
      all: true,
      local: true,
    });
    expect(fetchSessionModels).toHaveBeenNthCalledWith(2, expect.any(AbortSignal), "antigravity", {
      all: true,
    });
    expect(runtimeModelCacheKey("antigravity", { local: true })).not.toBe(
      runtimeModelCacheKey("antigravity"),
    );

    selectDesktopPeer(undefined);
    enableRemoteMode("pc-home-01");
    expect(runtimeModelCacheKey("antigravity")).toBe("device:pc-home-01\0antigravity");
  });

  it("filters allowed models in configured order and returns all when allowed list is empty", () => {
    expect(filterAllowedSessionModels(AGY_MODELS, [])).toEqual(AGY_MODELS);
    expect(
      filterAllowedSessionModels(AGY_MODELS, ["claude-sonnet-4", "removed", "gemini-3-pro"]).map(
        (item) => item.model,
      ),
    ).toEqual(["claude-sonnet-4", "gemini-3-pro"]);
  });

  it("preserves runtime model cache when toggling allowed models and invalidates only on path or effective proxy change", async () => {
    vi.mocked(fetchSessionModels).mockResolvedValue(AGY_MODELS);
    const runtimeModels = useRuntimeModelsStore();
    const preferences = usePreferencesStore();

    await runtimeModels.load("antigravity", { local: true });
    await runtimeModels.load("codex", { local: true });
    expect(runtimeModels.getCached("antigravity", { local: true })).toEqual(AGY_MODELS);
    expect(runtimeModels.getCached("codex", { local: true })).toEqual(AGY_MODELS);

    // Updating allowed models or permission must NOT invalidate runtime model cache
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
    expect(runtimeModels.getCached("antigravity", { local: true })).toEqual(AGY_MODELS);
    expect(runtimeModels.getCached("codex", { local: true })).toEqual(AGY_MODELS);

    // Updating antigravity HTTPS_PROXY invalidates only antigravity
    vi.mocked(updatePreferences).mockResolvedValueOnce({
      language: "en",
      resolvedLanguage: "en",
      theme: "system",
      agents: {
        codex: { path: "codex", permission: "full-access", models: [] },
        antigravity: {
          path: "agy",
          permission: "full-access",
          models: ["gemini-3-pro"],
          HTTPS_PROXY: "http://127.0.0.1:7890",
        },
      },
    });
    await preferences.saveAgents(
      { antigravity: { HTTPS_PROXY: "http://127.0.0.1:7890" } },
      { local: true },
    );
    expect(runtimeModels.getCached("antigravity", { local: true })).toBeUndefined();
    expect(runtimeModels.getCached("codex", { local: true })).toEqual(AGY_MODELS);

    // Updating codex HTTPS_PROXY keeps cache until Codex restart applies it
    vi.mocked(updatePreferences).mockResolvedValueOnce({
      language: "en",
      resolvedLanguage: "en",
      theme: "system",
      agents: {
        codex: {
          path: "codex",
          permission: "full-access",
          models: [],
          HTTPS_PROXY: "http://127.0.0.1:7890",
        },
        antigravity: {
          path: "agy",
          permission: "full-access",
          models: ["gemini-3-pro"],
          HTTPS_PROXY: "http://127.0.0.1:7890",
        },
      },
    });
    await preferences.saveAgents(
      { codex: { HTTPS_PROXY: "http://127.0.0.1:7890" } },
      { local: true },
    );
    expect(runtimeModels.getCached("codex", { local: true })).toEqual(AGY_MODELS);

    vi.mocked(applyCodexProxy).mockResolvedValueOnce();
    await preferences.restartCodexForProxy({ local: true });
    expect(runtimeModels.getCached("codex", { local: true })).toBeUndefined();

    // Updating path invalidates that runtime
    await runtimeModels.load("antigravity", { local: true });
    vi.mocked(updatePreferences).mockResolvedValueOnce({
      language: "en",
      resolvedLanguage: "en",
      theme: "system",
      agents: {
        codex: { path: "codex", permission: "full-access", models: [] },
        antigravity: {
          path: "/custom/agy",
          permission: "full-access",
          models: ["gemini-3-pro"],
          HTTPS_PROXY: "http://127.0.0.1:7890",
        },
      },
    });
    await preferences.saveAgents({ antigravity: { path: "/custom/agy" } }, { local: true });
    expect(runtimeModels.getCached("antigravity", { local: true })).toBeUndefined();
  });
});
