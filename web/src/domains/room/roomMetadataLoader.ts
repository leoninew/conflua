import { snapshotScope } from "@/domains/channel/channelRoutes";
import type { RoomMetadata } from "@/services/roomApi";

export type MetadataFetch = (
  roomId: string,
  signal: AbortSignal | undefined,
  channelId: string,
) => Promise<RoomMetadata>;

export type MetadataMutationToken = {
  scope: string;
  seq: number;
};

type PendingMetadataEntry = {
  scope: string;
  seq: number;
  fromRoomEvent: boolean;
  promise: Promise<RoomMetadata>;
};

type CompletedRoomMetadata = {
  seq: number;
  metadata: RoomMetadata;
};

function raceWithAbort<T>(promise: Promise<T>, signal?: AbortSignal): Promise<T> {
  if (!signal) {
    return promise;
  }
  if (signal.aborted) {
    return Promise.reject(new DOMException("Aborted", "AbortError"));
  }
  return new Promise<T>((resolve, reject) => {
    const onAbort = () => {
      reject(new DOMException("Aborted", "AbortError"));
    };
    signal.addEventListener("abort", onAbort, { once: true });
    promise.then(
      (value) => {
        signal.removeEventListener("abort", onAbort);
        resolve(value);
      },
      (error: unknown) => {
        signal.removeEventListener("abort", onAbort);
        reject(error);
      },
    );
  });
}

export function createRoomMetadataLoader(fetchMetadata: MetadataFetch) {
  let nextSeq = 0;
  const pendingByScope = new Map<string, PendingMetadataEntry>();
  const completedRoomByScope = new Map<string, CompletedRoomMetadata>();

  function beginMutation(roomId: string, channelId: string): MetadataMutationToken {
    const scope = snapshotScope(roomId, channelId);
    const seq = ++nextSeq;
    pendingByScope.delete(scope);
    completedRoomByScope.delete(scope);
    return { scope, seq };
  }

  function load(
    roomId: string,
    channelId: string,
    options?: {
      signal?: AbortSignal;
      forceNew?: boolean;
      fromRoomEvent?: boolean;
    },
  ): Promise<RoomMetadata> {
    const scope = snapshotScope(roomId, channelId);
    if (options?.signal?.aborted) {
      return Promise.reject(new DOMException("Aborted", "AbortError"));
    }
    if (options?.forceNew) {
      pendingByScope.delete(scope);
    }
    const existing = pendingByScope.get(scope);
    if (existing) {
      if (options?.fromRoomEvent) {
        existing.fromRoomEvent = true;
      }
      return raceWithAbort(existing.promise, options?.signal);
    }

    const seq = ++nextSeq;
    const entry: PendingMetadataEntry = {
      scope,
      seq,
      fromRoomEvent: Boolean(options?.fromRoomEvent),
      promise: fetchMetadata(roomId, undefined, channelId)
        .then((metadata) => {
          if (entry.fromRoomEvent) {
            const previous = completedRoomByScope.get(scope);
            if (!previous || entry.seq > previous.seq) {
              completedRoomByScope.set(scope, { seq: entry.seq, metadata });
            }
          }
          return metadata;
        })
        .finally(() => {
          if (pendingByScope.get(scope) === entry) {
            pendingByScope.delete(scope);
          }
        }),
    };
    pendingByScope.set(scope, entry);
    return raceWithAbort(entry.promise, options?.signal);
  }

  async function loadPostMutation(
    roomId: string,
    channelId: string,
    mutation: MetadataMutationToken,
  ): Promise<RoomMetadata> {
    const scope = snapshotScope(roomId, channelId);
    const completed = completedRoomByScope.get(scope);
    if (completed && completed.seq >= mutation.seq) {
      return completed.metadata;
    }
    const existing = pendingByScope.get(scope);
    if (existing && existing.fromRoomEvent && existing.seq >= mutation.seq) {
      return existing.promise;
    }
    return load(roomId, channelId, { forceNew: true });
  }

  return {
    beginMutation,
    load,
    loadPostMutation,
  };
}
