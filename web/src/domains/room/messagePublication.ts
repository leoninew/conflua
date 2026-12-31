import type { MessageDescriptor } from "@/i18n";
import { ApiClientError, describeApiError } from "@/services/api";
import { channelCacheKey, channelResourceKey } from "@/services/cacheKeys";
import { postRoomMessage } from "@/services/roomApi";
import type { CreateMessage, MessageDraft, RoomMessage } from "@/services/roomApi";
import { readJSON, type JSONStorage } from "@/services/storage";

type PendingPublication = CreateMessage & { draftSnapshot?: string };

function newPublicationId(): string {
  if (typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

export function createMessagePublication(
  storage: JSONStorage,
  toasts: Record<"error", (message: MessageDescriptor) => void>,
  finishDraft: (scope: string, sent: MessageDraft, snapshot: string) => void,
) {
  let lastError: MessageDescriptor | null = null;

  function pending(key: string): PendingPublication | undefined {
    return readJSON<PendingPublication | undefined>(storage, key, undefined);
  }

  function confirm(scope: string, key: string, cached: string, attempt: PendingPublication) {
    if (storage.getItem(key) !== cached) {
      return false;
    }
    if (typeof attempt.draftSnapshot === "string") {
      finishDraft(scope, attempt, attempt.draftSnapshot);
    }
    storage.removeItem(key);
    return true;
  }

  async function send(
    roomId: string,
    channelId: string,
    draft: MessageDraft,
    snapshot: string,
    onStart?: (request: CreateMessage) => void,
  ) {
    lastError = null;
    const scope = channelCacheKey(roomId, channelId);
    const key = channelResourceKey(scope, "publication");
    const previous = pending(key);
    const previousBody = { ...previous, publicationId: undefined, draftSnapshot: undefined };
    const request: CreateMessage = {
      ...draft,
      publicationId:
        previous?.publicationId && JSON.stringify(previousBody) === JSON.stringify(draft)
          ? previous.publicationId
          : newPublicationId(),
    };
    const attempt: PendingPublication = { ...request, draftSnapshot: snapshot };
    const cached = JSON.stringify(attempt);
    storage.setItem(key, cached);
    onStart?.(request);
    let message: RoomMessage;
    try {
      message = await postRoomMessage(roomId, request, channelId);
    } catch (caught) {
      const error = describeApiError(caught, "errors.publish");
      lastError = error;
      toasts.error(error);
      if (
        caught instanceof ApiClientError &&
        caught.kind === "http_error" &&
        caught.status !== undefined &&
        caught.status >= 400 &&
        caught.status < 500
      ) {
        if (storage.getItem(key) === cached) {
          storage.removeItem(key);
        }
      }
      return undefined;
    }
    confirm(scope, key, cached, attempt);
    return message;
  }

  return { send, getLastError: () => lastError };
}
