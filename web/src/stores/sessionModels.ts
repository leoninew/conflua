import { defineStore } from "pinia";
import { ref } from "vue";

import { ApiClientError, describeApiError } from "@/services/api";
import { getActiveServerDeviceId } from "@/services/remoteContext";
import { fetchMemberModels, updateMemberModel } from "@/services/roomApi";
import type { SessionModelCatalog } from "@/services/roomApi";
import { useToastsStore } from "@/stores/toasts";

export type SessionModelTarget = {
  roomId: string;
  channelId: string;
  memberId: string;
  sessionId: string;
};

export type SessionModelEntry = {
  catalog?: SessionModelCatalog;
  loading: boolean;
  updating: boolean;
};

export type SessionModelSubscriptionOptions = {
  notifyOnReadError?: boolean;
};

export function sessionModelScopeKey(target: SessionModelTarget): string {
  const activeServerDeviceId = getActiveServerDeviceId();
  return activeServerDeviceId
    ? JSON.stringify([
        activeServerDeviceId,
        target.roomId,
        target.channelId,
        target.memberId,
        target.sessionId,
      ])
    : JSON.stringify([target.roomId, target.channelId, target.memberId, target.sessionId]);
}

function validateCatalog(result: SessionModelCatalog, sessionId: string): SessionModelCatalog {
  if (result.sessionId !== sessionId) {
    throw new ApiClientError("Session binding changed.", "http_error", {
      status: 409,
      code: "session_binding_changed",
    });
  }
  return result;
}

