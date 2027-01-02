import { isDirectStreamEvent, type DirectStreamEvent } from "@/services/directChatApi";
import { fetchRoomEvents } from "@/services/roomApi";
import type { RoomEventPage } from "@/services/roomApi";
import { roomResourcePath } from "@/domains/channel/channelRoutes";
import {
  resolveTargetWsUrl,
  captureRemoteTarget,
  isRemoteRevocationError,
  notifyRemoteRevoked,
  onRemoteInstanceChange,
  onRemoteRevoked,
  type RemoteRevocationCode,
} from "@/services/remoteContext";

export type SyncState = "connecting" | "connected" | "reconnecting";

export type MemberActivityProgressEvent = {
  type: "member_activity_progress";
  channelId: string;
  sessionId: string;
  turnId: string;
  stepCount: number;
  startedAt?: string | null;
  isRunning: boolean;
};

export function isMemberActivityProgressEvent(
  value: unknown,
): value is MemberActivityProgressEvent {
  if (!value || typeof value !== "object") {
    return false;
  }
  const candidate = value as Record<string, unknown>;
  return (
    candidate.type === "member_activity_progress" &&
    typeof candidate.channelId === "string" &&
    typeof candidate.sessionId === "string" &&
    typeof candidate.turnId === "string" &&
    typeof candidate.stepCount === "number" &&
    typeof candidate.isRunning === "boolean"
  );
}

const WS_OPEN = 1;
const INITIAL_RECONNECT_DELAY_MS = 1000;
const MAX_RECONNECT_DELAY_MS = 30000;
const HIDDEN_MIN_RECONNECT_DELAY_MS = 15000;
const FOREGROUND_RECONNECT_IDLE_MS = 15000;
const WATCHDOG_INTERVAL_MS = 3000;
const STALE_CONNECTION_MS = 15000;

function isNavigatorOnline(): boolean {
  return typeof navigator === "undefined" || navigator.onLine !== false;
}

function isDocumentHidden(): boolean {
  return typeof document !== "undefined" && document.visibilityState === "hidden";
}

