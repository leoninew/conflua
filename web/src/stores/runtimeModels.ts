import { defineStore } from "pinia";
import { ref } from "vue";

import { activePeerId, getActiveServerDeviceId } from "@/services/remoteContext";
import { fetchSessionModels } from "@/services/roomApi";
import type { AgentRuntime, SessionModelOption } from "@/services/roomApi";

export const RUNTIME_MODEL_CACHE_TTL_MS = 300_000;

export type RuntimeModelScopeOptions = {
  local?: boolean;
};

export type RuntimeModelLoadOptions = RuntimeModelScopeOptions & {
  force?: boolean;
};

export type RuntimeModelEntry = {
  models?: SessionModelOption[];
  loadedAt?: number;
  loading: boolean;
  error: unknown | null;
};

type InFlightRequest = {
  id: number;
  controller: AbortController;
  promise: Promise<SessionModelOption[]>;
};

export function runtimeModelTargetScope(local = false): string {
  if (activePeerId.value && !local) {
    return `peer:${activePeerId.value}`;
  }
  const deviceId = getActiveServerDeviceId();
  return deviceId ? `device:${deviceId}` : "local";
}

export function runtimeModelCacheKey(
  runtime: AgentRuntime,
  options?: RuntimeModelScopeOptions,
): string {
  return `${runtimeModelTargetScope(Boolean(options?.local))}\0${runtime}`;
}

export function filterAllowedSessionModels(
  options: readonly SessionModelOption[],
  allowed: readonly string[],
): SessionModelOption[] {
  if (!allowed.length) {
    return [...options];
  }
  const byModel = new Map(options.map((option) => [option.model, option]));
  const filtered: SessionModelOption[] = [];
  for (const model of allowed) {
    const matched = byModel.get(model);
    if (matched) {
      filtered.push(matched);
    }
  }
  return filtered;
}

export const useRuntimeModelsStore = defineStore("runtimeModels", () => {
  const entries = ref<Record<string, RuntimeModelEntry>>({});
  const inFlight = new Map<string, InFlightRequest>();
  let requestSeq = 0;
  let storeGeneration = 0;

  function ensureEntry(key: string): RuntimeModelEntry {
    if (!entries.value[key]) {
      entries.value[key] = { models: undefined, loadedAt: undefined, loading: false, error: null };
    }
    return entries.value[key];
  }

  function getCached(
    runtime: AgentRuntime,
    options?: RuntimeModelScopeOptions & { now?: number },
  ): SessionModelOption[] | undefined {
    const key = runtimeModelCacheKey(runtime, options);
    const entry = entries.value[key];
    if (!entry || entry.models === undefined || entry.loadedAt === undefined) {
      return undefined;
    }
    const now = options?.now ?? Date.now();
    if (now - entry.loadedAt >= RUNTIME_MODEL_CACHE_TTL_MS) {
      return undefined;
    }
    return entry.models;
  }

  function load(
    runtime: AgentRuntime,
    options?: RuntimeModelLoadOptions,
  ): Promise<SessionModelOption[]> {
    const local = Boolean(options?.local);
    const force = Boolean(options?.force);
    const key = runtimeModelCacheKey(runtime, { local });

    if (!force) {
      const cached = getCached(runtime, { local });
      if (cached !== undefined) {
        return Promise.resolve(cached);
      }
      const pending = inFlight.get(key);
      if (pending) {
        return pending.promise;
      }
    } else {
      const pending = inFlight.get(key);
      if (pending) {
        inFlight.delete(key);
        pending.controller.abort();
      }
    }

    const controller = new AbortController();
    const id = ++requestSeq;
    const generation = storeGeneration;
    const entry = ensureEntry(key);
    entry.loading = true;
    entry.error = null;

    const promise = (async () => {
      try {
        const loaded = await fetchSessionModels(controller.signal, runtime, {
          all: true,
          ...(local ? { local: true } : {}),
        });
        if (storeGeneration === generation && inFlight.get(key)?.id === id) {
          entries.value[key] = {
            models: loaded,
            loadedAt: Date.now(),
            loading: false,
            error: null,
          };
        }
        return loaded;
      } catch (caught) {
        if (storeGeneration === generation && inFlight.get(key)?.id === id) {
          const current = ensureEntry(key);
          current.loading = false;
          current.error = caught;
        }
        throw caught;
      } finally {
        if (inFlight.get(key)?.id === id) {
          inFlight.delete(key);
        }
      }
    })();

    inFlight.set(key, { id, controller, promise });
    return promise;
  }

  function invalidate(runtime: AgentRuntime, options?: RuntimeModelScopeOptions): void {
    const key = runtimeModelCacheKey(runtime, options);
    const pending = inFlight.get(key);
    if (pending) {
      inFlight.delete(key);
      pending.controller.abort();
    }
    delete entries.value[key];
  }

  function reset(): void {
    storeGeneration++;
    for (const pending of inFlight.values()) {
      pending.controller.abort();
    }
    inFlight.clear();
    entries.value = {};
  }

  return {
    entries,
    getCached,
    load,
    invalidate,
    reset,
  };
});
