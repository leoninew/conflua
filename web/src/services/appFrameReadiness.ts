export const DEFAULT_APP_FRAME_READY_TIMEOUT_MS = 3000;

export interface InitialAppFrameReadyOptions {
  isRouterReady: () => Promise<unknown>;
  needsWorkspaceFrame: () => boolean;
  waitNextTick?: () => Promise<void>;
  onReady: () => void;
  timeoutMs?: number;
  requestFrame?: (callback: FrameRequestCallback) => number;
  cancelFrame?: (id: number) => void;
}

let workspaceFrameMounted = false;
const readinessListeners = new Set<() => void>();

export function isWorkspaceFrameMounted(): boolean {
  return workspaceFrameMounted;
}

export function markWorkspaceFrameMounted(): void {
  if (workspaceFrameMounted) {
    return;
  }
  workspaceFrameMounted = true;
  notifyAppFrameReadinessChanged();
}

export function notifyAppFrameReadinessChanged(): void {
  for (const listener of [...readinessListeners]) {
    listener();
  }
}

export function resetAppFrameReadinessForTest(): void {
  workspaceFrameMounted = false;
  readinessListeners.clear();
}

function waitForWorkspaceFrameOrConditionChange(
  needsWorkspaceFrame: () => boolean,
  signal: AbortSignal,
): Promise<void> {
  if (workspaceFrameMounted || !needsWorkspaceFrame() || signal.aborted) {
    return Promise.resolve();
  }
  return new Promise((resolve) => {
    const check = () => {
      if (workspaceFrameMounted || !needsWorkspaceFrame() || signal.aborted) {
        cleanup();
        resolve();
      }
    };
    const cleanup = () => {
      readinessListeners.delete(check);
      signal.removeEventListener("abort", check);
    };
    readinessListeners.add(check);
    signal.addEventListener("abort", check, { once: true });
    check();
  });
}

function waitForAnimationFrames(
  count: number,
  signal: AbortSignal,
  requestFrame?: (callback: FrameRequestCallback) => number,
  cancelFrame?: (id: number) => void,
): Promise<void> {
  const raf =
    requestFrame ??
    (typeof globalThis.requestAnimationFrame === "function"
      ? globalThis.requestAnimationFrame.bind(globalThis)
      : undefined);
  const caf =
    cancelFrame ??
    (typeof globalThis.cancelAnimationFrame === "function"
      ? globalThis.cancelAnimationFrame.bind(globalThis)
      : undefined);
  if (!raf || count <= 0 || signal.aborted) {
    return Promise.resolve();
  }
  return new Promise((resolve) => {
    let remaining = count;
    let frameId: number | undefined;
    const finish = () => {
      if (frameId !== undefined && caf) {
        caf(frameId);
        frameId = undefined;
      }
      signal.removeEventListener("abort", finish);
      resolve();
    };
    const tick: FrameRequestCallback = () => {
      frameId = undefined;
      if (signal.aborted) {
        finish();
        return;
      }
      remaining -= 1;
      if (remaining <= 0) {
        finish();
        return;
      }
      frameId = raf(tick);
    };
    signal.addEventListener("abort", finish, { once: true });
    frameId = raf(tick);
  });
}

export function scheduleInitialAppFrameReady(options: InitialAppFrameReadyOptions): () => void {
  const timeoutMs = options.timeoutMs ?? DEFAULT_APP_FRAME_READY_TIMEOUT_MS;
  const controller = new AbortController();
  let fired = false;
  let cancelled = false;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const clearSafetyTimer = () => {
    if (timer !== undefined) {
      clearTimeout(timer);
      timer = undefined;
    }
  };

  const fire = () => {
    if (fired || cancelled) {
      return;
    }
    fired = true;
    clearSafetyTimer();
    controller.abort();
    options.onReady();
  };

  const cancel = () => {
    if (cancelled) {
      return;
    }
    cancelled = true;
    clearSafetyTimer();
    controller.abort();
  };

  timer = setTimeout(fire, timeoutMs);

  const waitTick = options.waitNextTick ?? (() => Promise.resolve());

  void (async () => {
    try {
      await options.isRouterReady();
      if (cancelled || fired) {
        return;
      }
      await waitTick();
      if (cancelled || fired) {
        return;
      }
      if (options.needsWorkspaceFrame() && !workspaceFrameMounted) {
        await waitForWorkspaceFrameOrConditionChange(
          options.needsWorkspaceFrame,
          controller.signal,
        );
        if (cancelled || fired) {
          return;
        }
        await waitTick();
        if (cancelled || fired) {
          return;
        }
      }
      await waitForAnimationFrames(2, controller.signal, options.requestFrame, options.cancelFrame);
      fire();
    } catch {
      fire();
    }
  })();

  return cancel;
}
