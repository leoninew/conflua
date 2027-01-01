import { computed, onScopeDispose, ref, shallowRef, watch, type ComputedRef, type Ref } from "vue";

import type { AgentRuntime, Member } from "@/services/roomApi";
import type {
  TerminalActivityEvent,
  TerminalStreamProtocol,
} from "@/services/terminal/activityEvents";
import {
  applyActivityEvents,
  createEmptyActivityStreamState,
  formatTurnsAsRawLog,
  isActivityItemExpanded,
  reduceActivityEvent,
  resolveActiveOperation,
  type ActivityActiveOperation,
  type ActivityBulkExpandState,
  type ActivityFilterMode,
  type ActivityItem,
  type ActivityStreamState,
  type ActivityTurn,
  type ActivityViewMode,
} from "@/services/terminal/activityStreamModel";
import {
  canOpenMemberTerminal,
  connectMemberTerminal,
  memberTerminalErrorKey,
  type MemberTerminalCallbacks,
  type MemberTerminalClient,
  type MemberTerminalTarget,
} from "@/services/terminal/memberTerminalClient";
import {
  MAX_TERMINAL_PENDING_BYTES,
  type ReadonlyTerminalViewport,
} from "@/services/terminal/readonlyTerminalViewport";
import {
  readDocumentResolvedTheme,
  type ThemeDocumentRoot,
} from "@/services/terminal/terminalTheme";
import type { ResolvedTheme } from "@/theme";

export type MutationObserverLike = {
  observe: (target: Node, options?: MutationObserverInit) => void;
  disconnect: () => void;
};

export type MemberTerminalStatus =
  "idle" | "connecting" | "waiting" | "streaming" | "error" | "disconnected";

export type MemberTerminalDrawerSource = {
  open: () => boolean;
  roomId: () => string;
  channelId: () => string;
  member: () => Member | undefined;
  runtime: () => AgentRuntime | undefined;
  hostElement: Ref<HTMLElement | null>;
};

export type MemberTerminalDrawerDeps = {
  createViewport: (
    initialTheme: ResolvedTheme,
  ) => ReadonlyTerminalViewport | Promise<ReadonlyTerminalViewport>;
  connect?: (
    target: MemberTerminalTarget,
    callbacks: MemberTerminalCallbacks,
  ) => MemberTerminalClient;
  themeRoot?: ThemeDocumentRoot | null;
  createMutationObserver?: (callback: () => void) => MutationObserverLike | undefined;
  now?: () => number;
};

export type MemberTerminalDrawerController = {
  status: Ref<MemberTerminalStatus>;
  protocol: Ref<TerminalStreamProtocol>;
  viewMode: Ref<ActivityViewMode>;
  filterMode: Ref<ActivityFilterMode>;
  errorCode: Ref<string | null>;
  errorMessage: Ref<string>;
  errorKey: ComputedRef<string>;
  hasOutput: Ref<boolean>;
  resolvedRuntime: ComputedRef<AgentRuntime | undefined>;
  isFullscreen: Ref<boolean>;
  turns: ComputedRef<ActivityTurn[]>;
  activeOperation: ComputedRef<ActivityActiveOperation | null>;
  elapsedSeconds: Ref<number>;
  rawLogText: ComputedRef<string>;
  expandedOverrides: Ref<Map<string, boolean>>;
  bulkExpandState: Ref<ActivityBulkExpandState>;
  isItemExpanded: (item: ActivityItem) => boolean;
  toggleItemExpanded: (item: ActivityItem) => void;
  expandAll: () => void;
  collapseAll: () => void;
  setViewMode: (mode: ActivityViewMode) => void;
  setFilterMode: (mode: ActivityFilterMode) => void;
  clear: () => void;
  reconnect: () => void;
  toggleFullscreen: () => void;
  fit: () => void;
  getTerminalSelection: () => string;
  dispose: () => void;
};

const ELAPSED_TICK_INTERVAL_MS = 1000;
const DELTA_BATCH_FALLBACK_MS = 40;

function isBatchableDeltaEvent(event: TerminalActivityEvent): boolean {
  return (
    event.type === "assistant_delta" ||
    event.type === "reasoning_delta" ||
    event.type === "step_output_delta"
  );
}

function isPromiseLike<T>(value: T | Promise<T>): value is Promise<T> {
  return (
    typeof value === "object" &&
    value !== null &&
    "then" in value &&
    typeof (value as Promise<T>).then === "function"
  );
}

