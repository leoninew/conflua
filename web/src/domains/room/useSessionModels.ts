import { computed, onScopeDispose, watch } from "vue";

import { appCacheKey } from "@/services/cacheKeys";
import type {
  AgentRuntime,
  Member,
  SessionModelCatalog,
  SessionModelOption,
} from "@/services/roomApi";
import { AGENT_RUNTIMES, isAgentRuntime } from "@/services/runtimeRegistry";
import { browserStorage, readJSON, writeJSON } from "@/services/storage";
import type { JSONStorage } from "@/services/storage";
import {
  sessionModelScopeKey,
  useSessionModelsStore,
  type SessionModelSubscriptionOptions,
  type SessionModelTarget,
} from "@/stores/sessionModels";

export function isModelEligibleMember(member: Member | undefined): member is Member {
  return Boolean(
    member &&
    member.kind === "agent" &&
    member.hostingMode !== "external" &&
    !member.deletedAt &&
    member.sessionId &&
    (member.presence === "available" || member.presence === "busy"),
  );
}

export function modelTarget(members: Member[], selectedIds: string[]): Member | undefined {
  if (selectedIds.length !== 1) {
    return undefined;
  }
  const candidate = members.find((member) => member.id === selectedIds[0]);
  return isModelEligibleMember(candidate) ? candidate : undefined;
}

export function filterSessionModels(
  models: SessionModelOption[],
  query: string,
): SessionModelOption[] {
  const normalized = query.trim().toLowerCase();
  if (!normalized) {
    return models;
  }
  return models.filter(
    (option) =>
      option.displayName.toLowerCase().includes(normalized) ||
      option.model.toLowerCase().includes(normalized),
  );
}

export function createModelFilterStorage(storage: JSONStorage | null = browserStorage()) {
  return {
    load(): string {
      if (!storage) {
        return "";
      }
      try {
        const saved = readJSON<unknown>(storage, appCacheKey("member-model-filter"), "");
        return typeof saved === "string" ? saved : "";
      } catch {
        return "";
      }
    },
    save(query: string): void {
      if (!storage) {
        return;
      }
      const key = appCacheKey("member-model-filter");
      try {
        if (query) {
          writeJSON(storage, key, query);
        } else {
          storage.removeItem(key);
        }
      } catch {
        // Keep the current session usable when browser storage is unavailable.
      }
    },
  };
}

export type CachedRuntimeSessionChoice = {
  model?: string;
  reasoningEffort?: string;
};

export type CachedNewSessionSelection = {
  runtime?: AgentRuntime;
  runtimes?: Partial<Record<AgentRuntime, CachedRuntimeSessionChoice>>;
};

function normalizeChoice(value: unknown): CachedRuntimeSessionChoice | undefined {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return undefined;
  }
  const record = value as Record<string, unknown>;
  const model = typeof record.model === "string" ? record.model.trim() : "";
  const reasoningEffort =
    typeof record.reasoningEffort === "string" ? record.reasoningEffort.trim() : "";
  if (!model && !reasoningEffort) {
    return undefined;
  }
  return {
    ...(model ? { model } : {}),
    ...(reasoningEffort ? { reasoningEffort } : {}),
  };
}

function normalizeSelection(value: unknown): CachedNewSessionSelection {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return {};
  }
  const record = value as Record<string, unknown>;
  const runtime = isAgentRuntime(record.runtime) ? record.runtime : undefined;
  const runtimes: Partial<Record<AgentRuntime, CachedRuntimeSessionChoice>> = {};
  if (record.runtimes && typeof record.runtimes === "object" && !Array.isArray(record.runtimes)) {
    const rawRuntimes = record.runtimes as Record<string, unknown>;
    for (const descriptor of AGENT_RUNTIMES) {
      const choice = normalizeChoice(rawRuntimes[descriptor.id]);
      if (choice) {
        runtimes[descriptor.id] = choice;
      }
    }
  }
  return {
    ...(runtime ? { runtime } : {}),
    ...(Object.keys(runtimes).length ? { runtimes } : {}),
  };
}

export function createNewSessionSelectionStorage(storage: JSONStorage | null = browserStorage()) {
  return {
    load(): CachedNewSessionSelection {
      if (!storage) {
        return {};
      }
      try {
        return normalizeSelection(
          readJSON<unknown>(storage, appCacheKey("member-new-session"), null),
        );
      } catch {
        return {};
      }
    },
    save(selection: CachedNewSessionSelection): void {
      if (!storage) {
        return;
      }
      const key = appCacheKey("member-new-session");
      const normalized = normalizeSelection(selection);
      try {
        if (normalized.runtime || normalized.runtimes) {
          writeJSON(storage, key, normalized);
        } else {
          storage.removeItem(key);
        }
      } catch {
        // Keep the current session usable when browser storage is unavailable.
      }
    },
  };
}

export function resolveSessionModel(
  models: SessionModelOption[],
  filtered: SessionModelOption[],
  preferred?: string,
): string {
  if (preferred && models.some((option) => option.model === preferred)) {
    return preferred;
  }
  return filtered[0]?.model ?? models[0]?.model ?? "";
}

