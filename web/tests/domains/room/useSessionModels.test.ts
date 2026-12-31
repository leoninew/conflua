import { setImmediate } from "node:timers/promises";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, ref } from "vue";
import { createPinia, setActivePinia } from "pinia";

import {
  createModelFilterStorage,
  createNewSessionSelectionStorage,
  currentModelEfforts,
  describeMemberModel,
  filterSessionModels,
  isModelEligibleMember,
  modelTarget,
  resolveReasoningEffort,
  resolveSessionModel,
  useSessionModels,
} from "@/domains/room/useSessionModels";
import { ApiClientError } from "@/services/api";
import { appCacheKey } from "@/services/cacheKeys";
import { fetchMemberModels, updateMemberModel } from "@/services/roomApi";
import type { SessionModelCatalog } from "@/services/roomApi";
import type { JSONStorage } from "@/services/storage";
import { useToastsStore } from "@/stores/toasts";

import { roomFixture } from "../../fixtures/room";

vi.mock("@/services/roomApi", () => ({
  fetchMemberModels: vi.fn(),
  updateMemberModel: vi.fn(),
}));

function catalog(
  sessionId = "session-frontend",
  currentModel: string | null = "old",
): SessionModelCatalog {
  return {
    sessionId,
    currentModel,
    provider: "provider",
    models: [
      { id: "old-id", model: "old", displayName: "Old", description: "" },
      { id: "new-id", model: "new", displayName: "New", description: "" },
    ],
  };
}

