import { ref, type Ref } from "vue";

import { createNewSessionSelectionStorage } from "@/domains/room/useSessionModels";
import type { MessageDescriptor } from "@/i18n";
import { describeApiError } from "@/services/api";
import { fetchRoomSessions, type AgentRuntime, type SessionCandidate } from "@/services/roomApi";

export type SessionCandidateLoaderOptions = {
  active: Ref<boolean>;
  currentRoomId: Ref<string | undefined>;
  currentChannelId: Ref<string | undefined>;
};

export function useSessionCandidateLoader(options: SessionCandidateLoaderOptions) {
  const { active, currentRoomId, currentChannelId } = options;

  const sessions = ref<SessionCandidate[]>([]);
  const sessionsLoading = ref(false);
  const sessionsError = ref<MessageDescriptor | null>(null);
  let sessionsVersion = 0;
  let sessionsController: AbortController | undefined;

  const newSessionStorage = createNewSessionSelectionStorage();
  const setupRuntime = ref<AgentRuntime>(newSessionStorage.load().runtime ?? "codex");

  function resetSetupRuntime(): AgentRuntime {
    const initialRuntime = newSessionStorage.load().runtime ?? "codex";
    setupRuntime.value = initialRuntime;
    return initialRuntime;
  }

  function invalidateSessions(): void {
    sessionsVersion++;
  }

  function abortSessionReads(): void {
    sessionsVersion++;
    sessionsController?.abort();
    sessionsLoading.value = false;
  }

  function resetSessions(): void {
    sessionsVersion++;
    sessionsController?.abort();
    sessions.value = [];
    sessionsLoading.value = false;
    sessionsError.value = null;
  }

  async function loadSessions(runtime: AgentRuntime = setupRuntime.value): Promise<void> {
    if (!currentRoomId.value || !currentChannelId.value || !active.value) {
      return;
    }
    setupRuntime.value = runtime;
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const version = ++sessionsVersion;
    sessionsController?.abort();
    sessionsController = new AbortController();
    sessionsLoading.value = true;
    sessionsError.value = null;
    try {
      const result = await fetchRoomSessions(roomId, sessionsController.signal, channelId, runtime);
      if (version === sessionsVersion) {
        sessions.value = result;
      }
    } catch (caught) {
      if (version === sessionsVersion) {
        sessions.value = [];
        sessionsError.value = describeApiError(caught, "errors.sessionLoad");
      }
    } finally {
      if (version === sessionsVersion) {
        sessionsLoading.value = false;
      }
    }
  }

  return {
    sessions,
    sessionsLoading,
    sessionsError,
    setupRuntime,
    resetSetupRuntime,
    invalidateSessions,
    abortSessionReads,
    resetSessions,
    loadSessions,
  };
}
