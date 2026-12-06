import { fetchRoomEvents } from "@/services/roomApi";
import type { RoomEventPage } from "@/services/roomApi";
import { roomResourcePath } from "@/domains/channel/channelRoutes";
import {
  appendRemoteInstanceQuery,
  getActiveInstanceId,
  getRemoteSessionGeneration,
  isRemoteRevocationError,
  notifyRemoteRevoked,
  onRemoteInstanceChange,
  onRemoteRevoked,
  type RemoteRevocationCode,
  type RemoteRevocationTarget,
} from "@/services/remoteContext";

export type SyncState = "connecting" | "connected" | "reconnecting";

function revocationCodeFromClose(event?: CloseEvent): RemoteRevocationCode | undefined {
  if (!event) {
    return undefined;
  }
  if (event.reason === "grant_revoked" || event.reason === "grant_missing") {
    return event.reason;
  }
  if (event.code === 4401) {
    return "grant_revoked";
  }
  return undefined;
}

export function subscribeRoomEvents(
  roomId: string,
  afterEventId: number,
  apply: (page: RoomEventPage) => Promise<void>,
  status: ((state: SyncState) => void) | undefined,
  channelId: string,
): () => void {
  const remoteTarget: RemoteRevocationTarget = {
    instanceId: getActiveInstanceId(),
    generation: getRemoteSessionGeneration(),
  };
  let stopped = false;
  let socket: WebSocket | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const controller = new AbortController();
  let chain = Promise.resolve();
  let generation = 0;

  function stop(): void {
    if (stopped) {
      return;
    }
    stopped = true;
    generation++;
    controller.abort();
    if (timer) {
      clearTimeout(timer);
      timer = undefined;
    }
    unsubscribeRevoked();
    unsubscribeInstanceChange();
    socket?.close();
    socket = undefined;
  }

  const unsubscribeRevoked = onRemoteRevoked(() => {
    stop();
  });
  const unsubscribeInstanceChange = onRemoteInstanceChange(() => {
    stop();
  });

  async function consume(page: RoomEventPage): Promise<void> {
    if (stopped || (!page.resyncRequired && page.nextEventId <= afterEventId)) {
      return;
    }
    await apply(page);
    if (!stopped) {
      afterEventId = page.nextEventId;
    }
  }

  function reconnect(): void {
    if (stopped || timer) {
      return;
    }
    status?.("reconnecting");
    timer = setTimeout(() => {
      timer = undefined;
      void connect(true);
    }, 1000);
  }

  async function connect(recover = false): Promise<void> {
    const currentGeneration = ++generation;
    try {
      if (recover) {
        await chain;
        if (stopped) {
          return;
        }
        let page: RoomEventPage;
        do {
          page = await fetchRoomEvents(roomId, afterEventId, controller.signal, channelId);
          await consume(page);
        } while (!stopped && page.hasMore && !page.resyncRequired);
      }
      if (stopped) {
        return;
      }
      const url = new URL(
        roomResourcePath(roomId, channelId, "/event/stream"),
        window.location.href,
      );
      url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
      url.searchParams.set("after_event_id", String(afterEventId));
      appendRemoteInstanceQuery(url);
      const active = new WebSocket(url);
      socket = active;
      active.onopen = () => {
        if (!stopped) {
          status?.("connected");
        }
      };
      active.onmessage = (event: MessageEvent<string>) => {
        chain = chain
          .then(async () => {
            if (stopped || currentGeneration !== generation) {
              return;
            }
            const parsed = JSON.parse(event.data) as RoomEventPage & { code?: unknown };
            if (parsed.code === "grant_revoked" || parsed.code === "grant_missing") {
              stop();
              notifyRemoteRevoked(parsed.code, remoteTarget);
              return;
            }
            await consume(parsed);
          })
          .catch(() => {
            if (stopped) {
              return;
            }
            if (currentGeneration === generation) {
              generation++;
            }
            active.close();
            reconnect();
          });
      };
      active.onclose = (event: CloseEvent) => {
        const revoked = revocationCodeFromClose(event);
        if (revoked) {
          stop();
          notifyRemoteRevoked(revoked, remoteTarget);
          return;
        }
        reconnect();
      };
      active.onerror = () => active.close();
    } catch (caught) {
      if (isRemoteRevocationError(caught)) {
        stop();
        notifyRemoteRevoked(caught.code, remoteTarget);
        return;
      }
      reconnect();
    }
  }

  status?.("connecting");
  void connect();
  return stop;
}