function mergeEventPages(pages: readonly RoomEventPage[]): RoomEventPage {
  if (pages.length === 1) {
    return pages[0]!;
  }
  const events: RoomEventPage["events"] = [];
  let nextEventId = pages[0]!.nextEventId;
  let resyncRequired = false;
  for (const page of pages) {
    if (page.resyncRequired) {
      resyncRequired = true;
    }
    if (page.nextEventId > nextEventId) {
      nextEventId = page.nextEventId;
    }
    if (page.events.length) {
      events.push(...page.events);
    }
  }
  return {
    events,
    nextEventId,
    hasMore: pages[pages.length - 1]!.hasMore,
    resyncRequired,
  };
}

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
  onDirectEvent?: (event: DirectStreamEvent) => void,
  onMemberActivityProgress?: (event: MemberActivityProgressEvent) => void,
): () => void {
  const remoteTarget = captureRemoteTarget();
  let stopped = false;
  let socket: WebSocket | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let timerDelay: number | undefined;
  let reconnectAttempt = 0;
  let pausedOffline = false;
  let inFlightConnect = false;
  const controller = new AbortController();
  let chain = Promise.resolve();
  let pendingFrames: RoomEventPage[] = [];
  let drainingFrames = false;
  let generation = 0;
  let lastServerActivityAt = Date.now();
  let hiddenAt: number | undefined = isDocumentHidden() ? Date.now() : undefined;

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
      if (!isNavigatorOnline()) {
        return;
      }
      if (timer || pausedOffline) {
        reconnectAttempt = 0;
      }
      recoverConnection(hiddenDuration);
    }
  }

  function onPageShow(event: PageTransitionEvent): void {
    if (stopped || !event.persisted) {
      return;
    }
    const hiddenDuration = hiddenAt !== undefined ? Date.now() - hiddenAt : 0;
    hiddenAt = undefined;
    if (!isNavigatorOnline()) {
      return;
    }
    reconnectAttempt = 0;
    recoverConnection(hiddenDuration, true);
  }

  function onOnline(): void {
    if (stopped) {
      return;
    }
    pausedOffline = false;
    reconnectAttempt = 0;
    const hiddenDuration = hiddenAt !== undefined ? Date.now() - hiddenAt : 0;
    recoverConnection(hiddenDuration, true);
  }

  function onOffline(): void {
    if (stopped) {
      return;
    }
    pausedOffline = true;
    if (timer) {
      clearTimeout(timer);
      timer = undefined;
      timerDelay = undefined;
    }
  }

  if (typeof document !== "undefined" && typeof document.addEventListener === "function") {
    document.addEventListener("visibilitychange", onVisibilityChange);
  }
  if (typeof window !== "undefined" && typeof window.addEventListener === "function") {
    window.addEventListener("pageshow", onPageShow as EventListener);
    window.addEventListener("online", onOnline);
    window.addEventListener("offline", onOffline);
  }

  const watchdog =
    typeof setInterval === "function"
      ? setInterval(() => {
          if (stopped || timer || pausedOffline || !isNavigatorOnline()) {
            return;
          }
          if (isDocumentHidden()) {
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
    pendingFrames = [];
    drainingFrames = false;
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
      window.removeEventListener("offline", onOffline);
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

  function nextBackoffDelayMs(): number {
    const base = Math.min(
      MAX_RECONNECT_DELAY_MS,
      INITIAL_RECONNECT_DELAY_MS * 2 ** reconnectAttempt,
    );
    reconnectAttempt = Math.min(reconnectAttempt + 1, 10);
    // Apply bounded jitter in [0.8, 1.0] to spread reconnect storms without exceeding each backoff step.
    const jittered = Math.round(base * (0.8 + Math.random() * 0.2));
    return isDocumentHidden() ? Math.max(HIDDEN_MIN_RECONNECT_DELAY_MS, jittered) : jittered;
  }

  function scheduleReconnect(delayMs: number): void {
    if (stopped) {
      return;
    }
    if (!isNavigatorOnline()) {
      pausedOffline = true;
      if (timer) {
        clearTimeout(timer);
        timer = undefined;
        timerDelay = undefined;
      }
      status?.("reconnecting");
      return;
    }
    pausedOffline = false;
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
    if (!isNavigatorOnline()) {
      pausedOffline = true;
      if (timer) {
        clearTimeout(timer);
        timer = undefined;
        timerDelay = undefined;
      }
      status?.("reconnecting");
      return;
    }
    scheduleReconnect(nextBackoffDelayMs());
  }

  function replaceAndReconnect(): void {
    if (stopped) {
      return;
    }
    generation++;
    pendingFrames = [];
    drainingFrames = false;
    const stale = socket;
    socket = undefined;
    stale?.close();
    scheduleReconnect(0);
  }

  function recoverConnection(hiddenDuration = 0, force = false): void {
    if (stopped || !isNavigatorOnline()) {
      return;
    }
    if (timer || pausedOffline) {
      pausedOffline = false;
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
    if (stopped) {
      return;
    }
    if (!isNavigatorOnline()) {
      pausedOffline = true;
      status?.("reconnecting");
      return;
    }
    const currentGeneration = ++generation;
    pendingFrames = [];
    drainingFrames = false;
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
      const active = new WebSocket(resolveTargetWsUrl(url));
      socket = active;
      lastServerActivityAt = Date.now();
      active.onopen = () => {
        if (stopped || currentGeneration !== generation) {
          return;
        }
        reconnectAttempt = 0;
        pausedOffline = false;
        lastServerActivityAt = Date.now();
        status?.("connected");
      };
      active.onmessage = (event: MessageEvent<string>) => {
        if (stopped || currentGeneration !== generation) {
          return;
        }
        lastServerActivityAt = Date.now();
        let parsed: RoomEventPage & { code?: unknown };
        try {
          parsed = JSON.parse(event.data) as RoomEventPage & { code?: unknown };
        } catch {
          generation++;
          pendingFrames = [];
          drainingFrames = false;
          if (socket === active) {
            socket = undefined;
          }
          active.close();
          reconnect();
          return;
        }
        if (parsed.code === "grant_revoked" || parsed.code === "grant_missing") {
          stop();
          notifyRemoteRevoked(parsed.code, remoteTarget);
          return;
        }
        if (isDirectStreamEvent(parsed)) {
          onDirectEvent?.(parsed);
          return;
        }
        if (isMemberActivityProgressEvent(parsed)) {
          onMemberActivityProgress?.(parsed);
          return;
        }
        pendingFrames.push(parsed);
        if (drainingFrames) {
          return;
        }
        drainingFrames = true;
        chain = chain
          .then(async () => {
            while (pendingFrames.length > 0 && !stopped && currentGeneration === generation) {
              const batch = pendingFrames;
              pendingFrames = [];
              await consume(mergeEventPages(batch));
            }
          })
          .catch(() => {
            if (stopped || currentGeneration !== generation) {
              return;
            }
            generation++;
            pendingFrames = [];
            if (socket === active) {
              socket = undefined;
            }
            active.close();
            reconnect();
          })
          .finally(() => {
            if (currentGeneration === generation) {
              drainingFrames = false;
            }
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