export function resolveReasoningEffort(
  option: SessionModelOption | undefined,
  preferred?: string,
): string {
  const supported = option?.supportedReasoningEfforts ?? [];
  if (!supported.length) {
    return "";
  }
  if (preferred && supported.includes(preferred)) {
    return preferred;
  }
  if (option?.defaultReasoningEffort && supported.includes(option.defaultReasoningEffort)) {
    return option.defaultReasoningEffort;
  }
  return supported[0] ?? "";
}

export function currentModelEfforts(catalog: SessionModelCatalog | undefined): string[] {
  if (!catalog?.currentModel) {
    return [];
  }
  return catalog.currentModelReasoningEfforts ?? [];
}

export type MemberModelSummary = {
  model: {
    state: "loading" | "value" | "unknown";
    value?: string;
    title?: string;
  };
  reasoningEffort: {
    state: "loading" | "value" | "none" | "unknown";
    value?: string;
    title?: string;
  };
};

export function describeMemberModel(input: {
  eligible: boolean;
  loading: boolean;
  catalog: SessionModelCatalog | undefined;
}): MemberModelSummary {
  if (!input.eligible) {
    return {
      model: { state: "unknown" },
      reasoningEffort: { state: "unknown" },
    };
  }
  if (input.loading && !input.catalog) {
    return {
      model: { state: "loading" },
      reasoningEffort: { state: "loading" },
    };
  }
  if (!input.catalog) {
    return {
      model: { state: "unknown" },
      reasoningEffort: { state: "unknown" },
    };
  }
  const currentModel = input.catalog.currentModel;
  const model: MemberModelSummary["model"] = currentModel
    ? {
        state: "value",
        value: currentModel,
        title: input.catalog.currentModelDisplayName || currentModel,
      }
    : { state: "unknown" };
  const effort = input.catalog.currentReasoningEffort;
  const reasoningEffort: MemberModelSummary["reasoningEffort"] = effort
    ? { state: "value", value: effort, title: effort }
    : currentModelEfforts(input.catalog).length === 0
      ? { state: "none" }
      : { state: "unknown" };
  return { model, reasoningEffort };
}

export function useSessionModels(
  roomId: () => string,
  channelId: () => string,
  member: () => Member | undefined,
  options: SessionModelSubscriptionOptions = {},
) {
  const store = useSessionModelsStore();
  const target = computed<SessionModelTarget | undefined>(() => {
    const currentRoomId = roomId();
    const currentChannelId = channelId();
    const currentMember = member();
    if (
      !currentRoomId ||
      !currentChannelId ||
      !currentMember?.sessionId ||
      currentMember.hostingMode === "external"
    ) {
      return undefined;
    }
    return {
      roomId: currentRoomId,
      channelId: currentChannelId,
      memberId: currentMember.id,
      sessionId: currentMember.sessionId,
    };
  });
  const scope = computed(() => (target.value ? sessionModelScopeKey(target.value) : undefined));
  const catalog = computed(() => (scope.value ? store.entries[scope.value]?.catalog : undefined));
  const loading = computed(() =>
    scope.value ? Boolean(store.entries[scope.value]?.loading) : false,
  );
  const updating = computed(() =>
    scope.value ? Boolean(store.entries[scope.value]?.updating) : false,
  );

  let subscribedKey: string | undefined;
  let disposed = false;
  let pendingGeneration = 0;

  function applySubscription(): void {
    if (disposed) {
      return;
    }
    const nextTarget = target.value;
    const nextScope = nextTarget ? sessionModelScopeKey(nextTarget) : undefined;
    if (subscribedKey !== undefined && subscribedKey !== nextScope) {
      store.unsubscribe(subscribedKey, options);
      subscribedKey = undefined;
    }
    if (nextTarget && subscribedKey !== nextScope) {
      subscribedKey = store.subscribe(nextTarget, options);
    }
  }

  applySubscription();

  watch(
    scope,
    (nextScope) => {
      if (subscribedKey !== undefined && subscribedKey !== nextScope) {
        store.unsubscribe(subscribedKey, options);
        subscribedKey = undefined;
      }
      const generation = ++pendingGeneration;
      queueMicrotask(() => {
        if (generation === pendingGeneration) {
          applySubscription();
        }
      });
    },
    { flush: "sync" },
  );
  onScopeDispose(() => {
    disposed = true;
    pendingGeneration += 1;
    if (subscribedKey !== undefined) {
      store.unsubscribe(subscribedKey, options);
      subscribedKey = undefined;
    }
  });

  async function refresh(): Promise<void> {
    if (!target.value) {
      return;
    }
    await store.refresh(target.value);
  }

  async function select(model: string, reasoningEffort?: string): Promise<void> {
    if (!target.value) {
      return;
    }
    await store.select(target.value, model, reasoningEffort);
  }

  async function selectReasoningEffort(reasoningEffort: string): Promise<void> {
    const currentModel = catalog.value?.currentModel;
    if (!currentModel) {
      return;
    }
    await select(currentModel, reasoningEffort);
  }

  return { catalog, loading, updating, refresh, select, selectReasoningEffort };
}
