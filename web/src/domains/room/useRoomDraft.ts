import { onScopeDispose, ref, watch } from "vue";

import type { ComposerDraft } from "@/domains/room/composerMemberMention";
import type { MessageDraft } from "@/services/roomApi";
import { createMessageDraftStorage } from "@/stores/messageDrafts";

const DRAFT_PERSIST_DEBOUNCE_MS = 300;

export function draftSnapshot(draft: ComposerDraft): string {
  return JSON.stringify([
    draft.content,
    draft.mentionedMemberIds,
    draft.mentionedGroupIds ?? [],
    draft.replyToMessageId ?? null,
    draft.capabilities?.map(({ type, id, name }) => [type, id, name]) ?? [],
    draft.memberMentions?.map(({ id, name, start, end }) => [id, name, start, end]) ?? [],
  ]);
}

function hasPersistableDraftContent(draft: ComposerDraft): boolean {
  return Boolean(
    draft.content ||
    draft.mentionedMemberIds.length ||
    draft.mentionedGroupIds?.length ||
    draft.capabilities?.length ||
    draft.replyToMessageId,
  );
}

function defaultDraftStorage() {
  if (typeof window !== "undefined" && window.sessionStorage) {
    return createMessageDraftStorage(window.sessionStorage);
  }
  const fallback = new Map<string, string>();
  return createMessageDraftStorage({
    getItem: (key) => fallback.get(key) ?? null,
    setItem: (key, value) => void fallback.set(key, value),
    removeItem: (key) => void fallback.delete(key),
  });
}

export function useRoomDraft(storage = defaultDraftStorage()) {
  const drafts = ref<Record<string, ComposerDraft>>({});
  const currentScope = ref<string>();
  let persistTimer: ReturnType<typeof setTimeout> | undefined;
  let pendingScope: string | undefined;

  function persistScopeNow(scope: string): void {
    const draft = drafts.value[scope];
    if (!draft) {
      return;
    }
    if (hasPersistableDraftContent(draft)) {
      storage.save(scope, draft);
    } else {
      storage.remove(scope);
    }
  }

  function clearPersistTimer(): void {
    if (persistTimer !== undefined) {
      clearTimeout(persistTimer);
      persistTimer = undefined;
    }
  }

  function flush(targetScope?: string): void {
    const scopeToFlush = targetScope ?? pendingScope;
    if (!scopeToFlush) {
      clearPersistTimer();
      return;
    }
    if (pendingScope === scopeToFlush) {
      clearPersistTimer();
      pendingScope = undefined;
      persistScopeNow(scopeToFlush);
    } else if (targetScope) {
      persistScopeNow(targetScope);
    }
  }

  function schedulePersist(scope: string): void {
    if (pendingScope && pendingScope !== scope) {
      flush(pendingScope);
    }
    pendingScope = scope;
    clearPersistTimer();
    persistTimer = setTimeout(() => {
      persistTimer = undefined;
      const scopeToPersist = pendingScope;
      pendingScope = undefined;
      if (scopeToPersist) {
        persistScopeNow(scopeToPersist);
      }
    }, DRAFT_PERSIST_DEBOUNCE_MS);
  }

  function onPageHide(): void {
    flush();
  }

  if (typeof window !== "undefined" && typeof window.addEventListener === "function") {
    window.addEventListener("pagehide", onPageHide);
    window.addEventListener("beforeunload", onPageHide);
  }

  onScopeDispose(() => {
    flush();
    if (typeof window !== "undefined" && typeof window.removeEventListener === "function") {
      window.removeEventListener("pagehide", onPageHide);
      window.removeEventListener("beforeunload", onPageHide);
    }
  });

  watch(
    () => (currentScope.value ? drafts.value[currentScope.value] : undefined),
    (draft) => {
      const scope = currentScope.value;
      if (!scope || !draft) {
        return;
      }
      schedulePersist(scope);
    },
    { deep: true, flush: "sync" },
  );

  function open(scope: string): void {
    flush();
    currentScope.value = undefined;
    const saved = storage.load(scope);
    drafts.value[scope] = saved
      ? {
          content: saved.content,
          mentionedMemberIds: [...saved.mentionedMemberIds],
          ...(saved.mentionedGroupIds?.length
            ? { mentionedGroupIds: [...saved.mentionedGroupIds] }
            : {}),
          ...(saved.capabilities
            ? { capabilities: saved.capabilities.map((reference) => ({ ...reference })) }
            : {}),
          ...(saved.memberMentions?.length
            ? { memberMentions: saved.memberMentions.map((mention) => ({ ...mention })) }
            : {}),
          ...(saved.replyToMessageId ? { replyToMessageId: saved.replyToMessageId } : {}),
        }
      : { content: "", mentionedMemberIds: [] };
    currentScope.value = scope;
  }

  function finish(scope: string, sent: MessageDraft, snapshot: string): boolean {
    if (pendingScope === scope) {
      flush(scope);
    }
    const saved = storage.load(scope);
    const editing = drafts.value[scope];
    if (
      !saved ||
      draftSnapshot(saved) !== snapshot ||
      (editing && draftSnapshot(editing) !== snapshot)
    ) {
      return false;
    }
    const draft: MessageDraft = {
      content: "",
      mentionedMemberIds: [...sent.mentionedMemberIds],
      ...(sent.mentionedGroupIds?.length ? { mentionedGroupIds: [...sent.mentionedGroupIds] } : {}),
    };
    drafts.value[scope] = draft;
    if (pendingScope === scope) {
      clearPersistTimer();
      pendingScope = undefined;
    }
    if (draft.mentionedMemberIds.length || draft.mentionedGroupIds?.length) {
      storage.save(scope, draft);
    } else {
      storage.remove(scope);
    }
    return true;
  }

  function reset(): void {
    clearPersistTimer();
    pendingScope = undefined;
    currentScope.value = undefined;
    drafts.value = {};
  }

  return { drafts, open, finish, flush, reset };
}
