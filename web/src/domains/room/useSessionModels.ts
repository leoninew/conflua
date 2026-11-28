import { computed, onScopeDispose, ref, watch } from "vue";

import { ApiClientError, describeApiError } from "@/services/api";
import { appCacheKey } from "@/services/cacheKeys";
import { fetchMemberModels, updateMemberModel } from "@/services/roomApi";
import type {
  AgentRuntime,
  Member,
  SessionModelCatalog,
  SessionModelOption,
} from "@/services/roomApi";
import { browserStorage, readJSON, writeJSON } from "@/services/storage";
import type { JSONStorage } from "@/services/storage";
import { useToastsStore } from "@/stores/toasts";

export function modelTarget(members: Member[], selectedIds: string[]): Member | undefined {
  if (selectedIds.length !== 1) {
    return undefined;
  }
  return members.find(
    (member) =>
      member.id === selectedIds[0] &&
      member.kind === "agent" &&
      !member.deletedAt &&
      Boolean(member.sessionId) &&
      (member.presence === "available" || member.presence === "busy"),
  );
}

export const MODEL_PREVIEW_LIMIT = 2;

export function modelPreview(models: SessionModelCatalog["models"] | undefined) {
  return models?.slice(0, MODEL_PREVIEW_LIMIT) ?? [];
}

export function selectionIsInMore(catalog: SessionModelCatalog | undefined): boolean {
  return Boolean(
    catalog?.models
      .slice(MODEL_PREVIEW_LIMIT)
      .some((option) => option.model === catalog.currentModel),
  );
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
  const key = appCacheKey("member-model-filter");
  return {
    load(): string {
      if (!storage) {
        return "";
      }
      try {
        const saved = readJSON<unknown>(storage, key, "");
        return typeof saved === "string" ? saved : "";
      } catch {
        return "";
      }
    },
    save(query: string): void {
      if (!storage) {
        return;
      }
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

function isAgentRuntime(value: unknown): value is AgentRuntime {
  return value === "codex" || value === "antigravity";
}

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
    for (const candidate of ["codex", "antigravity"] as const) {
      const choice = normalizeChoice(rawRuntimes[candidate]);
      if (choice) {
        runtimes[candidate] = choice;
      }
    }
  }
  return {
    ...(runtime ? { runtime } : {}),
    ...(Object.keys(runtimes).length ? { runtimes } : {}),
  };
}

export function createNewSessionSelectionStorage(storage: JSONStorage | null = browserStorage()) {
  const key = appCacheKey("member-new-session");
  return {
    load(): CachedNewSessionSelection {
      if (!storage) {
        return {};
      }
      try {
        return normalizeSelection(readJSON<unknown>(storage, key, null));
      } catch {
        return {};
      }
    },
    save(selection: CachedNewSessionSelection): void {
      if (!storage) {
        return;
      }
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
  const current = catalog.models.find((option) => option.model === catalog.currentModel);
  return current?.supportedReasoningEfforts ?? [];
}

export function useSessionModels(
  roomId: () => string,
  channelId: () => string,
  member: () => Member | undefined,
) {
  const toasts = useToastsStore();
  const catalog = ref<SessionModelCatalog>();
  const loading = ref(false);
  const pending = ref(new Set<string>());
  const scope = computed(() => {
    const target = member();
    return target?.sessionId
      ? JSON.stringify([roomId(), channelId(), target.id, target.sessionId])
      : undefined;
  });
  const updating = computed(() => Boolean(scope.value && pending.value.has(scope.value)));
  let generation = 0;
  let readSequence = 0;
  let disposed = false;

  function validate(result: SessionModelCatalog, sessionId: string): SessionModelCatalog {
    if (result.sessionId !== sessionId) {
      throw new ApiClientError("Session binding changed.", "http_error", {
        status: 409,
        code: "session_binding_changed",
      });
    }
    return result;
  }

  async function refresh(): Promise<void> {
    const target = member();
    if (disposed || !scope.value || !target?.sessionId || updating.value) {
      return;
    }
    const version = generation;
    const sequence = ++readSequence;
    const sessionId = target.sessionId;
    loading.value = true;
    catalog.value = undefined;
    try {
      const result = await fetchMemberModels(roomId(), target.id, channelId());
      if (version !== generation || sequence !== readSequence) {
        return;
      }
      catalog.value = validate(result, sessionId);
    } catch (caught) {
      if (version === generation && sequence === readSequence) {
        toasts.error(describeApiError(caught, "errors.memberModels"));
      }
    } finally {
      if (version === generation && sequence === readSequence) {
        loading.value = false;
      }
    }
  }

  async function select(model: string, reasoningEffort?: string): Promise<void> {
    const target = member();
    const key = scope.value;
    const option = catalog.value?.models.find((candidate) => candidate.model === model);
    if (disposed || !key || !target?.sessionId || loading.value || updating.value || !option) {
      return;
    }
    if (reasoningEffort === undefined) {
      if (catalog.value?.currentModel === model) {
        return;
      }
    } else {
      const supported = option.supportedReasoningEfforts ?? [];
      if (supported.length > 0 && !supported.includes(reasoningEffort)) {
        return;
      }
      if (
        catalog.value?.currentModel === model &&
        catalog.value?.currentReasoningEffort === reasoningEffort
      ) {
        return;
      }
    }
    const version = generation;
    const sessionId = target.sessionId;
    let failed = false;
    pending.value.add(key);
    try {
      const result = await updateMemberModel(roomId(), target.id, channelId(), {
        sessionId,
        model,
        ...(reasoningEffort !== undefined ? { reasoningEffort } : {}),
      });
      if (version !== generation) {
        return;
      }
      const confirmed = validate(result, sessionId);
      if (
        confirmed.currentModel !== model ||
        (reasoningEffort !== undefined && confirmed.currentReasoningEffort !== reasoningEffort)
      ) {
        throw new ApiClientError("Unconfirmed model update.", "contract_mismatch");
      }
      catalog.value = confirmed;
    } catch (caught) {
      if (version !== generation) {
        return;
      }
      const rejected =
        caught instanceof ApiClientError &&
        caught.kind === "http_error" &&
        caught.status !== undefined &&
        caught.status < 500;
      toasts.error(
        describeApiError(
          caught,
          rejected ? "errors.memberModelRejected" : "errors.session_model_update_unknown",
        ),
      );
      failed = true;
      catalog.value = undefined;
    } finally {
      pending.value.delete(key);
      if (scope.value === key && (version !== generation || failed)) {
        await refresh();
      }
    }
  }

  async function selectReasoningEffort(reasoningEffort: string): Promise<void> {
    const currentModel = catalog.value?.currentModel;
    if (!currentModel) {
      return;
    }
    await select(currentModel, reasoningEffort);
  }

  watch(
    scope,
    () => {
      generation++;
      readSequence++;
      catalog.value = undefined;
      loading.value = false;
      void refresh();
    },
    { immediate: true, flush: "sync" },
  );
  onScopeDispose(() => {
    disposed = true;
    generation++;
  });

  return { catalog, loading, updating, refresh, select, selectReasoningEffort };
}