export function useMemberTerminalDrawer(
  source: MemberTerminalDrawerSource,
  deps: MemberTerminalDrawerDeps,
): MemberTerminalDrawerController {
  const status = ref<MemberTerminalStatus>("idle");
  const protocol = ref<TerminalStreamProtocol>("events");
  const viewMode = ref<ActivityViewMode>("activity");
  const filterMode = ref<ActivityFilterMode>("all");
  const errorCode = ref<string | null>(null);
  const errorMessage = ref("");
  const hasOutput = ref(false);
  const readyRuntime = ref<AgentRuntime>();
  const isFullscreen = ref(false);
  const streamState = shallowRef<ActivityStreamState>(createEmptyActivityStreamState());
  const expandedOverrides = ref<Map<string, boolean>>(new Map());
  const bulkExpandState = ref<ActivityBulkExpandState>("default");
  const elapsedSeconds = ref(0);

  const errorKey = computed(() =>
    status.value === "disconnected"
      ? "terminal.errors.disconnected"
      : memberTerminalErrorKey(errorCode.value),
  );
  const resolvedRuntime = computed(() => readyRuntime.value ?? source.runtime());
  const turns = computed(() => streamState.value.turns);
  const activeOperation = computed(() => resolveActiveOperation(streamState.value.turns));
  const rawLogText = computed(() =>
    viewMode.value === "raw" ? formatTurnsAsRawLog(streamState.value.turns) : "",
  );

  let viewport: ReadonlyTerminalViewport | undefined;
  let mountedHostElement: HTMLElement | null = null;
  let loadingViewportHost: HTMLElement | null = null;
  let viewportEpoch = 0;
  let client: MemberTerminalClient | undefined;
  let themeObserver: MutationObserverLike | undefined;
  let appliedTheme: ResolvedTheme | undefined;
  let streamEpoch = 0;

  const pendingAnsiChunks: Uint8Array[] = [];
  let pendingAnsiBytes = 0;

  const pendingDeltaEvents: TerminalActivityEvent[] = [];
  let pendingDeltaRaf: number | undefined;
  let pendingDeltaTimer: ReturnType<typeof setTimeout> | undefined;

  let elapsedTimer: ReturnType<typeof setInterval> | undefined;
  let trackedActiveOpId: string | null = null;
  let trackedActiveOpFallbackStartMs = 0;

  function nowMs(): number {
    return (deps.now ?? Date.now)();
  }

  function clearPendingAnsi(): void {
    pendingAnsiChunks.length = 0;
    pendingAnsiBytes = 0;
  }

  function cancelPendingDeltaFlush(): void {
    if (pendingDeltaRaf !== undefined && typeof cancelAnimationFrame === "function") {
      cancelAnimationFrame(pendingDeltaRaf);
    }
    pendingDeltaRaf = undefined;
    if (pendingDeltaTimer !== undefined) {
      clearTimeout(pendingDeltaTimer);
      pendingDeltaTimer = undefined;
    }
  }

  function clearPendingDeltaEvents(): void {
    cancelPendingDeltaFlush();
    pendingDeltaEvents.length = 0;
  }

  function flushPendingDeltaEvents(): void {
    cancelPendingDeltaFlush();
    if (pendingDeltaEvents.length === 0) {
      return;
    }
    const batch = pendingDeltaEvents.splice(0, pendingDeltaEvents.length);
    streamState.value = applyActivityEvents(streamState.value, batch);
    if (streamState.value.turns.length > 0) {
      hasOutput.value = true;
      status.value = "streaming";
    }
  }

  function scheduleDeltaFlush(): void {
    if (pendingDeltaRaf !== undefined || pendingDeltaTimer !== undefined) {
      return;
    }
    const useRaf =
      typeof requestAnimationFrame === "function" &&
      (typeof document === "undefined" || document.visibilityState !== "hidden");
    if (useRaf) {
      pendingDeltaRaf = requestAnimationFrame(() => {
        pendingDeltaRaf = undefined;
        flushPendingDeltaEvents();
      });
      return;
    }
    pendingDeltaTimer = setTimeout(() => {
      pendingDeltaTimer = undefined;
      flushPendingDeltaEvents();
    }, DELTA_BATCH_FALLBACK_MS);
  }

  function stopElapsedTimer(): void {
    if (elapsedTimer !== undefined) {
      clearInterval(elapsedTimer);
      elapsedTimer = undefined;
    }
    trackedActiveOpId = null;
    trackedActiveOpFallbackStartMs = 0;
    elapsedSeconds.value = 0;
  }

  function updateElapsedSeconds(op: ActivityActiveOperation | null): void {
    if (!op) {
      elapsedSeconds.value = 0;
      return;
    }
    if (op.id !== trackedActiveOpId) {
      trackedActiveOpId = op.id;
      trackedActiveOpFallbackStartMs = nowMs();
    }
    const startMs = op.startedAtMs > 0 ? op.startedAtMs : trackedActiveOpFallbackStartMs;
    elapsedSeconds.value = Math.max(0, Math.floor((nowMs() - startMs) / 1000));
  }

  function syncElapsedTimer(): void {
    const op = activeOperation.value;
    if (!source.open() || status.value !== "streaming" || !op) {
      stopElapsedTimer();
      return;
    }
    updateElapsedSeconds(op);
    if (elapsedTimer === undefined) {
      elapsedTimer = setInterval(() => {
        const currentOp = activeOperation.value;
        if (!source.open() || status.value !== "streaming" || !currentOp) {
          stopElapsedTimer();
          return;
        }
        updateElapsedSeconds(currentOp);
      }, ELAPSED_TICK_INTERVAL_MS);
    }
  }

  function resolveThemeRoot(): ThemeDocumentRoot | null | undefined {
    if (deps.themeRoot !== undefined) {
      return deps.themeRoot;
    }
    return typeof document !== "undefined" ? document.documentElement : undefined;
  }

  function disconnectThemeObserver(): void {
    themeObserver?.disconnect();
    themeObserver = undefined;
    appliedTheme = undefined;
  }

  function syncTheme(): void {
    if (!viewport) {
      return;
    }
    const nextTheme = readDocumentResolvedTheme(resolveThemeRoot());
    if (nextTheme === appliedTheme) {
      return;
    }
    appliedTheme = nextTheme;
    viewport.setTheme(nextTheme);
  }

  function observeThemeChanges(): void {
    disconnectThemeObserver();
    const root = resolveThemeRoot();
    if (!root) {
      return;
    }
    appliedTheme = readDocumentResolvedTheme(root);
    const createObserver =
      deps.createMutationObserver ??
      ((callback: () => void) =>
        typeof MutationObserver !== "undefined" ? new MutationObserver(callback) : undefined);
    themeObserver = createObserver(() => {
      syncTheme();
    });
    themeObserver?.observe(root as unknown as Node, {
      attributes: true,
      attributeFilter: ["data-theme", "class"],
    });
  }

  function closeClient(): void {
    streamEpoch += 1;
    client?.close();
    client = undefined;
  }

  function disposeViewport(): void {
    viewportEpoch += 1;
    loadingViewportHost = null;
    disconnectThemeObserver();
    viewport?.dispose();
    viewport = undefined;
    mountedHostElement = null;
  }

  function attachViewport(instance: ReadonlyTerminalViewport, element: HTMLElement): void {
    viewport = instance;
    viewport.open(element);
    mountedHostElement = element;
    observeThemeChanges();
  }

  function ensureViewport(): ReadonlyTerminalViewport | undefined {
    const element = source.hostElement.value;
    if (!element) {
      return undefined;
    }
    if (viewport && mountedHostElement !== element) {
      disposeViewport();
    }
    if (viewport) {
      return viewport;
    }
    if (loadingViewportHost === element) {
      return undefined;
    }
    const currentViewportEpoch = ++viewportEpoch;
    const initialTheme = readDocumentResolvedTheme(resolveThemeRoot());
    const created = deps.createViewport(initialTheme);
    if (isPromiseLike(created)) {
      loadingViewportHost = element;
      void created
        .then((instance) => {
          if (loadingViewportHost === element) {
            loadingViewportHost = null;
          }
          if (
            currentViewportEpoch !== viewportEpoch ||
            !source.open() ||
            protocol.value !== "ansi" ||
            source.hostElement.value !== element
          ) {
            instance.dispose();
            return;
          }
          attachViewport(instance, element);
          flushPendingAnsi();
        })
        .catch(() => {
          if (loadingViewportHost === element) {
            loadingViewportHost = null;
          }
        });
      return undefined;
    }
    attachViewport(created, element);
    return viewport;
  }

  function flushPendingAnsi(): void {
    if (!viewport || pendingAnsiChunks.length === 0) {
      return;
    }
    const chunks = pendingAnsiChunks.splice(0, pendingAnsiChunks.length);
    pendingAnsiBytes = 0;
    for (const chunk of chunks) {
      viewport.write(chunk);
    }
  }

  function syncAnsiViewport(): void {
    if (!source.open() || protocol.value !== "ansi") {
      if (viewport) {
        disposeViewport();
      }
      return;
    }
    const activeViewport = ensureViewport();
    if (activeViewport) {
      flushPendingAnsi();
    }
  }

  function writeAnsiBytes(bytes: Uint8Array): void {
    if (bytes.byteLength === 0) {
      return;
    }
    const activeViewport = ensureViewport();
    if (activeViewport) {
      flushPendingAnsi();
      activeViewport.write(bytes);
      return;
    }
    if (pendingAnsiBytes + bytes.byteLength > MAX_TERMINAL_PENDING_BYTES) {
      return;
    }
    const copy = new Uint8Array(bytes);
    pendingAnsiChunks.push(copy);
    pendingAnsiBytes += copy.byteLength;
  }

  function resetActivityState(): void {
    clearPendingDeltaEvents();
    streamState.value = createEmptyActivityStreamState();
    expandedOverrides.value = new Map();
    bulkExpandState.value = "default";
    stopElapsedTimer();
  }

  function teardownAll(): void {
    closeClient();
    clearPendingAnsi();
    disposeViewport();
    resetActivityState();
    status.value = "idle";
    protocol.value = "events";
    viewMode.value = "activity";
    filterMode.value = "all";
    errorCode.value = null;
    errorMessage.value = "";
    hasOutput.value = false;
    readyRuntime.value = undefined;
    isFullscreen.value = false;
  }

  function startConnection(resetViewport: boolean): void {
    closeClient();
    clearPendingAnsi();
    resetActivityState();

    const member = source.member();
    const roomId = source.roomId();
    const channelId = source.channelId();
    if (!source.open() || !roomId || !channelId || !member) {
      status.value = "idle";
      return;
    }
    if (!canOpenMemberTerminal(member)) {
      status.value = "error";
      errorCode.value = "member_terminal_unsupported";
      errorMessage.value = "";
      hasOutput.value = false;
      readyRuntime.value = undefined;
      return;
    }

    if (resetViewport && viewport) {
      viewport.reset();
    }

    status.value = "connecting";
    errorCode.value = null;
    errorMessage.value = "";
    hasOutput.value = false;
    readyRuntime.value = undefined;

    const currentEpoch = streamEpoch;
    const connectFn = deps.connect ?? connectMemberTerminal;
    client = connectFn(
      { roomId, channelId, memberId: member.id },
      {
        onReady(info) {
          if (currentEpoch !== streamEpoch) {
            return;
          }
          readyRuntime.value = info.runtime;
          protocol.value = info.protocol;
          if (info.protocol === "events") {
            clearPendingAnsi();
            if (viewport) {
              disposeViewport();
            }
          } else {
            syncAnsiViewport();
          }
          if (!hasOutput.value) {
            status.value = "waiting";
          }
        },
        onSnapshot(events) {
          if (currentEpoch !== streamEpoch) {
            return;
          }
          protocol.value = "events";
          if (viewport) {
            disposeViewport();
          }
          clearPendingDeltaEvents();
          if (events.length > 0) {
            streamState.value = applyActivityEvents(streamState.value, events);
            if (streamState.value.turns.length > 0) {
              hasOutput.value = true;
              status.value = "streaming";
            }
          }
        },
        onEvent(event) {
          if (currentEpoch !== streamEpoch) {
            return;
          }
          protocol.value = "events";
          if (viewport) {
            disposeViewport();
          }
          if (isBatchableDeltaEvent(event)) {
            pendingDeltaEvents.push(event);
            scheduleDeltaFlush();
            return;
          }
          if (pendingDeltaEvents.length > 0) {
            pendingDeltaEvents.push(event);
            flushPendingDeltaEvents();
            return;
          }
          streamState.value = reduceActivityEvent(streamState.value, event);
          if (streamState.value.turns.length > 0) {
            hasOutput.value = true;
            status.value = "streaming";
          }
        },
        onOutput(bytes) {
          if (currentEpoch !== streamEpoch) {
            return;
          }
          if (bytes.byteLength > 0) {
            protocol.value = "ansi";
            hasOutput.value = true;
            status.value = "streaming";
            writeAnsiBytes(bytes);
          }
        },
        onError(code, message) {
          if (currentEpoch !== streamEpoch) {
            return;
          }
          flushPendingDeltaEvents();
          status.value = "error";
          errorCode.value = code;
          errorMessage.value = message;
        },
        onClose(info) {
          if (currentEpoch !== streamEpoch) {
            return;
          }
          flushPendingDeltaEvents();
          client = undefined;
          if (status.value !== "error" && !info.hadError) {
            status.value = "disconnected";
            errorCode.value = "disconnected";
          }
        },
      },
    );
  }

  watch(
    () =>
      [
        source.open(),
        source.roomId(),
        source.channelId(),
        source.member()?.id ?? "",
        source.member()?.sessionId ?? "",
      ] as const,
    ([open, roomId, channelId, memberId, sessionId], previous) => {
      if (!open) {
        teardownAll();
        return;
      }
      const prevOpen = previous?.[0] ?? false;
      const prevTargetKey = previous
        ? `${previous[1]}:${previous[2]}:${previous[3]}:${previous[4]}`
        : "";
      const nextTargetKey = `${roomId}:${channelId}:${memberId}:${sessionId}`;

      if (!prevOpen || prevTargetKey !== nextTargetKey) {
        startConnection(prevOpen && prevTargetKey !== nextTargetKey);
      }
    },
    { immediate: true },
  );

  watch(
    () => [source.open(), protocol.value, source.hostElement.value] as const,
    () => {
      syncAnsiViewport();
    },
    { immediate: true },
  );

  watch(
    () => [source.open(), status.value, activeOperation.value?.id ?? null] as const,
    () => {
      syncElapsedTimer();
    },
    { immediate: true },
  );

  onScopeDispose(teardownAll);

  function isItemExpanded(item: ActivityItem): boolean {
    return isActivityItemExpanded(item, expandedOverrides.value, bulkExpandState.value);
  }

  function toggleItemExpanded(item: ActivityItem): void {
    const current = isItemExpanded(item);
    const next = new Map(expandedOverrides.value);
    next.set(item.id, !current);
    expandedOverrides.value = next;
  }

  function expandAll(): void {
    expandedOverrides.value = new Map();
    bulkExpandState.value = "expanded";
  }

  function collapseAll(): void {
    expandedOverrides.value = new Map();
    bulkExpandState.value = "collapsed";
  }

  function setViewMode(mode: ActivityViewMode): void {
    viewMode.value = mode;
  }

  function setFilterMode(mode: ActivityFilterMode): void {
    filterMode.value = mode;
  }

  return {
    status,
    protocol,
    viewMode,
    filterMode,
    errorCode,
    errorMessage,
    errorKey,
    hasOutput,
    resolvedRuntime,
    isFullscreen,
    turns,
    activeOperation,
    elapsedSeconds,
    rawLogText,
    expandedOverrides,
    bulkExpandState,
    isItemExpanded,
    toggleItemExpanded,
    expandAll,
    collapseAll,
    setViewMode,
    setFilterMode,
    clear() {
      if (protocol.value === "events") {
        const lastQueuedSeq = pendingDeltaEvents.at(-1)?.seq ?? 0;
        const lastSeq = Math.max(streamState.value.lastSeq, lastQueuedSeq);
        clearPendingDeltaEvents();
        streamState.value = {
          turns: [],
          lastSeq,
        };
        expandedOverrides.value = new Map();
        bulkExpandState.value = "default";
        stopElapsedTimer();
        if (status.value === "streaming") {
          hasOutput.value = false;
          status.value = "waiting";
        }
        return;
      }
      clearPendingAnsi();
      viewport?.clear();
    },
    reconnect() {
      if (!source.open()) {
        return;
      }
      startConnection(true);
    },
    toggleFullscreen() {
      isFullscreen.value = !isFullscreen.value;
    },
    fit() {
      viewport?.fit();
    },
    getTerminalSelection(): string {
      return viewport?.getSelection() ?? "";
    },
    dispose: teardownAll,
  };
}