function deferred<Value>() {
  let resolve!: (value: Value) => void;
  const promise = new Promise<Value>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

describe("session model selection", () => {
  const scopes: ReturnType<typeof effectScope>[] = [];

  beforeEach(() => {
    setActivePinia(createPinia());
    vi.mocked(fetchMemberModels).mockReset().mockResolvedValue(catalog());
    vi.mocked(updateMemberModel).mockReset().mockResolvedValue(catalog("session-frontend", "new"));
  });
  afterEach(() => {
    scopes.forEach((scope) => scope.stop());
    scopes.length = 0;
  });

  function setup() {
    const room = ref("room");
    const channel = ref("channel");
    const members = ref(roomFixture().members);
    const selected = ref(["frontend-worker"]);
    const scope = effectScope();
    scopes.push(scope);
    let models!: ReturnType<typeof useSessionModels>;
    scope.run(() => {
      models = useSessionModels(
        () => room.value,
        () => channel.value,
        () => modelTarget(members.value, selected.value),
      );
    });
    return { room, channel, members, selected, models, scope, toasts: useToastsStore() };
  }

  it("filters session models by displayName and model case-insensitively", () => {
    const models = [
      { id: "1", model: "gpt-5.4", displayName: "GPT-5.4", description: "" },
      { id: "2", model: "gpt-5.3-codex", displayName: "Codex Fast", description: "" },
      { id: "3", model: "o3-mini", displayName: "Reasoning Mini", description: "" },
    ];

    expect(filterSessionModels(models, "")).toEqual(models);
    expect(filterSessionModels(models, "   ")).toEqual(models);
    expect(filterSessionModels(models, "codex")).toEqual([models[1]]);
    expect(filterSessionModels(models, "GPT-5")).toEqual([models[0], models[1]]);
    expect(filterSessionModels(models, "reasoning")).toEqual([models[2]]);
    expect(filterSessionModels(models, "nonexistent")).toEqual([]);
  });

  it("persists and clears the model filter via storage safely", () => {
    const values = new Map<string, string>();
    const storage: JSONStorage = {
      getItem: (key) => values.get(key) ?? null,
      setItem: (key, value) => values.set(key, value),
      removeItem: (key) => void values.delete(key),
    };
    const key = appCacheKey("member-model-filter");

    const filterStorage = createModelFilterStorage(storage);
    expect(filterStorage.load()).toBe("");

    filterStorage.save("codex");
    expect(values.get(key)).toBe(JSON.stringify("codex"));
    expect(createModelFilterStorage(storage).load()).toBe("codex");

    filterStorage.save("");
    expect(values.has(key)).toBe(false);
    expect(createModelFilterStorage(storage).load()).toBe("");

    values.set(key, "123");
    expect(createModelFilterStorage(storage).load()).toBe("");
    expect(createModelFilterStorage(null).load()).toBe("");

    const broken: JSONStorage = {
      getItem: () => {
        throw new Error("denied");
      },
      setItem: () => {
        throw new Error("quota");
      },
      removeItem: () => {
        throw new Error("denied");
      },
    };
    expect(createModelFilterStorage(broken).load()).toBe("");
    expect(() => createModelFilterStorage(broken).save("gpt")).not.toThrow();
    expect(() => createModelFilterStorage(broken).save("")).not.toThrow();
  });

  it("persists runtime, model, and reasoning effort under one unified app cache key", () => {
    const values = new Map<string, string>();
    const storage: JSONStorage = {
      getItem: (key) => values.get(key) ?? null,
      setItem: (key, value) => values.set(key, value),
      removeItem: (key) => void values.delete(key),
    };
    const key = appCacheKey("member-new-session");
    expect(key).toBe("conflua:app:member-new-session");

    const selectionStorage = createNewSessionSelectionStorage(storage);
    expect(selectionStorage.load()).toEqual({});

    selectionStorage.save({
      runtime: "antigravity",
      runtimes: {
        codex: { model: "gpt-6.2-sol", reasoningEffort: "high" },
        antigravity: { model: "gemini-4-neon", reasoningEffort: "xhigh" },
      },
    });
    expect(values.size).toBe(1);
    expect(createNewSessionSelectionStorage(storage).load()).toEqual({
      runtime: "antigravity",
      runtimes: {
        codex: { model: "gpt-6.2-sol", reasoningEffort: "high" },
        antigravity: { model: "gemini-4-neon", reasoningEffort: "xhigh" },
      },
    });

    values.set(key, JSON.stringify({ runtime: "unknown", runtimes: { codex: { model: "  " } } }));
    expect(createNewSessionSelectionStorage(storage).load()).toEqual({});

    selectionStorage.save({});
    expect(values.has(key)).toBe(false);
    expect(createNewSessionSelectionStorage(null).load()).toEqual({});
  });

  it("resolves preferred model and reasoning effort with model defaults as fallback", () => {
    const models = [
      {
        id: "gemini-4-neon",
        model: "gemini-4-neon",
        displayName: "Gemini 4 Neon",
        description: "",
        defaultReasoningEffort: "high",
        supportedReasoningEfforts: ["low", "medium", "high", "xhigh"],
      },
      {
        id: "orchestrator",
        model: "gemini-pro-orchestrator-neon",
        displayName: "Orchestrator (Neon)",
        description: "",
        defaultReasoningEffort: null,
        supportedReasoningEfforts: [],
      },
    ];

    expect(resolveSessionModel(models, [models[1]], "gemini-4-neon")).toBe("gemini-4-neon");
    expect(resolveSessionModel(models, [models[1]], "missing")).toBe(
      "gemini-pro-orchestrator-neon",
    );
    expect(resolveReasoningEffort(models[0], "medium")).toBe("medium");
    expect(resolveReasoningEffort(models[0], "ultra")).toBe("high");
    expect(resolveReasoningEffort(models[1], "high")).toBe("");

    const mediumDefaultWithHigh = {
      id: "m-high",
      model: "m-high",
      displayName: "Model High",
      description: "",
      defaultReasoningEffort: "medium",
      supportedReasoningEfforts: ["low", "medium", "high"],
    };
    const mediumDefaultNoHigh = {
      id: "m-no-high",
      model: "m-no-high",
      displayName: "Model No High",
      description: "",
      defaultReasoningEffort: "medium",
      supportedReasoningEfforts: ["low", "medium"],
    };
    expect(resolveReasoningEffort(mediumDefaultWithHigh)).toBe("high");
    expect(resolveReasoningEffort(mediumDefaultNoHigh)).toBe("medium");
  });

  it("only targets exactly one directly selected active agent binding", () => {
    const members = roomFixture().members;
    expect(modelTarget(members, ["frontend-worker"])?.sessionId).toBe("session-frontend");
    for (const selected of [[], ["frontend-worker", "backend-worker"], ["absent"], ["user"]]) {
      expect(modelTarget(members, selected)).toBeUndefined();
    }
    expect(
      modelTarget([{ ...members[0], deletedAt: "2026-11-15" }], [members[0].id]),
    ).toBeUndefined();
    expect(modelTarget([{ ...members[0], sessionId: null }], [members[0].id])).toBeUndefined();
    expect(
      modelTarget([{ ...members[0], hostingMode: "external" }], [members[0].id]),
    ).toBeUndefined();
    expect(isModelEligibleMember({ ...members[0], hostingMode: "external" })).toBe(false);
  });

  it.each(["offline", "unknown"] as const)("does not load models for a %s session", (presence) => {
    const member = { ...roomFixture().members[0], presence };
    expect(modelTarget([member], [member.id])).toBeUndefined();
  });

  it("reads full currentModelReasoningEfforts directly even when currentModel is outside allowed models", () => {
    const offWhitelist: SessionModelCatalog = {
      sessionId: "s1",
      provider: "antigravity",
      currentModel: "legacy-model",
      currentModelDisplayName: "Legacy Model",
      currentReasoningEffort: "high",
      currentModelReasoningEfforts: ["low", "medium", "high"],
      models: [{ id: "m2", model: "model-2", displayName: "Model 2", description: "" }],
    };
    expect(currentModelEfforts(offWhitelist)).toEqual(["low", "medium", "high"]);

    expect(
      currentModelEfforts({
        sessionId: "s1",
        provider: "codex",
        currentModel: null,
        currentModelReasoningEfforts: ["low", "high"],
        models: [],
      }),
    ).toEqual([]);
    expect(currentModelEfforts(undefined)).toEqual([]);
  });

  it("reads real current model without treating a default recipient as the target", async () => {
    vi.mocked(fetchMemberModels).mockResolvedValueOnce(catalog("session-frontend", "unlisted"));
    const { models } = setup();
    await setImmediate();
    expect(models.catalog.value?.currentModel).toBe("unlisted");
    expect(fetchMemberModels).toHaveBeenCalledTimes(1);
    expect(fetchMemberModels).toHaveBeenCalledWith("room", "frontend-worker", "channel");
    await setImmediate();
    expect(fetchMemberModels).toHaveBeenCalledTimes(1);
  });

  it("clears the model state when selection becomes multiple or absent", async () => {
    const { selected, models } = setup();
    await setImmediate();
    selected.value = ["frontend-worker", "backend-worker"];
    expect(models.catalog.value).toBeUndefined();
    await models.select("new");
    selected.value = [];
    await setImmediate();
    expect(updateMemberModel).not.toHaveBeenCalled();
    expect(fetchMemberModels).toHaveBeenCalledTimes(1);
  });

  it.each(["room", "channel", "binding"])(
    "rejects an old read after changing %s",
    async (change) => {
      const old = deferred<SessionModelCatalog>();
      vi.mocked(fetchMemberModels).mockReturnValueOnce(old.promise);
      const { room, channel, members, models } = setup();
      vi.mocked(fetchMemberModels).mockResolvedValue(
        catalog(change === "binding" ? "rebound" : "session-frontend", "new"),
      );
      if (change === "room") {
        room.value = "other-room";
      } else if (change === "channel") {
        channel.value = "other-channel";
      } else {
        members.value[0].sessionId = "rebound";
      }
      await setImmediate();
      old.resolve(catalog());
      await setImmediate();
      expect(models.catalog.value?.currentModel).toBe("new");
      expect(models.loading.value).toBe(false);
    },
  );

  it("does not fetch for external members or intermediate channel-switch states", async () => {
    const { channel, members, selected } = setup();
    await setImmediate();
    expect(fetchMemberModels).toHaveBeenCalledTimes(1);

    // Simultaneous channel change + member reset in the same synchronous tick (e.g. Vue prop patch)
    // must not issue a mismatched request against the new channel with the previous member.
    channel.value = "next-channel";
    selected.value = [];
    await setImmediate();
    expect(fetchMemberModels).toHaveBeenCalledTimes(1);

    // External session members must never trigger model catalog fetches even when directly passed.
    const externalMember = { ...members.value[0], hostingMode: "external" as const };
    const extScope = effectScope();
    scopes.push(extScope);
    extScope.run(() => {
      useSessionModels(
        () => "room",
        () => "channel",
        () => externalMember,
      );
    });
    await setImmediate();
    expect(fetchMemberModels).toHaveBeenCalledTimes(1);
  });

  it("ignores an old result even when selection returns to the original member", async () => {
    const old = deferred<SessionModelCatalog>();
    vi.mocked(fetchMemberModels).mockReturnValueOnce(old.promise);
    const { selected, models } = setup();
    selected.value = [];
    selected.value = ["frontend-worker"];
    await setImmediate();
    old.resolve(catalog("session-frontend", "stale"));
    await setImmediate();
    expect(models.catalog.value?.currentModel).toBe("old");
  });

  it("switches the exact binding once and only displays the confirmed model", async () => {
    const pending = deferred<SessionModelCatalog>();
    vi.mocked(updateMemberModel).mockReturnValueOnce(pending.promise);
    const { models } = setup();
    await setImmediate();
    const first = models.select("new");
    await models.select("new");
    expect(models.updating.value).toBe(true);
    expect(models.catalog.value?.currentModel).toBe("old");
    expect(updateMemberModel).toHaveBeenCalledTimes(1);
    expect(updateMemberModel).toHaveBeenCalledWith("room", "frontend-worker", "channel", {
      sessionId: "session-frontend",
      model: "new",
    });
    pending.resolve(catalog("session-frontend", "new"));
    await first;
    expect(models.catalog.value?.currentModel).toBe("new");
    expect(useToastsStore().items).toEqual([]);
  });

  it.each(["rejected", "unknown"])("rereads after %s without resubmitting", async (failure) => {
    vi.mocked(updateMemberModel).mockRejectedValueOnce(
      failure === "rejected"
        ? new ApiClientError("safe", "http_error", {
            status: 409,
            code: "session_model_update_rejected",
            requestId: "req",
          })
        : new ApiClientError("private", "network_error"),
    );
    const { models } = setup();
    await setImmediate();
    vi.mocked(fetchMemberModels).mockResolvedValueOnce(catalog("session-frontend", "new"));
    await models.select("new");
    expect(models.catalog.value?.currentModel).toBe("new");
    expect(useToastsStore().items[0].message.key).toBe(
      failure === "rejected"
        ? "errors.session_model_update_rejected"
        : "errors.session_model_update_unknown",
    );
    expect(useToastsStore().items[0].tone).toBe("error");
    if (failure === "rejected") {
      expect(useToastsStore().items[0].message.requestId).toBe("req");
    }
    expect(updateMemberModel).toHaveBeenCalledTimes(1);
    expect(fetchMemberModels).toHaveBeenCalledTimes(2);
  });

  it("does not apply an update result to a different member", async () => {
    const pending = deferred<SessionModelCatalog>();
    vi.mocked(updateMemberModel).mockReturnValueOnce(pending.promise);
    const { models, selected } = setup();
    await setImmediate();
    const update = models.select("new");
    vi.mocked(fetchMemberModels).mockResolvedValueOnce(catalog("session-backend", "other"));
    selected.value = ["backend-worker"];
    await setImmediate();
    pending.resolve(catalog("session-frontend", "new"));
    await update;
    expect(models.catalog.value?.currentModel).toBe("other");
    expect(useToastsStore().items).toEqual([]);
    expect(models.updating.value).toBe(false);
  });

  it("keeps failed reads and changed bindings unavailable until refreshed", async () => {
    vi.mocked(fetchMemberModels).mockResolvedValueOnce(catalog("wrong-session"));
    const { models } = setup();
    await setImmediate();
    expect(models.catalog.value).toBeUndefined();
    expect(useToastsStore().items[0]).toMatchObject({
      tone: "error",
      message: { key: "errors.session_binding_changed" },
    });
    await models.select("new");
    expect(updateMemberModel).not.toHaveBeenCalled();
    await models.refresh();
    expect(models.catalog.value?.sessionId).toBe("session-frontend");
  });

  it("switches reasoning effort on the current model and confirms update", async () => {
    const withEfforts: SessionModelCatalog = {
      sessionId: "session-frontend",
      currentModel: "old",
      currentModelDisplayName: "Old",
      currentReasoningEffort: "high",
      currentModelReasoningEfforts: ["low", "medium", "high"],
      provider: "provider",
      models: [
        {
          id: "old-id",
          model: "old",
          displayName: "Old",
          description: "",
          defaultReasoningEffort: "medium",
          supportedReasoningEfforts: ["low", "medium", "high"],
        },
      ],
    };
    vi.mocked(fetchMemberModels).mockResolvedValueOnce(withEfforts);
    vi.mocked(updateMemberModel).mockResolvedValueOnce({
      ...withEfforts,
      currentReasoningEffort: "low",
    });

    const { models } = setup();
    await setImmediate();
    expect(currentModelEfforts(models.catalog.value)).toEqual(["low", "medium", "high"]);

    await models.selectReasoningEffort("high");
    expect(updateMemberModel).not.toHaveBeenCalled();

    await models.selectReasoningEffort("low");
    expect(updateMemberModel).toHaveBeenCalledWith("room", "frontend-worker", "channel", {
      sessionId: "session-frontend",
      model: "old",
      reasoningEffort: "low",
    });
    expect(models.catalog.value?.currentReasoningEffort).toBe("low");
  });

  it("does not start follow-up reads after disposal", async () => {
    const pending = deferred<SessionModelCatalog>();
    vi.mocked(updateMemberModel).mockReturnValueOnce(pending.promise);
    const { models, scope } = setup();
    await setImmediate();
    const update = models.select("new");
    scope.stop();
    pending.resolve(catalog("session-frontend", "new"));
    await update;
    expect(fetchMemberModels).toHaveBeenCalledTimes(1);
    expect(useToastsStore().items).toEqual([]);
  });

  it("shares catalog reads and updates between picker and member details without duplicate fetches", async () => {
    const withEfforts: SessionModelCatalog = {
      sessionId: "session-frontend",
      currentModel: "old",
      currentReasoningEffort: "high",
      provider: "provider",
      models: [
        {
          id: "old-id",
          model: "old",
          displayName: "Old Model",
          description: "",
          defaultReasoningEffort: "medium",
          supportedReasoningEfforts: ["low", "medium", "high"],
        },
        {
          id: "new-id",
          model: "new",
          displayName: "New Model",
          description: "",
          defaultReasoningEffort: "high",
          supportedReasoningEfforts: ["medium", "high"],
        },
      ],
    };
    vi.mocked(fetchMemberModels).mockResolvedValueOnce(withEfforts);
    vi.mocked(updateMemberModel).mockResolvedValueOnce({
      ...withEfforts,
      currentModel: "new",
      currentReasoningEffort: "medium",
    });

    const { room, channel, members, selected, models: pickerModels } = setup();
    const detailScope = effectScope();
    scopes.push(detailScope);
    let detailModels!: ReturnType<typeof useSessionModels>;
    detailScope.run(() => {
      detailModels = useSessionModels(
        () => room.value,
        () => channel.value,
        () => (isModelEligibleMember(members.value[0]) ? members.value[0] : undefined),
        { notifyOnReadError: false },
      );
    });

    await setImmediate();
    expect(fetchMemberModels).toHaveBeenCalledTimes(1);
    expect(detailModels.catalog.value?.currentModel).toBe("old");
    expect(detailModels.catalog.value?.currentReasoningEffort).toBe("high");

    await pickerModels.select("new", "medium");
    expect(detailModels.catalog.value?.currentModel).toBe("new");
    expect(detailModels.catalog.value?.currentReasoningEffort).toBe("medium");

    selected.value = ["frontend-worker", "backend-worker"];
    expect(pickerModels.catalog.value).toBeUndefined();
    expect(detailModels.catalog.value?.currentModel).toBe("new");
    expect(detailModels.catalog.value?.currentReasoningEffort).toBe("medium");
  });

  it("suppresses read error toasts when only silent member details watches the session", async () => {
    vi.mocked(fetchMemberModels).mockRejectedValueOnce(new ApiClientError("down", "network_error"));
    const members = roomFixture().members;
    const scope = effectScope();
    scopes.push(scope);
    let detailModels!: ReturnType<typeof useSessionModels>;
    scope.run(() => {
      detailModels = useSessionModels(
        () => "room",
        () => "channel",
        () => members[0],
        { notifyOnReadError: false },
      );
    });
    await setImmediate();
    expect(detailModels.catalog.value).toBeUndefined();
    expect(detailModels.loading.value).toBe(false);
    expect(useToastsStore().items).toEqual([]);
  });

  it("summarizes member model and reasoning effort states for details panel", () => {
    expect(describeMemberModel({ eligible: false, loading: false, catalog: undefined })).toEqual({
      model: { state: "unknown" },
      reasoningEffort: { state: "unknown" },
    });
    expect(describeMemberModel({ eligible: true, loading: true, catalog: undefined })).toEqual({
      model: { state: "loading" },
      reasoningEffort: { state: "loading" },
    });
    expect(
      describeMemberModel({
        eligible: true,
        loading: false,
        catalog: {
          sessionId: "s1",
          provider: "antigravity",
          currentModel: "gemini-4-neon",
          currentModelDisplayName: "Gemini 4 Neon",
          currentReasoningEffort: "high",
          currentModelReasoningEfforts: ["low", "medium", "high"],
          models: [],
        },
      }),
    ).toEqual({
      model: { state: "value", value: "gemini-4-neon", title: "Gemini 4 Neon" },
      reasoningEffort: { state: "value", value: "high", title: "high" },
    });
    expect(
      describeMemberModel({
        eligible: true,
        loading: false,
        catalog: {
          sessionId: "s1",
          provider: "antigravity",
          currentModel: "orchestrator",
          currentModelDisplayName: "Orchestrator",
          currentReasoningEffort: null,
          currentModelReasoningEfforts: [],
          models: [],
        },
      }),
    ).toEqual({
      model: { state: "value", value: "orchestrator", title: "Orchestrator" },
      reasoningEffort: { state: "none" },
    });
    expect(
      describeMemberModel({
        eligible: true,
        loading: false,
        catalog: {
          sessionId: "s1",
          provider: "codex",
          currentModel: "gpt-5.4",
          currentModelDisplayName: null,
          currentReasoningEffort: null,
          currentModelReasoningEfforts: ["low", "high"],
          models: [],
        },
      }),
    ).toEqual({
      model: { state: "value", value: "gpt-5.4", title: "gpt-5.4" },
      reasoningEffort: { state: "unknown" },
    });
  });
});
