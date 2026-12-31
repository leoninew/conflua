import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ApiClientError } from "@/services/api";
import { applyCodexProxy, fetchPreferences, updatePreferences } from "@/services/preferencesApi";
import {
  enableRemoteMode,
  resetRemoteContextForTest,
  selectDesktopPeer,
} from "@/services/remoteContext";
import { fetchMemberModels, updateMemberModel } from "@/services/roomApi";
import { resetSpeechPlaybackForTest, useSpeechPlayback } from "@/services/speechPlayback";
import { usePreferencesStore } from "@/stores/preferences";
import { useSessionModelsStore } from "@/stores/sessionModels";
import { desktopPeer } from "../fixtures/desktopPeer";

vi.mock(import("@/services/preferencesApi"), async (importOriginal) => ({
  ...(await importOriginal()),
  applyCodexProxy: vi.fn(),
  fetchPreferences: vi.fn(),
  updatePreferences: vi.fn(),
}));

vi.mock("@/services/roomApi", () => ({
  fetchMemberModels: vi.fn(),
  updateMemberModel: vi.fn(),
}));

describe("preferences", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    resetRemoteContextForTest();
    setActivePinia(createPinia());
  });

  it("loads, saves and clears the display name through the preferences API", async () => {
    const appearance = { language: "en", resolvedLanguage: "en", theme: "system" } as const;
    vi.mocked(fetchPreferences).mockResolvedValue(appearance);
    vi.mocked(updatePreferences)
      .mockResolvedValueOnce({ ...appearance, userName: "Display Name" })
      .mockResolvedValueOnce({ ...appearance, userName: "" });
    const store = usePreferencesStore();

    await store.load();
    expect(store.userName).toBe("");
    expect(await store.saveUserName("\tDisplay Name")).toBe(false);
    expect(updatePreferences).not.toHaveBeenCalled();
    expect(await store.saveUserName("　Display Name  ")).toBe(true);
    expect(updatePreferences).toHaveBeenNthCalledWith(1, { userName: "Display Name" });
    expect(store.userName).toBe("Display Name");
    expect(await store.saveUserName("　 ")).toBe(true);
    expect(updatePreferences).toHaveBeenNthCalledWith(2, { userName: "" });
    expect(store.userName).toBe("");
  });

  it.each(["Before", "After"])("verifies the username after a timeout (%s)", async (userName) => {
    vi.mocked(updatePreferences).mockRejectedValue(new ApiClientError("timeout", "timeout"));
    vi.mocked(fetchPreferences).mockResolvedValue({
      language: "en",
      resolvedLanguage: "en",
      theme: "system",
      userName,
    });
    const store = usePreferencesStore();

    expect(await store.saveUserName("After")).toBe(userName === "After");
    expect(store.userName).toBe(userName);
    expect(store.error?.key).toBe(userName === "After" ? undefined : "settings.saveFailed");
    expect(updatePreferences).toHaveBeenCalledTimes(1);
    expect(fetchPreferences).toHaveBeenCalledTimes(1);
  });

  it("loads the backend's resolved language", async () => {
    vi.mocked(fetchPreferences).mockResolvedValue({
      language: "system",
      resolvedLanguage: "zh-CN",
      theme: "system",
    });
    const store = usePreferencesStore();
    expect(await store.load()).toBe(true);
    expect(store.resolvedLanguage).toBe("zh-CN");
    expect(store.theme).toBe("system");
  });

  it("keeps the current language on a definite failure", async () => {
    const store = usePreferencesStore();
    vi.mocked(updatePreferences).mockRejectedValue(new ApiClientError("failed", "http_error"));
    expect(await store.save("zh-CN")).toBe(false);
    expect(store.resolvedLanguage).toBe("en");
    expect(store.error?.key).toBe("settings.saveFailed");
  });

  it("applies the confirmed language without changing the theme", async () => {
    vi.mocked(updatePreferences).mockResolvedValue({
      language: "zh-CN",
      resolvedLanguage: "zh-CN",
      theme: "system",
    });
    const store = usePreferencesStore();
    expect(await store.save("zh-CN")).toBe(true);
    expect(updatePreferences).toHaveBeenCalledWith({ language: "zh-CN" });
    expect(store.resolvedLanguage).toBe("zh-CN");
    expect(store.theme).toBe("system");
  });

  it("checks an unknown write result without repeating the patch", async () => {
    const store = usePreferencesStore();
    vi.mocked(updatePreferences).mockRejectedValue(new ApiClientError("timeout", "timeout"));
    vi.mocked(fetchPreferences).mockResolvedValue({
      language: "zh-CN",
      resolvedLanguage: "zh-CN",
      theme: "system",
    });
    expect(await store.save("zh-CN")).toBe(true);
    expect(store.resolvedLanguage).toBe("zh-CN");
    expect(updatePreferences).toHaveBeenCalledTimes(1);
    expect(fetchPreferences).toHaveBeenCalledTimes(1);
  });

  it("reports an unknown result if the confirmation also fails", async () => {
    const store = usePreferencesStore();
    vi.mocked(updatePreferences).mockRejectedValue(new ApiClientError("timeout", "timeout"));
    vi.mocked(fetchPreferences).mockRejectedValue(new Error("offline"));
    expect(await store.save("zh-CN")).toBe(false);
    expect(store.error?.key).toBe("settings.saveUnknown");
    expect(store.resolvedLanguage).toBe("en");
  });

  it("saves theme without changing the confirmed language", async () => {
    vi.mocked(fetchPreferences).mockResolvedValue({
      language: "en",
      resolvedLanguage: "en",
      theme: "system",
    });
    const store = usePreferencesStore();
    await store.load();
    vi.mocked(updatePreferences).mockResolvedValue({
      language: "en",
      resolvedLanguage: "en",
      theme: "dark",
    });
    expect(await store.saveTheme("dark")).toBe(true);
    expect(updatePreferences).toHaveBeenCalledWith({ theme: "dark" });
    expect(store.theme).toBe("dark");
    expect(store.language).toBe("en");
  });

  it("confirms only the requested theme after an unknown write", async () => {
    vi.mocked(updatePreferences).mockRejectedValue(new ApiClientError("timeout", "timeout"));
    vi.mocked(fetchPreferences).mockResolvedValue({
      language: "zh-CN",
      resolvedLanguage: "zh-CN",
      theme: "light",
    });
    const store = usePreferencesStore();
    expect(await store.saveTheme("light")).toBe(true);
    expect(store.theme).toBe("light");
    expect(store.language).toBe("zh-CN");
    expect(updatePreferences).toHaveBeenCalledTimes(1);
  });

  it("loads and saves agent path, permission and allowed models preferences", async () => {
    vi.mocked(fetchPreferences).mockResolvedValue({
      language: "en",
      resolvedLanguage: "en",
      theme: "system",
      agents: {
        codex: { path: "codex", permission: "full-access", models: [] },
        antigravity: { path: "agy", permission: "full-access", models: ["gemini-3-pro"] },
      },
    });
    const store = usePreferencesStore();
    expect(store.agents.grok).toEqual({
      path: "grok",
      permission: "full-access",
      models: [],
      defaultModel: "",
      modelReasoningEfforts: {},
    });
    expect(store.agents.claude).toEqual({
      path: "claude",
      permission: "full-access",
      models: [],
      defaultModel: "",
      modelReasoningEfforts: {},
    });
    expect(await store.load()).toBe(true);
    expect(store.agents.antigravity).toEqual({
      path: "agy",
      permission: "full-access",
      models: ["gemini-3-pro"],
      defaultModel: "",
      modelReasoningEfforts: {},
    });
    expect(store.agents.grok.permission).toBe("full-access");
    expect(store.agents.claude.permission).toBe("full-access");

    vi.mocked(updatePreferences).mockResolvedValue({
      language: "en",
      resolvedLanguage: "en",
      theme: "system",
      agents: {
        codex: { path: "codex", permission: "workspace-write", models: ["gpt-5.4"] },
        antigravity: { path: "C:/bin/agy.exe", permission: "sandbox-auto", models: [] },
        claude: {
          path: "C:/bin/claude.exe",
          permission: "accept-edits",
          models: ["claude-sonnet-4-5"],
          HTTPS_PROXY: "",
        },
      },
    });
    expect(
      await store.saveAgents({
        codex: { path: "codex", permission: "workspace-write", models: ["gpt-5.4"] },
        antigravity: { path: "C:/bin/agy.exe", permission: "sandbox-auto", models: [] },
        claude: {
          path: "C:/bin/claude.exe",
          permission: "accept-edits",
          models: ["claude-sonnet-4-5"],
        },
      }),
    ).toBe(true);
    expect(store.agents.codex).toEqual({
      path: "codex",
      permission: "workspace-write",
      models: ["gpt-5.4"],
      defaultModel: "",
      modelReasoningEfforts: {},
    });
    expect(store.agents.antigravity).toEqual({
      path: "C:/bin/agy.exe",
      permission: "sandbox-auto",
      models: [],
      defaultModel: "",
      modelReasoningEfforts: {},
    });
    expect(store.agents.claude).toEqual({
      path: "C:/bin/claude.exe",
      permission: "accept-edits",
      models: ["claude-sonnet-4-5"],
      defaultModel: "",
      modelReasoningEfforts: {},
      HTTPS_PROXY: "",
    });
  });

  it("confirms agent preference updates including models and proxy after a timeout", async () => {
    vi.mocked(updatePreferences).mockRejectedValue(new ApiClientError("timeout", "timeout"));
    vi.mocked(fetchPreferences).mockResolvedValue({
      language: "en",
      resolvedLanguage: "en",
      theme: "system",
      agents: {
        codex: { path: "codex", permission: "full-access", models: [] },
        antigravity: {
          path: "agy",
          permission: "plan",
          models: ["gemini-3-pro"],
          HTTPS_PROXY: "http://127.0.0.1:7890",
        },
      },
    });
    const store = usePreferencesStore();
    expect(
      await store.saveAgents({
        antigravity: {
          permission: "plan",
          models: ["gemini-3-pro"],
          HTTPS_PROXY: "http://127.0.0.1:7890",
        },
      }),
    ).toBe(true);
    expect(store.agents.antigravity.permission).toBe("plan");
    expect(store.agents.antigravity.models).toEqual(["gemini-3-pro"]);
    expect(store.agents.antigravity.HTTPS_PROXY).toBe("http://127.0.0.1:7890");
    expect(updatePreferences).toHaveBeenCalledTimes(1);
  });

  it("enables Codex restart after a saved proxy change and resets after applying", async () => {
    const store = usePreferencesStore();
    const proxy = "http://127.0.0.1:7890";
    const response = {
      language: "en" as const,
      resolvedLanguage: "en" as const,
      theme: "system" as const,
      agents: {
        codex: {
          path: "codex",
          permission: "full-access" as const,
          models: [],
          HTTPS_PROXY: proxy,
        },
        antigravity: { path: "agy", permission: "full-access" as const, models: [] },
      },
    };
    vi.mocked(updatePreferences).mockResolvedValue(response);
    vi.mocked(applyCodexProxy).mockResolvedValue();

    expect(store.codexProxyNeedsRestart).toBe(false);
    expect(await store.saveAgents({ codex: { HTTPS_PROXY: proxy } })).toBe(true);
    expect(store.codexProxyNeedsRestart).toBe(true);
    await store.restartCodexForProxy();
    expect(applyCodexProxy).toHaveBeenCalledOnce();
    expect(store.codexProxyNeedsRestart).toBe(false);
  });

  it("does not enable Codex restart for agy changes or reverting to the previous proxy", async () => {
    const store = usePreferencesStore();
    const base = {
      language: "en" as const,
      resolvedLanguage: "en" as const,
      theme: "system" as const,
      agents: {
        codex: { path: "codex", permission: "full-access" as const, models: [], HTTPS_PROXY: "" },
        antigravity: { path: "agy", permission: "full-access" as const, models: [] },
      },
    };
    vi.mocked(updatePreferences).mockResolvedValueOnce(base);
    expect(await store.saveAgents({ antigravity: { HTTPS_PROXY: "http://proxy:8080" } })).toBe(
      true,
    );
    expect(store.codexProxyNeedsRestart).toBe(false);

    vi.mocked(updatePreferences).mockResolvedValueOnce({
      ...base,
      agents: { ...base.agents, codex: { ...base.agents.codex, HTTPS_PROXY: "http://proxy:8080" } },
    });
    expect(await store.saveAgents({ codex: { HTTPS_PROXY: "http://proxy:8080" } })).toBe(true);
    expect(store.codexProxyNeedsRestart).toBe(true);
    vi.mocked(updatePreferences).mockResolvedValueOnce(base);
    expect(await store.saveAgents({ codex: { HTTPS_PROXY: "" } })).toBe(true);
    expect(store.codexProxyNeedsRestart).toBe(false);
  });

  it("invalidates active session model subscriptions when agent models are updated", async () => {
    const target = { roomId: "r1", channelId: "c1", memberId: "m1", sessionId: "s1" };
    vi.mocked(fetchMemberModels).mockResolvedValue({
      sessionId: "s1",
      provider: "codex",
      currentModel: "gpt-5.4",
      models: [{ id: "m1", model: "gpt-5.4", displayName: "GPT-5.4", description: "" }],
    });
    const sessionModels = useSessionModelsStore();
    const key = sessionModels.subscribe(target);
    await Promise.resolve();
    await Promise.resolve();
    expect(fetchMemberModels).toHaveBeenCalledTimes(1);
    expect(sessionModels.entries[key]?.catalog?.currentModel).toBe("gpt-5.4");

    vi.mocked(updatePreferences).mockResolvedValue({
      language: "en",
      resolvedLanguage: "en",
      theme: "system",
      agents: {
        codex: { path: "codex", permission: "workspace-write", models: [] },
        antigravity: { path: "agy", permission: "full-access", models: [] },
      },
    });
    const store = usePreferencesStore();
    expect(await store.saveAgents({ codex: { permission: "workspace-write" } })).toBe(true);
    expect(fetchMemberModels).toHaveBeenCalledTimes(1);

    vi.mocked(updatePreferences).mockResolvedValue({
      language: "en",
      resolvedLanguage: "en",
      theme: "system",
      agents: {
        codex: { path: "codex", permission: "workspace-write", models: ["gpt-5.4"] },
        antigravity: { path: "agy", permission: "full-access", models: [] },
        claude: { path: "claude", permission: "default", models: ["group/ds"] },
      },
    });
    expect(await store.saveAgents({ codex: { models: ["gpt-5.4"] } })).toBe(true);
    expect(fetchMemberModels).toHaveBeenCalledTimes(2);
    expect(await store.saveAgents({ claude: { models: ["group/ds"] } })).toBe(true);
    expect(fetchMemberModels).toHaveBeenCalledTimes(3);

    vi.mocked(updatePreferences).mockResolvedValue({
      language: "en",
      resolvedLanguage: "en",
      theme: "system",
      agents: {
        codex: {
          path: "codex",
          permission: "workspace-write",
          models: ["gpt-5.4"],
          defaultModel: "gpt-5.4",
          modelReasoningEfforts: { "gpt-5.4": "xhigh" },
        },
        antigravity: { path: "agy", permission: "full-access", models: [] },
        claude: { path: "claude", permission: "default", models: ["group/ds"] },
      },
    });
    expect(await store.saveAgents({ codex: { defaultModel: "gpt-5.4" } })).toBe(true);
    expect(fetchMemberModels).toHaveBeenCalledTimes(4);
    expect(
      await store.saveAgents({ codex: { modelReasoningEfforts: { "gpt-5.4": "xhigh" } } }),
    ).toBe(true);
    expect(fetchMemberModels).toHaveBeenCalledTimes(5);
    sessionModels.unsubscribe(key);
  });

  it("confirms defaultModel and modelReasoningEfforts updates after a timeout", async () => {
    vi.mocked(updatePreferences).mockRejectedValue(new ApiClientError("timeout", "timeout"));
    vi.mocked(fetchPreferences).mockResolvedValue({
      language: "en",
      resolvedLanguage: "en",
      theme: "system",
      agents: {
        codex: {
          path: "codex",
          permission: "full-access",
          models: ["gpt-5.4", "o3-mini"],
          defaultModel: "gpt-5.4",
          modelReasoningEfforts: { "gpt-5.4": "high" },
        },
        antigravity: {
          path: "agy",
          permission: "full-access",
          models: [],
          defaultModel: "",
          modelReasoningEfforts: {},
        },
      },
    });
    const store = usePreferencesStore();
    expect(
      await store.saveAgents({
        codex: {
          defaultModel: "gpt-5.4",
          modelReasoningEfforts: { "gpt-5.4": "high", "o3-mini": "" },
        },
      }),
    ).toBe(true);
    expect(store.agents.codex.defaultModel).toBe("gpt-5.4");
    expect(store.agents.codex.modelReasoningEfforts).toEqual({ "gpt-5.4": "high" });
    expect(updatePreferences).toHaveBeenCalledTimes(1);
  });

  it("allows changing reasoning effort on a current model excluded from allowed models", async () => {
    const target = { roomId: "r1", channelId: "c1", memberId: "m1", sessionId: "s1" };
    vi.mocked(fetchMemberModels).mockResolvedValue({
      sessionId: "s1",
      provider: "antigravity",
      currentModel: "legacy-model",
      currentModelDisplayName: "Legacy Model",
      currentReasoningEffort: "low",
      currentModelReasoningEfforts: ["low", "high"],
      models: [{ id: "m2", model: "gemini-3-pro", displayName: "Gemini 3 Pro", description: "" }],
    });
    vi.mocked(updateMemberModel).mockResolvedValue({
      sessionId: "s1",
      provider: "antigravity",
      currentModel: "legacy-model",
      currentModelDisplayName: "Legacy Model",
      currentReasoningEffort: "high",
      currentModelReasoningEfforts: ["low", "high"],
      models: [{ id: "m2", model: "gemini-3-pro", displayName: "Gemini 3 Pro", description: "" }],
    });

    const sessionModels = useSessionModelsStore();
    const key = sessionModels.subscribe(target);
    await Promise.resolve();
    await Promise.resolve();

    await sessionModels.select(target, "legacy-model", "high");
    expect(updateMemberModel).toHaveBeenCalledWith("r1", "m1", "c1", {
      sessionId: "s1",
      model: "legacy-model",
      reasoningEffort: "high",
    });
    expect(sessionModels.entries[key]?.catalog?.currentReasoningEffort).toBe("high");
    sessionModels.unsubscribe(key);
  });

  it("discards a stale in-flight member model PATCH and re-fetches after saveAgents updates allowed models", async () => {
    const target = { roomId: "r1", channelId: "c1", memberId: "m1", sessionId: "s1" };
    const alphaOption = { id: "m-alpha", model: "alpha", displayName: "Alpha", description: "" };
    const betaOption = { id: "m-beta", model: "beta", displayName: "Beta", description: "" };

    let resolvePatch!: (value: Awaited<ReturnType<typeof updateMemberModel>>) => void;
    const patchPromise = new Promise<Awaited<ReturnType<typeof updateMemberModel>>>((resolve) => {
      resolvePatch = resolve;
    });

    vi.mocked(fetchMemberModels)
      .mockResolvedValueOnce({
        sessionId: "s1",
        provider: "codex",
        currentModel: "alpha",
        currentModelDisplayName: "Alpha",
        models: [alphaOption, betaOption],
      })
      .mockResolvedValueOnce({
        sessionId: "s1",
        provider: "codex",
        currentModel: "beta",
        currentModelDisplayName: "Beta",
        models: [betaOption],
      });
    vi.mocked(updateMemberModel).mockReturnValueOnce(patchPromise);
    vi.mocked(updatePreferences).mockResolvedValueOnce({
      language: "en",
      resolvedLanguage: "en",
      theme: "system",
      agents: {
        codex: { path: "codex", permission: "full-access", models: ["beta"] },
        antigravity: { path: "agy", permission: "full-access", models: [] },
      },
    });

    const sessionModels = useSessionModelsStore();
    const key = sessionModels.subscribe(target);
    await Promise.resolve();
    await Promise.resolve();
    expect(fetchMemberModels).toHaveBeenCalledTimes(1);

    const selectPromise = sessionModels.select(target, "beta");
    expect(sessionModels.entries[key]?.updating).toBe(true);

    const preferences = usePreferencesStore();
    expect(await preferences.saveAgents({ codex: { models: ["beta"] } })).toBe(true);
    // While PATCH is still updating, GET is deferred until PATCH settles.
    expect(fetchMemberModels).toHaveBeenCalledTimes(1);

    // Stale PATCH returns pre-change [alpha, beta] catalog.
    resolvePatch({
      sessionId: "s1",
      provider: "codex",
      currentModel: "beta",
      currentModelDisplayName: "Beta",
      models: [alphaOption, betaOption],
    });
    await selectPromise;

    expect(fetchMemberModels).toHaveBeenCalledTimes(2);
    expect(sessionModels.entries[key]?.updating).toBe(false);
    expect(sessionModels.entries[key]?.catalog?.models.map((item) => item.model)).toEqual(["beta"]);
    sessionModels.unsubscribe(key);
  });

  it("discards a stale in-flight GET when saveAgents invalidates session models", async () => {
    const target = { roomId: "r1", channelId: "c1", memberId: "m1", sessionId: "s1" };
    const alphaOption = { id: "m-alpha", model: "alpha", displayName: "Alpha", description: "" };
    const betaOption = { id: "m-beta", model: "beta", displayName: "Beta", description: "" };

    let resolveFirstGet!: (value: Awaited<ReturnType<typeof fetchMemberModels>>) => void;
    const firstGet = new Promise<Awaited<ReturnType<typeof fetchMemberModels>>>((resolve) => {
      resolveFirstGet = resolve;
    });
    let resolveSecondGet!: (value: Awaited<ReturnType<typeof fetchMemberModels>>) => void;
    const secondGet = new Promise<Awaited<ReturnType<typeof fetchMemberModels>>>((resolve) => {
      resolveSecondGet = resolve;
    });

    vi.mocked(fetchMemberModels).mockReturnValueOnce(firstGet).mockReturnValueOnce(secondGet);
    vi.mocked(updatePreferences).mockResolvedValueOnce({
      language: "en",
      resolvedLanguage: "en",
      theme: "system",
      agents: {
        codex: { path: "codex", permission: "full-access", models: ["beta"] },
        antigravity: { path: "agy", permission: "full-access", models: [] },
      },
    });

    const sessionModels = useSessionModelsStore();
    const key = sessionModels.subscribe(target);
    expect(fetchMemberModels).toHaveBeenCalledTimes(1);

    const preferences = usePreferencesStore();
    expect(await preferences.saveAgents({ codex: { models: ["beta"] } })).toBe(true);
    expect(fetchMemberModels).toHaveBeenCalledTimes(2);

    // Resolve fresh GET #2 first, then resolve stale GET #1 out of order.
    resolveSecondGet({
      sessionId: "s1",
      provider: "codex",
      currentModel: "beta",
      currentModelDisplayName: "Beta",
      models: [betaOption],
    });
    await Promise.resolve();
    await Promise.resolve();

    resolveFirstGet({
      sessionId: "s1",
      provider: "codex",
      currentModel: "alpha",
      currentModelDisplayName: "Alpha",
      models: [alphaOption, betaOption],
    });
    await Promise.resolve();
    await Promise.resolve();

    expect(sessionModels.entries[key]?.loading).toBe(false);
    expect(sessionModels.entries[key]?.catalog?.models.map((item) => item.model)).toEqual(["beta"]);
    sessionModels.unsubscribe(key);
  });

  it("clears stale catalog after an in-flight PATCH finishes with no active subscribers", async () => {
    const target = { roomId: "r1", channelId: "c1", memberId: "m1", sessionId: "s1" };
    const alphaOption = { id: "m-alpha", model: "alpha", displayName: "Alpha", description: "" };
    const betaOption = { id: "m-beta", model: "beta", displayName: "Beta", description: "" };

    let resolvePatch!: (value: Awaited<ReturnType<typeof updateMemberModel>>) => void;
    const patchPromise = new Promise<Awaited<ReturnType<typeof updateMemberModel>>>((resolve) => {
      resolvePatch = resolve;
    });

    vi.mocked(fetchMemberModels).mockResolvedValueOnce({
      sessionId: "s1",
      provider: "codex",
      currentModel: "alpha",
      models: [alphaOption, betaOption],
    });
    vi.mocked(updateMemberModel).mockReturnValueOnce(patchPromise);

    const sessionModels = useSessionModelsStore();
    const key = sessionModels.subscribe(target);
    await Promise.resolve();
    await Promise.resolve();

    const selectPromise = sessionModels.select(target, "beta");
    sessionModels.unsubscribe(key);

    resolvePatch({
      sessionId: "s1",
      provider: "codex",
      currentModel: "beta",
      models: [alphaOption, betaOption],
    });
    await selectPromise;

    expect(sessionModels.entries[key]?.updating).toBe(false);
    expect(sessionModels.entries[key]?.catalog).toBeUndefined();
    expect(fetchMemberModels).toHaveBeenCalledTimes(1);
  });

  it("restores and updates cached appearance from localStorage", async () => {
    const entries = new Map<string, string>([
      ["conflua:app:appearance", JSON.stringify({ theme: "dark", resolvedLanguage: "zh-CN" })],
    ]);
    vi.stubGlobal("window", {
      localStorage: {
        getItem: (key: string) => entries.get(key) ?? null,
        setItem: (key: string, value: string) => {
          entries.set(key, value);
        },
        removeItem: (key: string) => {
          entries.delete(key);
        },
      },
    });
    try {
      const store = usePreferencesStore();
      expect(store.theme).toBe("dark");
      expect(store.resolvedLanguage).toBe("zh-CN");

      vi.mocked(fetchPreferences).mockResolvedValue({
        language: "zh-CN",
        resolvedLanguage: "zh-CN",
        theme: "light",
      });
      await store.load();
      expect(JSON.parse(entries.get("conflua:app:appearance") ?? "{}")).toEqual({
        theme: "light",
        resolvedLanguage: "zh-CN",
      });
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("keeps mobile appearance and language independent of PC appearance caches and remote loads", async () => {
    const entries = new Map<string, string>([
      ["conflua:remote:current-instance", "pc-home-01"],
      ["conflua:app:appearance", JSON.stringify({ theme: "dark", resolvedLanguage: "en" })],
      [
        "conflua:i:pc-home-01:app:appearance",
        JSON.stringify({ theme: "dark", resolvedLanguage: "en" }),
      ],
    ]);
    const syncClientPreferences = vi.fn();
    vi.stubGlobal("window", {
      localStorage: {
        getItem: (key: string) => entries.get(key) ?? null,
        setItem: (key: string, value: string) => {
          entries.set(key, value);
        },
        removeItem: (key: string) => {
          entries.delete(key);
        },
      },
      navigator: { language: "zh-CN", languages: ["zh-CN"] },
      matchMedia: (query: string) => ({ matches: query.includes("720px") }),
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ platform: "android" }),
        syncClientPreferences,
      },
    });
    try {
      // Cold start on mobile ignores stale PC caches and follows device theme ("system") and locale ("zh-CN")
      const store = usePreferencesStore();
      expect(store.theme).toBe("system");
      expect(store.language).toBe("system");
      expect(store.resolvedLanguage).toBe("zh-CN");

      // Loading preferences from PC (even in local mode on mobile) must not override mobile theme or language
      vi.mocked(fetchPreferences).mockResolvedValue({
        language: "en",
        resolvedLanguage: "en",
        theme: "dark",
        userName: "PC Host",
      });
      expect(await store.load()).toBe(true);
      expect(store.theme).toBe("system");
      expect(store.language).toBe("system");
      expect(store.resolvedLanguage).toBe("zh-CN");
      expect(store.userName).toBe("PC Host");
      expect(syncClientPreferences).toHaveBeenLastCalledWith(
        "system",
        "system",
        "zh-CN",
        false,
        "",
      );

      // Saving on mobile never sends PATCH to PC even when accessMode is local
      expect(await store.saveTheme("light")).toBe(true);
      expect(await store.save("en")).toBe(true);
      expect(updatePreferences).not.toHaveBeenCalled();
      expect(store.theme).toBe("light");
      expect(store.language).toBe("en");
      expect(store.resolvedLanguage).toBe("en");
      expect(syncClientPreferences).toHaveBeenLastCalledWith("light", "en", "en", false, "");
    } finally {
      resetRemoteContextForTest();
      vi.unstubAllGlobals();
    }
  });

  it("defaults to zh-CN when no appearance cache exists on a Chinese browser", () => {
    const entries = new Map<string, string>();
    vi.stubGlobal("window", {
      localStorage: {
        getItem: (key: string) => entries.get(key) ?? null,
        setItem: (key: string, value: string) => {
          entries.set(key, value);
        },
        removeItem: (key: string) => {
          entries.delete(key);
        },
      },
      navigator: { language: "zh-CN", languages: ["zh-CN", "en-US"] },
    });
    try {
      const store = usePreferencesStore();
      expect(store.resolvedLanguage).toBe("zh-CN");
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("saves theme locally without calling remote PATCH in remote mode and preserves client theme and language across remote loads", async () => {
    const entries = new Map<string, string>();
    const syncClientPreferences = vi.fn();
    vi.stubGlobal("window", {
      localStorage: {
        getItem: (key: string) => entries.get(key) ?? null,
        setItem: (key: string, value: string) => {
          entries.set(key, value);
        },
        removeItem: (key: string) => {
          entries.delete(key);
        },
      },
      navigator: { language: "zh-CN", languages: ["zh-CN"] },
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ platform: "android" }),
        syncClientPreferences,
      },
    });
    try {
      enableRemoteMode("pc-home-01");
      const store = usePreferencesStore();
      expect(await store.saveTheme("dark")).toBe(true);
      expect(updatePreferences).not.toHaveBeenCalled();
      expect(store.theme).toBe("dark");
      expect(JSON.parse(entries.get("conflua:client:theme") ?? "null")).toBe("dark");
      expect(syncClientPreferences).toHaveBeenCalledWith("dark", "system", "zh-CN", false, "");

      // Subsequent remote load must not overwrite either the client's theme or the client's system language
      vi.mocked(fetchPreferences).mockResolvedValue({
        language: "en",
        resolvedLanguage: "en",
        theme: "light",
        userName: "Remote PC",
      });
      expect(await store.load()).toBe(true);
      expect(store.theme).toBe("dark");
      expect(store.language).toBe("system");
      expect(store.resolvedLanguage).toBe("zh-CN");
      expect(store.userName).toBe("Remote PC");
      expect(syncClientPreferences).toHaveBeenLastCalledWith("dark", "system", "zh-CN", false, "");

      // Controlling a desktop peer also keeps theme changes local without PATCH
      resetRemoteContextForTest();
      selectDesktopPeer(desktopPeer({ targetId: "peer-1", status: "authorized" }));
      store.reset();
      expect(store.theme).toBe("dark");
      expect(await store.saveTheme("light")).toBe(true);
      expect(updatePreferences).not.toHaveBeenCalled();
      expect(store.theme).toBe("light");

      // Returning to local PC (non-mobile) resumes normal server-backed theme saving
      vi.stubGlobal("window", {
        localStorage: {
          getItem: (key: string) => entries.get(key) ?? null,
          setItem: (key: string, value: string) => {
            entries.set(key, value);
          },
          removeItem: (key: string) => {
            entries.delete(key);
          },
        },
        navigator: { language: "zh-CN", languages: ["zh-CN"] },
      });
      selectDesktopPeer(undefined);
      store.reset();
      vi.mocked(updatePreferences).mockResolvedValue({
        language: "zh-CN",
        resolvedLanguage: "zh-CN",
        theme: "dark",
      });
      expect(await store.saveTheme("dark")).toBe(true);
      expect(updatePreferences).toHaveBeenCalledWith({ theme: "dark" });
    } finally {
      resetRemoteContextForTest();
      vi.unstubAllGlobals();
    }
  });

  it("isolates client local language, supports localOnly without remote PATCH, and hydrates on cold start", async () => {
    const entries = new Map<string, string>();
    const syncClientPreferences = vi.fn();
    vi.stubGlobal("window", {
      localStorage: {
        getItem: (key: string) => entries.get(key) ?? null,
        setItem: (key: string, value: string) => {
          entries.set(key, value);
        },
        removeItem: (key: string) => {
          entries.delete(key);
        },
      },
      navigator: { language: "zh-CN", languages: ["zh-CN"] },
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ platform: "android" }),
        syncClientPreferences,
      },
    });
    try {
      // Explicit localOnly saves theme & language locally even when in local mode (e.g. offline client settings)
      const store = usePreferencesStore();
      expect(await store.save("en", { localOnly: true })).toBe(true);
      expect(await store.saveTheme("dark", { localOnly: true })).toBe(true);
      expect(updatePreferences).not.toHaveBeenCalled();
      expect(store.language).toBe("en");
      expect(store.resolvedLanguage).toBe("en");
      expect(store.theme).toBe("dark");
      expect(JSON.parse(entries.get("conflua:client:language") ?? "null")).toBe("en");
      expect(syncClientPreferences).toHaveBeenLastCalledWith("dark", "en", "en", false, "");

      // Cold start on mobile/remote restores saved client language and theme without reverting to system
      setActivePinia(createPinia());
      enableRemoteMode("pc-home-01");
      const hydrated = usePreferencesStore();
      expect(hydrated.language).toBe("en");
      expect(hydrated.resolvedLanguage).toBe("en");
      expect(hydrated.theme).toBe("dark");

      // Remote preferences.load() must not overwrite client local language or theme
      vi.mocked(fetchPreferences).mockResolvedValue({
        language: "zh-CN",
        resolvedLanguage: "zh-CN",
        theme: "light",
        userName: "PC Host",
      });
      expect(await hydrated.load()).toBe(true);
      expect(hydrated.language).toBe("en");
      expect(hydrated.resolvedLanguage).toBe("en");
      expect(hydrated.theme).toBe("dark");
      expect(syncClientPreferences).toHaveBeenLastCalledWith("dark", "en", "en", false, "");

      // Remote save("system") updates local client language without PATCH and resolves from navigator
      expect(await hydrated.save("system")).toBe(true);
      expect(updatePreferences).not.toHaveBeenCalled();
      expect(hydrated.language).toBe("system");
      expect(hydrated.resolvedLanguage).toBe("zh-CN");
      expect(syncClientPreferences).toHaveBeenLastCalledWith("dark", "system", "zh-CN", false, "");

      // reset() in remote mode preserves client local theme and language
      expect(await hydrated.save("en")).toBe(true);
      hydrated.reset();
      expect(hydrated.language).toBe("en");
      expect(hydrated.resolvedLanguage).toBe("en");
      expect(hydrated.theme).toBe("dark");
    } finally {
      resetRemoteContextForTest();
      vi.unstubAllGlobals();
    }
  });

  it("hydrates synced Android clientPreferences across gateway origins when new origin localStorage is empty", async () => {
    const entries = new Map<string, string>();
    const nativeState = {
      synced: true,
      theme: "light",
      language: "en",
      autoReadAloud: true,
      deviceLabel: "Pixel 9",
    };
    const syncClientPreferences = vi.fn(
      (
        theme: string,
        language: string,
        _locale: string,
        autoReadAloud: boolean,
        deviceLabel: string,
      ) => {
        nativeState.synced = true;
        nativeState.theme = theme;
        nativeState.language = language;
        nativeState.autoReadAloud = autoReadAloud;
        nativeState.deviceLabel = deviceLabel;
      },
    );
    vi.stubGlobal("window", {
      localStorage: {
        getItem: (key: string) => entries.get(key) ?? null,
        setItem: (key: string, value: string) => {
          entries.set(key, value);
        },
        removeItem: (key: string) => {
          entries.delete(key);
        },
      },
      location: { pathname: "/connections", search: "" },
      navigator: { language: "zh-CN", languages: ["zh-CN"] },
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({
            platform: "android",
            clientPreferences: nativeState,
          }),
        syncClientPreferences,
      },
    });
    try {
      const store = usePreferencesStore();
      expect(store.theme).toBe("light");
      expect(store.language).toBe("en");
      expect(store.resolvedLanguage).toBe("en");
      expect(JSON.parse(entries.get("conflua:client:theme") ?? "null")).toBe("light");
      expect(JSON.parse(entries.get("conflua:client:language") ?? "null")).toBe("en");

      // Loading remote PC preferences (dark + zh-CN) must not overwrite synced Android mobile preferences
      vi.mocked(fetchPreferences).mockResolvedValue({
        language: "zh-CN",
        resolvedLanguage: "zh-CN",
        theme: "dark",
        userName: "PC Host",
      });
      expect(await store.load()).toBe(true);
      expect(store.theme).toBe("light");
      expect(store.language).toBe("en");
      expect(store.resolvedLanguage).toBe("en");

      expect(await store.saveTheme("dark")).toBe(true);
      expect(updatePreferences).not.toHaveBeenCalled();
      expect(syncClientPreferences).toHaveBeenLastCalledWith("dark", "en", "en", true, "Pixel 9");
    } finally {
      resetRemoteContextForTest();
      vi.unstubAllGlobals();
    }
  });

  it.each(["/client-settings", "/remote/pair"])(
    "treats client-only route (%s) as client-local on wide viewports before remote detection",
    async (pathname) => {
      const entries = new Map<string, string>([
        ["conflua:app:appearance", JSON.stringify({ theme: "dark", resolvedLanguage: "zh-CN" })],
        ["conflua:client:theme", JSON.stringify("light")],
        ["conflua:client:language", JSON.stringify("en")],
      ]);
      vi.stubGlobal("window", {
        localStorage: {
          getItem: (key: string) => entries.get(key) ?? null,
          setItem: (key: string, value: string) => {
            entries.set(key, value);
          },
          removeItem: (key: string) => {
            entries.delete(key);
          },
        },
        matchMedia: () => ({ matches: false }),
        location: { pathname, search: "" },
        navigator: { language: "zh-CN", languages: ["zh-CN"] },
      });
      try {
        const store = usePreferencesStore();
        expect(store.theme).toBe("light");
        expect(store.language).toBe("en");
        expect(store.resolvedLanguage).toBe("en");
        expect(await store.saveTheme("dark")).toBe(true);
        expect(updatePreferences).not.toHaveBeenCalled();
        expect(JSON.parse(entries.get("conflua:client:theme") ?? "null")).toBe("dark");
      } finally {
        resetRemoteContextForTest();
        vi.unstubAllGlobals();
      }
    },
  );

  it.each(["/connections", "/static/connections"])(
    "inherits local instance appearance and language on desktop local Web (%s)",
    async (pathname) => {
      const entries = new Map<string, string>([
        ["conflua:app:appearance", JSON.stringify({ theme: "light", resolvedLanguage: "zh-CN" })],
      ]);
      vi.stubGlobal("window", {
        localStorage: {
          getItem: (key: string) => entries.get(key) ?? null,
          setItem: (key: string, value: string) => {
            entries.set(key, value);
          },
          removeItem: (key: string) => {
            entries.delete(key);
          },
        },
        matchMedia: () => ({ matches: false }),
        location: { pathname, search: "" },
        navigator: { language: "en-US", languages: ["en-US", "en"] },
      });
      try {
        const store = usePreferencesStore();
        expect(store.theme).toBe("light");
        expect(store.resolvedLanguage).toBe("zh-CN");

        vi.mocked(fetchPreferences).mockResolvedValue({
          language: "zh-CN",
          resolvedLanguage: "zh-CN",
          theme: "light",
          userName: "Local Desktop",
        });
        expect(await store.load()).toBe(true);
        expect(store.theme).toBe("light");
        expect(store.language).toBe("zh-CN");
        expect(store.resolvedLanguage).toBe("zh-CN");

        vi.mocked(updatePreferences).mockResolvedValue({
          language: "zh-CN",
          resolvedLanguage: "zh-CN",
          theme: "dark",
          userName: "Local Desktop",
        });
        expect(await store.saveTheme("dark")).toBe(true);
        expect(updatePreferences).toHaveBeenCalledWith({ theme: "dark" });
        expect(store.theme).toBe("dark");
        expect(JSON.parse(entries.get("conflua:app:appearance") ?? "{}")).toEqual({
          theme: "dark",
          resolvedLanguage: "zh-CN",
        });
      } finally {
        resetRemoteContextForTest();
        vi.unstubAllGlobals();
      }
    },
  );

  it("keeps /connections client-local on mobile and remote Gate/LAN targets", async () => {
    const entries = new Map<string, string>([
      ["conflua:app:appearance", JSON.stringify({ theme: "light", resolvedLanguage: "zh-CN" })],
      ["conflua:client:theme", JSON.stringify("dark")],
      ["conflua:client:language", JSON.stringify("en")],
    ]);
    vi.stubGlobal("window", {
      localStorage: {
        getItem: (key: string) => entries.get(key) ?? null,
        setItem: (key: string, value: string) => {
          entries.set(key, value);
        },
        removeItem: (key: string) => {
          entries.delete(key);
        },
      },
      matchMedia: (query: string) => ({ matches: query.includes("720px") }),
      location: { pathname: "/connections", search: "" },
      navigator: { language: "zh-CN", languages: ["zh-CN"] },
    });
    try {
      // Mobile on /connections stays client-local
      const mobileStore = usePreferencesStore();
      expect(mobileStore.theme).toBe("dark");
      expect(mobileStore.language).toBe("en");
      expect(mobileStore.resolvedLanguage).toBe("en");
      expect(await mobileStore.saveTheme("light")).toBe(true);
      expect(updatePreferences).not.toHaveBeenCalled();

      // Remote Gate on wide desktop /connections stays client-local
      setActivePinia(createPinia());
      vi.stubGlobal("window", {
        localStorage: {
          getItem: (key: string) => entries.get(key) ?? null,
          setItem: (key: string, value: string) => {
            entries.set(key, value);
          },
          removeItem: (key: string) => {
            entries.delete(key);
          },
        },
        matchMedia: () => ({ matches: false }),
        location: { pathname: "/connections", search: "" },
        navigator: { language: "zh-CN", languages: ["zh-CN"] },
      });
      enableRemoteMode("pc-home-01");
      const remoteStore = usePreferencesStore();
      expect(remoteStore.theme).toBe("light");
      expect(remoteStore.language).toBe("en");
      expect(remoteStore.resolvedLanguage).toBe("en");
      vi.mocked(fetchPreferences).mockResolvedValue({
        language: "zh-CN",
        resolvedLanguage: "zh-CN",
        theme: "dark",
      });
      expect(await remoteStore.load()).toBe(true);
      expect(remoteStore.theme).toBe("light");
      expect(remoteStore.resolvedLanguage).toBe("en");
      expect(await remoteStore.save("zh-CN")).toBe(true);
      expect(updatePreferences).not.toHaveBeenCalled();
    } finally {
      resetRemoteContextForTest();
      vi.unstubAllGlobals();
    }
  });

  it("applies external Android preference change events to local storage, appearance, speech, and device label without writing to PC", () => {
    const entries = new Map<string, string>();
    const syncClientPreferences = vi.fn();
    vi.stubGlobal("window", {
      localStorage: {
        getItem: (key: string) => entries.get(key) ?? null,
        setItem: (key: string, value: string) => {
          entries.set(key, value);
        },
        removeItem: (key: string) => {
          entries.delete(key);
        },
      },
      navigator: { language: "zh-CN", languages: ["zh-CN"] },
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ apiVersion: 5, platform: "android", devices: [] }),
        syncClientPreferences,
      },
    });
    try {
      enableRemoteMode("pc-home-01");
      resetSpeechPlaybackForTest();
      const store = usePreferencesStore();
      const speech = useSpeechPlayback();

      store.applyAndroidClientPreferences({
        theme: "dark",
        language: "en",
        locale: "en",
        autoReadAloud: true,
        deviceLabel: "Pixel 9 Pro",
      });

      expect(store.theme).toBe("dark");
      expect(store.language).toBe("en");
      expect(store.resolvedLanguage).toBe("en");
      expect(store.clientPreferencesRevision).toBe(1);
      expect(speech.autoReadEnabled.value).toBe(true);
      expect(JSON.parse(entries.get("conflua:client:theme") ?? "null")).toBe("dark");
      expect(JSON.parse(entries.get("conflua:client:language") ?? "null")).toBe("en");
      expect(entries.get("conflua:client:auto-read-aloud")).toBe("true");
      expect(entries.get("conflua:client:device-label")).toBe("Pixel 9 Pro");
      expect(updatePreferences).not.toHaveBeenCalled();
      expect(syncClientPreferences).not.toHaveBeenCalled();

      // Turning off autoReadAloud and clearing deviceLabel syncs immediately
      store.applyAndroidClientPreferences({
        theme: "system",
        language: "system",
        locale: "zh-CN",
        autoReadAloud: false,
        deviceLabel: "",
      });
      expect(store.theme).toBe("system");
      expect(store.language).toBe("system");
      expect(store.resolvedLanguage).toBe("zh-CN");
      expect(store.clientPreferencesRevision).toBe(2);
      expect(speech.autoReadEnabled.value).toBe(false);
      expect(entries.get("conflua:client:auto-read-aloud")).toBe("false");
      expect(entries.has("conflua:client:device-label")).toBe(false);
    } finally {
      resetSpeechPlaybackForTest();
      resetRemoteContextForTest();
      vi.unstubAllGlobals();
    }
  });

  it("reads and writes local PC preferences with { local: true } while controlling a desktop peer", async () => {
    const entries = new Map<string, string>();
    vi.stubGlobal("window", {
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
      localStorage: {
        getItem: (key: string) => entries.get(key) ?? null,
        setItem: (key: string, value: string) => {
          entries.set(key, value);
        },
        removeItem: (key: string) => {
          entries.delete(key);
        },
      },
      navigator: { language: "zh-CN", languages: ["zh-CN"] },
    });
    try {
      selectDesktopPeer(desktopPeer({ targetId: "peer-1", status: "authorized" }));
      const store = usePreferencesStore();
      vi.mocked(fetchPreferences).mockResolvedValue({
        language: "en",
        resolvedLanguage: "en",
        theme: "light",
        userName: "Local Host",
      });
      expect(await store.load({ local: true })).toBe(true);
      expect(fetchPreferences).toHaveBeenCalledWith({ local: true });
      expect(store.theme).toBe("light");
      expect(store.language).toBe("en");
      expect(store.userName).toBe("Local Host");

      vi.mocked(updatePreferences).mockResolvedValue({
        language: "en",
        resolvedLanguage: "en",
        theme: "dark",
        userName: "Local Host",
      });
      expect(await store.saveTheme("dark", { local: true })).toBe(true);
      expect(updatePreferences).toHaveBeenCalledWith({ theme: "dark" }, { local: true });
      expect(store.theme).toBe("dark");
    } finally {
      resetRemoteContextForTest();
      vi.unstubAllGlobals();
    }
  });

  it.each([false, true])(
    "preserves local PC language and theme across peer switches and saves theme locally (desktopShell=%s)",
    async (desktopShell) => {
      const entries = new Map<string, string>([
        ["conflua:app:appearance", JSON.stringify({ theme: "light", resolvedLanguage: "zh-CN" })],
        ["conflua:client:theme", JSON.stringify("dark")],
        ["conflua:client:language", JSON.stringify("en")],
      ]);
      vi.stubGlobal("window", {
        ...(desktopShell ? { __confluaDesktopShell: { kind: "tauri", apiVersion: 1 } } : {}),
        localStorage: {
          getItem: (key: string) => entries.get(key) ?? null,
          setItem: (key: string, value: string) => {
            entries.set(key, value);
          },
          removeItem: (key: string) => {
            entries.delete(key);
          },
        },
        matchMedia: () => ({ matches: false }),
        navigator: { language: "en-US", languages: ["en-US", "en"] },
      });
      try {
        const store = usePreferencesStore();
        vi.mocked(fetchPreferences).mockResolvedValueOnce({
          language: "zh-CN",
          resolvedLanguage: "zh-CN",
          theme: "light",
          userName: "Local Host",
        });
        expect(await store.load()).toBe(true);
        expect(store.language).toBe("zh-CN");
        expect(store.resolvedLanguage).toBe("zh-CN");
        expect(store.theme).toBe("light");

        // Switching to a remote peer resets remote workspace fields but keeps local PC language & theme
        selectDesktopPeer(desktopPeer({ targetId: "peer-1", status: "authorized" }));
        store.reset();
        expect(store.language).toBe("zh-CN");
        expect(store.resolvedLanguage).toBe("zh-CN");
        expect(store.theme).toBe("light");

        // Loading the remote peer's preferences updates remote userName only, never our language/theme
        vi.mocked(fetchPreferences).mockResolvedValueOnce({
          language: "en",
          resolvedLanguage: "en",
          theme: "dark",
          userName: "Remote Host",
        });
        expect(await store.load()).toBe(true);
        expect(store.language).toBe("zh-CN");
        expect(store.resolvedLanguage).toBe("zh-CN");
        expect(store.theme).toBe("light");
        expect(store.userName).toBe("Remote Host");

        // Toggling theme from the app menu saves to our local PC backend without touching remote userName
        vi.mocked(updatePreferences).mockResolvedValueOnce({
          language: "zh-CN",
          resolvedLanguage: "zh-CN",
          theme: "dark",
          userName: "Local Host",
        });
        expect(await store.saveTheme("dark")).toBe(true);
        expect(updatePreferences).toHaveBeenCalledWith({ theme: "dark" }, { local: true });
        expect(store.theme).toBe("dark");
        expect(store.resolvedLanguage).toBe("zh-CN");
        expect(store.userName).toBe("Remote Host");
        expect(JSON.parse(entries.get("conflua:app:appearance") ?? "{}")).toEqual({
          theme: "dark",
          resolvedLanguage: "zh-CN",
        });
      } finally {
        resetRemoteContextForTest();
        vi.unstubAllGlobals();
      }
    },
  );
});
