import { computed, onScopeDispose, ref, watch, type ComputedRef, type Ref } from "vue";

import type { AgentRuntime, Member } from "@/services/roomApi";
import {
  canOpenMemberTerminal,
  connectMemberTerminal,
  memberTerminalErrorKey,
  type MemberTerminalCallbacks,
  type MemberTerminalClient,
  type MemberTerminalTarget,
} from "@/services/terminal/memberTerminalClient";
import type { ReadonlyTerminalViewport } from "@/services/terminal/readonlyTerminalViewport";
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
  createViewport: (initialTheme: ResolvedTheme) => ReadonlyTerminalViewport;
  connect?: (
    target: MemberTerminalTarget,
    callbacks: MemberTerminalCallbacks,
  ) => MemberTerminalClient;
  themeRoot?: ThemeDocumentRoot | null;
  createMutationObserver?: (callback: () => void) => MutationObserverLike | undefined;
};

export type MemberTerminalDrawerController = {
  status: Ref<MemberTerminalStatus>;
  errorCode: Ref<string | null>;
  errorMessage: Ref<string>;
  errorKey: ComputedRef<string>;
  hasOutput: Ref<boolean>;
  resolvedRuntime: ComputedRef<AgentRuntime | undefined>;
  isFullscreen: Ref<boolean>;
  clear: () => void;
  reconnect: () => void;
  toggleFullscreen: () => void;
  fit: () => void;
  dispose: () => void;
};

export function useMemberTerminalDrawer(
  source: MemberTerminalDrawerSource,
  deps: MemberTerminalDrawerDeps,
): MemberTerminalDrawerController {
  const status = ref<MemberTerminalStatus>("idle");
  const errorCode = ref<string | null>(null);
  const errorMessage = ref("");
  const hasOutput = ref(false);
  const readyRuntime = ref<AgentRuntime>();
  const isFullscreen = ref(false);

  const errorKey = computed(() =>
    status.value === "disconnected"
      ? "terminal.errors.disconnected"
      : memberTerminalErrorKey(errorCode.value),
  );
  const resolvedRuntime = computed(() => readyRuntime.value ?? source.runtime());

  let viewport: ReadonlyTerminalViewport | undefined;
  let client: MemberTerminalClient | undefined;
  let themeObserver: MutationObserverLike | undefined;
  let appliedTheme: ResolvedTheme | undefined;
  let streamEpoch = 0;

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
    disconnectThemeObserver();
    viewport?.dispose();
    viewport = undefined;
  }

  function teardownAll(): void {
    closeClient();
    disposeViewport();
    status.value = "idle";
    errorCode.value = null;
    errorMessage.value = "";
    hasOutput.value = false;
    readyRuntime.value = undefined;
    isFullscreen.value = false;
  }

  function ensureViewport(): ReadonlyTerminalViewport | undefined {
    const element = source.hostElement.value;
    if (!element) {
      return undefined;
    }
    if (!viewport) {
      const initialTheme = readDocumentResolvedTheme(resolveThemeRoot());
      viewport = deps.createViewport(initialTheme);
      viewport.open(element);
      observeThemeChanges();
    }
    return viewport;
  }

  function startConnection(resetViewport: boolean): void {
    closeClient();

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

    const activeViewport = ensureViewport();
    if (resetViewport) {
      activeViewport?.reset();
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
          if (!hasOutput.value) {
            status.value = "waiting";
          }
        },
        onOutput(bytes) {
          if (currentEpoch !== streamEpoch) {
            return;
          }
          if (bytes.byteLength > 0) {
            hasOutput.value = true;
            status.value = "streaming";
            ensureViewport()?.write(bytes);
          }
        },
        onError(code, message) {
          if (currentEpoch !== streamEpoch) {
            return;
          }
          status.value = "error";
          errorCode.value = code;
          errorMessage.value = message;
        },
        onClose(info) {
          if (currentEpoch !== streamEpoch) {
            return;
          }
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
        source.hostElement.value,
      ] as const,
    ([open, roomId, channelId, memberId, sessionId, host], previous) => {
      if (!open) {
        teardownAll();
        return;
      }
      if (!host) {
        return;
      }
      const prevOpen = previous?.[0] ?? false;
      const prevTargetKey = previous
        ? `${previous[1]}:${previous[2]}:${previous[3]}:${previous[4]}`
        : "";
      const nextTargetKey = `${roomId}:${channelId}:${memberId}:${sessionId}`;
      const hostChanged = previous?.[5] !== host;

      if (hostChanged && viewport) {
        disposeViewport();
      }
      if (!prevOpen || hostChanged || prevTargetKey !== nextTargetKey) {
        startConnection(prevOpen && prevTargetKey !== nextTargetKey);
      }
    },
    { immediate: true },
  );

  onScopeDispose(teardownAll);

  return {
    status,
    errorCode,
    errorMessage,
    errorKey,
    hasOutput,
    resolvedRuntime,
    isFullscreen,
    clear() {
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
    dispose: teardownAll,
  };
}