export const useSessionModelsStore = defineStore("sessionModels", () => {
  const toasts = useToastsStore();
  const entries = ref<Record<string, SessionModelEntry>>({});
  const targets = new Map<string, SessionModelTarget>();
  const subscribers = new Map<string, number>();
  const notifySubscribers = new Map<string, number>();
  const generations = new Map<string, number>();
  const readSequences = new Map<string, number>();
  let storeGeneration = 0;

  function ensureEntry(key: string): SessionModelEntry {
    if (!entries.value[key]) {
      entries.value[key] = { catalog: undefined, loading: false, updating: false };
    }
    return entries.value[key];
  }

  function subscribe(
    target: SessionModelTarget,
    options: SessionModelSubscriptionOptions = {},
  ): string {
    const key = sessionModelScopeKey(target);
    const notify = options.notifyOnReadError !== false;
    const prev = subscribers.get(key) ?? 0;
    subscribers.set(key, prev + 1);
    if (notify) {
      notifySubscribers.set(key, (notifySubscribers.get(key) ?? 0) + 1);
    }
    targets.set(key, target);
    const entry = ensureEntry(key);
    if (prev === 0) {
      generations.set(key, (generations.get(key) ?? 0) + 1);
      entry.catalog = undefined;
      entry.loading = false;
      void refresh(target);
    } else if (!entry.catalog && !entry.loading && !entry.updating) {
      void refresh(target);
    }
    return key;
  }

  function unsubscribe(key: string, options: SessionModelSubscriptionOptions = {}): void {
    const notify = options.notifyOnReadError !== false;
    if (notify) {
      const nextNotify = (notifySubscribers.get(key) ?? 1) - 1;
      if (nextNotify <= 0) {
        notifySubscribers.delete(key);
      } else {
        notifySubscribers.set(key, nextNotify);
      }
    }
    const next = (subscribers.get(key) ?? 1) - 1;
    if (next > 0) {
      subscribers.set(key, next);
      return;
    }
    subscribers.delete(key);
    targets.delete(key);
    generations.set(key, (generations.get(key) ?? 0) + 1);
    const entry = entries.value[key];
    if (entry) {
      entry.loading = false;
      if (!entry.updating) {
        entry.catalog = undefined;
      }
    }
  }

  async function refresh(target: SessionModelTarget): Promise<void> {
    const key = sessionModelScopeKey(target);
    if ((subscribers.get(key) ?? 0) <= 0) {
      return;
    }
    const entry = ensureEntry(key);
    if (entry.updating) {
      return;
    }
    const version = generations.get(key) ?? 0;
    const currentStoreGen = storeGeneration;
    const sequence = (readSequences.get(key) ?? 0) + 1;
    readSequences.set(key, sequence);
    entry.loading = true;
    entry.catalog = undefined;
    try {
      const result = await fetchMemberModels(target.roomId, target.memberId, target.channelId);
      if (
        storeGeneration !== currentStoreGen ||
        (subscribers.get(key) ?? 0) <= 0 ||
        (generations.get(key) ?? 0) !== version ||
        readSequences.get(key) !== sequence
      ) {
        return;
      }
      entry.catalog = validateCatalog(result, target.sessionId);
    } catch (caught) {
      if (
        storeGeneration === currentStoreGen &&
        (subscribers.get(key) ?? 0) > 0 &&
        (generations.get(key) ?? 0) === version &&
        readSequences.get(key) === sequence &&
        (notifySubscribers.get(key) ?? 0) > 0
      ) {
        toasts.error(describeApiError(caught, "errors.memberModels"));
      }
    } finally {
      if (
        storeGeneration === currentStoreGen &&
        (generations.get(key) ?? 0) === version &&
        readSequences.get(key) === sequence
      ) {
        entry.loading = false;
      }
    }
  }

  async function select(
    target: SessionModelTarget,
    model: string,
    reasoningEffort?: string,
  ): Promise<void> {
    const key = sessionModelScopeKey(target);
    const entry = entries.value[key];
    if ((subscribers.get(key) ?? 0) <= 0 || !entry || entry.loading || entry.updating) {
      return;
    }
    const option = entry.catalog?.models.find((candidate) => candidate.model === model);
    const isCurrentModel = entry.catalog?.currentModel === model;
    if (!option && !(isCurrentModel && reasoningEffort !== undefined)) {
      return;
    }
    if (reasoningEffort === undefined) {
      if (isCurrentModel) {
        return;
      }
    } else {
      const supported =
        isCurrentModel && entry.catalog?.currentModelReasoningEfforts?.length
          ? entry.catalog.currentModelReasoningEfforts
          : (option?.supportedReasoningEfforts ?? []);
      if (supported.length > 0 && !supported.includes(reasoningEffort)) {
        return;
      }
      if (isCurrentModel && entry.catalog?.currentReasoningEffort === reasoningEffort) {
        return;
      }
    }
    const version = generations.get(key) ?? 0;
    const currentStoreGen = storeGeneration;
    let failed = false;
    entry.updating = true;
    try {
      const result = await updateMemberModel(target.roomId, target.memberId, target.channelId, {
        sessionId: target.sessionId,
        model,
        ...(reasoningEffort !== undefined ? { reasoningEffort } : {}),
      });
      if (
        storeGeneration !== currentStoreGen ||
        (subscribers.get(key) ?? 0) <= 0 ||
        (generations.get(key) ?? 0) !== version
      ) {
        return;
      }
      const confirmed = validateCatalog(result, target.sessionId);
      if (
        confirmed.currentModel !== model ||
        (reasoningEffort !== undefined && confirmed.currentReasoningEffort !== reasoningEffort)
      ) {
        throw new ApiClientError("Unconfirmed model update.", "contract_mismatch");
      }
      entry.catalog = confirmed;
    } catch (caught) {
      if (
        storeGeneration !== currentStoreGen ||
        (subscribers.get(key) ?? 0) <= 0 ||
        (generations.get(key) ?? 0) !== version
      ) {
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
      entry.catalog = undefined;
    } finally {
      if (storeGeneration === currentStoreGen) {
        entry.updating = false;
        if (
          (subscribers.get(key) ?? 0) > 0 &&
          ((generations.get(key) ?? 0) !== version || failed)
        ) {
          await refresh(target);
        } else if ((subscribers.get(key) ?? 0) <= 0) {
          entry.catalog = undefined;
        }
      }
    }
  }

  function refreshChannel(roomId: string, channelId: string): void {
    for (const [key, target] of targets.entries()) {
      if (
        target.roomId === roomId &&
        target.channelId === channelId &&
        (subscribers.get(key) ?? 0) > 0
      ) {
        void refresh(target);
      }
    }
  }

  function invalidateAll(): void {
    for (const key of new Set([...Object.keys(entries.value), ...targets.keys()])) {
      generations.set(key, (generations.get(key) ?? 0) + 1);
      const entry = entries.value[key];
      if (entry && !entry.updating) {
        entry.catalog = undefined;
      }
    }
    for (const [key, target] of targets.entries()) {
      if ((subscribers.get(key) ?? 0) > 0) {
        void refresh(target);
      }
    }
  }

  function reset(): void {
    storeGeneration++;
    entries.value = {};
    targets.clear();
    subscribers.clear();
    notifySubscribers.clear();
    generations.clear();
    readSequences.clear();
  }

  return {
    entries,
    subscribe,
    unsubscribe,
    refresh,
    select,
    refreshChannel,
    invalidateAll,
    reset,
  };
});
