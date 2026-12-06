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

const WS_OPEN = 1;
const RECONNECT_DELAY_MS = 1000;
const FOREGROUND_RECONNECT_IDLE_MS = 3000;
const WATCHDOG_INTERVAL_MS = 3000;
const STALE_CONNECTION_MS = 6000;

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
  let timerDelay: number | undefined;
  let inFlightConnect = false;
  const controller = new AbortController();
  let chain = Promise.resolve();
  let generation = 0;
  let lastServerActivityAt = Date.now();
  let hiddenAt: number | undefined =
    typeof document !== "undefined" && document.visibilityState === "hidden"
      ? Date.now()
      : undefined;

  function onVisibilityChange(): void {
    if (stopped || typeof document === "undefined") {
      return;
    }
    if (document.visibilityState === "hidden") {
      hiddenAt ??= Date.now();
      return;
    }
    if (document.visibilityState === "visible") {
      const hiddenDuration = hiddenAt !== undefined ? Date.now() - hiddenAt : 0;
      hiddenAt = undefined;
      recoverConnection(hiddenDuration);
    }
  }

  function onPageShow(event: PageTransitionEvent): void {
    if (stopped || !event.persisted) {
      return;
    }
    const hiddenDuration = hiddenAt !== undefined ? Date.now() - hiddenAt : 0;
    hiddenAt = undefined;
    recoverConnection(hiddenDuration, true);
  }

  function onOnline(): void {
    if (stopped) {
      return;
    }
    const hiddenDuration = hiddenAt !== undefined ? Date.now() - hiddenAt : 0;
    recoverConnection(hiddenDuration, true);
  }

  if (typeof document !== "undefined" && typeof document.addEventListener === "function") {
    document.addEventListener("visibilitychange", onVisibilityChange);
  }
  if (typeof window !== "undefined" && typeof window.addEventListener === "function") {
    window.addEventListener("pageshow", onPageShow as EventListener);
    window.addEventListener("online", onOnline);
  }

  const watchdog =
    typeof setInterval === "function"
      ? setInterval(() => {
          if (stopped || timer) {
            return;
          }
          if (typeof document !== "undefined" && document.visibilityState === "hidden") {
            return;
          }
          if (
            socket &&
            socket.readyState === WS_OPEN &&
            Date.now() - lastServerActivityAt > STALE_CONNECTION_MS
          ) {
            replaceAndReconnect();
          }
        }, WATCHDOG_INTERVAL_MS)
      : undefined;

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
      timerDelay = undefined;
    }
    if (watchdog !== undefined) {
      clearInterval(watchdog);
    }
    if (typeof document !== "undefined" && typeof document.removeEventListener === "function") {
      document.removeEventListener("visibilitychange", onVisibilityChange);
    }
    if (typeof window !== "undefined" && typeof window.removeEventListener === "function") {
      window.removeEventListener("pageshow", onPageShow as EventListener);
      window.removeEventListener("online", onOnline);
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

  function scheduleReconnect(delayMs: number): void {
    if (stopped) {
      return;
    }
    if (delayMs === 0) {
      if (timer && timerDelay === 0) {
        return;
      }
      if (timer) {
        clearTimeout(timer);
        timer = undefined;
      }
      status?.("reconnecting");
      timerDelay = 0;
      timer = setTimeout(() => {
        timer = undefined;
        timerDelay = undefined;
        void connect(true);
      }, 0);
      return;
    }
    if (timer) {
      return;
    }
    status?.("reconnecting");
    timerDelay = delayMs;
    timer = setTimeout(() => {
      timer = undefined;
      timerDelay = undefined;
      void connect(true);
    }, delayMs);
  }

  function reconnect(): void {
    scheduleReconnect(RECONNECT_DELAY_MS);
  }

  function replaceAndReconnect(): void {
    if (stopped) {
      return;
    }
    generation++;
    const stale = socket;
    socket = undefined;
    stale?.close();
    scheduleReconnect(0);
  }

  function recoverConnection(hiddenDuration = 0, force = false): void {
    if (stopped) {
      return;
    }
    if (timer) {
      scheduleReconnect(0);
      return;
    }
    if (inFlightConnect && !socket) {
      return;
    }
    if (!socket || socket.readyState !== WS_OPEN) {
      replaceAndReconnect();
      return;
    }
    if (
      force ||
      hiddenDuration >= FOREGROUND_RECONNECT_IDLE_MS ||
      Date.now() - lastServerActivityAt > FOREGROUND_RECONNECT_IDLE_MS
    ) {
      replaceAndReconnect();
    }
  }

  async function connect(recover = false): Promise<void> {
    const currentGeneration = ++generation;
    inFlightConnect = true;
    try {
      if (recover) {
        await chain;
        if (stopped || currentGeneration !== generation) {
          return;
        }
        let page: RoomEventPage;
        do {
          page = await fetchRoomEvents(roomId, afterEventId, controller.signal, channelId);
          if (stopped || currentGeneration !== generation) {
            return;
          }
          await consume(page);
        } while (
          !stopped &&
          currentGeneration === generation &&
          page.hasMore &&
          !page.resyncRequired
        );
      }
      if (stopped || currentGeneration !== generation) {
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
        if (stopped || currentGeneration !== generation) {
          return;
        }
        lastServerActivityAt = Date.now();
        status?.("connected");
      };
      active.onmessage = (event: MessageEvent<string>) => {
        if (stopped || currentGeneration !== generation) {
          return;
        }
        lastServerActivityAt = Date.now();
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
            if (stopped || currentGeneration !== generation) {
              return;
            }
            generation++;
            if (socket === active) {
              socket = undefined;
            }
            active.close();
            reconnect();
          });
      };
      active.onclose = (event: CloseEvent) => {
        if (stopped || currentGeneration !== generation) {
          return;
        }
        if (socket === active) {
          socket = undefined;
        }
        const revoked = revocationCodeFromClose(event);
        if (revoked) {
          stop();
          notifyRemoteRevoked(revoked, remoteTarget);
          return;
        }
        reconnect();
      };
      active.onerror = () => {
        if (stopped || currentGeneration !== generation) {
          return;
        }
        active.close();
      };
    } catch (caught) {
      if (stopped || currentGeneration !== generation) {
        return;
      }
      if (isRemoteRevocationError(caught)) {
        stop();
        notifyRemoteRevoked(caught.code, remoteTarget);
        return;
      }
      reconnect();
    } finally {
      if (currentGeneration === generation) {
        inFlightConnect = false;
      }
    }
  }

  status?.("connecting");
  void connect();
  return stop;
}
