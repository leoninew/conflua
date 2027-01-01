import {
  createReadonlyTerminalOptions,
  readDocumentResolvedTheme,
  resolveReadonlyTerminalTheme,
  type ReadonlyTerminalOptions,
  type TerminalTheme,
} from "@/services/terminal/terminalTheme";
import type { ResolvedTheme } from "@/theme";

export type ReadonlyTerminalLike<TAddon extends FitAddonLike = FitAddonLike> = {
  options: { theme?: Partial<TerminalTheme> };
  loadAddon: (addon: TAddon) => void;
  open: (element: HTMLElement) => void;
  write: (data: string | Uint8Array, callback?: () => void) => void;
  clear: () => void;
  reset: () => void;
  getSelection?: () => string;
  dispose: () => void;
};

export type FitAddonLike = {
  fit: () => void;
};

export type ResizeObserverLike = {
  observe: (target: Element) => void;
  disconnect: () => void;
};

export type ReadonlyTerminalViewportDeps<TAddon extends FitAddonLike = FitAddonLike> = {
  createTerminal: (options: ReadonlyTerminalOptions) => ReadonlyTerminalLike<TAddon>;
  createFitAddon: () => TAddon;
  createResizeObserver?: (callback: () => void) => ResizeObserverLike | undefined;
  initialTheme?: ResolvedTheme;
  fontsReady?: Promise<unknown> | null;
  resizeDebounceMs?: number;
  maxPendingBytes?: number;
};

export type ReadonlyTerminalViewport = {
  open: (element: HTMLElement) => void;
  write: (chunk: Uint8Array) => boolean;
  setTheme: (theme: ResolvedTheme) => void;
  clear: () => void;
  reset: () => void;
  fit: () => void;
  getSelection: () => string;
  pendingBytes: () => number;
  dispose: () => void;
};

export const HIDE_CURSOR_SEQUENCE = "\u001b[?25l";
export const MAX_TERMINAL_PENDING_BYTES = 4 * 1024 * 1024;
export const MAX_TERMINAL_WRITE_BATCH_BYTES = 256 * 1024;
export const TERMINAL_RESIZE_DEBOUNCE_MS = 80;

export function createReadonlyTerminalViewport<TAddon extends FitAddonLike = FitAddonLike>(
  deps: ReadonlyTerminalViewportDeps<TAddon>,
): ReadonlyTerminalViewport {
  const terminal = deps.createTerminal(
    createReadonlyTerminalOptions(deps.initialTheme ?? readDocumentResolvedTheme()),
  );
  const fitAddon = deps.createFitAddon();
  const resizeDebounceMs = deps.resizeDebounceMs ?? TERMINAL_RESIZE_DEBOUNCE_MS;
  const maxPendingBytes = deps.maxPendingBytes ?? MAX_TERMINAL_PENDING_BYTES;

  terminal.loadAddon(fitAddon);

  const writeQueue: Uint8Array[] = [];
  let queueHead = 0;
  let pending = 0;
  let writing = false;
  let pendingReset = false;
  let disposed = false;
  let opened = false;
  let observer: ResizeObserverLike | undefined;
  let resizeTimer: ReturnType<typeof setTimeout> | undefined;

  function clearQueue(): void {
    writeQueue.length = 0;
    queueHead = 0;
  }

  function dequeueMergedBatch(): Uint8Array | undefined {
    const remaining = writeQueue.length - queueHead;
    if (remaining <= 0) {
      return undefined;
    }
    const first = writeQueue[queueHead]!;
    if (remaining === 1 || first.byteLength >= MAX_TERMINAL_WRITE_BATCH_BYTES) {
      queueHead += 1;
      if (queueHead >= writeQueue.length) {
        clearQueue();
      } else if (queueHead >= 64) {
        writeQueue.splice(0, queueHead);
        queueHead = 0;
      }
      return first;
    }

    let count = 1;
    let totalBytes = first.byteLength;
    while (queueHead + count < writeQueue.length) {
      const candidate = writeQueue[queueHead + count]!;
      if (totalBytes + candidate.byteLength > MAX_TERMINAL_WRITE_BATCH_BYTES) {
        break;
      }
      totalBytes += candidate.byteLength;
      count += 1;
    }

    if (count === 1) {
      queueHead += 1;
      if (queueHead >= writeQueue.length) {
        clearQueue();
      }
      return first;
    }

    const merged = new Uint8Array(totalBytes);
    let offset = 0;
    for (let i = 0; i < count; i += 1) {
      const chunk = writeQueue[queueHead + i]!;
      merged.set(chunk, offset);
      offset += chunk.byteLength;
    }
    queueHead += count;
    if (queueHead >= writeQueue.length) {
      clearQueue();
    } else if (queueHead >= 64) {
      writeQueue.splice(0, queueHead);
      queueHead = 0;
    }
    return merged;
  }

  function hideCursor(): void {
    if (!disposed) {
      terminal.write(HIDE_CURSOR_SEQUENCE);
    }
  }

  function applyPendingReset(): void {
    if (disposed || !pendingReset || writing) {
      return;
    }
    pendingReset = false;
    terminal.reset();
    hideCursor();
  }

  function drainWrites(): void {
    if (disposed || writing || pendingReset) {
      return;
    }
    const next = dequeueMergedBatch();
    if (!next) {
      return;
    }
    writing = true;
    terminal.write(next, () => {
      writing = false;
      pending = Math.max(0, pending - next.byteLength);
      if (disposed) {
        return;
      }
      if (pendingReset) {
        applyPendingReset();
      } else if (writeQueue.length - queueHead === 0) {
        hideCursor();
      }
      drainWrites();
    });
  }

  function fit(): void {
    if (disposed || !opened) {
      return;
    }
    try {
      fitAddon.fit();
    } catch {
      // Ignore fit errors when host geometry is not yet measurable.
    }
  }

  function scheduleFit(): void {
    if (disposed || !opened) {
      return;
    }
    if (resizeTimer !== undefined) {
      clearTimeout(resizeTimer);
    }
    resizeTimer = setTimeout(() => {
      resizeTimer = undefined;
      fit();
    }, resizeDebounceMs);
  }

  return {
    open(element: HTMLElement) {
      if (disposed || opened) {
        return;
      }
      opened = true;
      terminal.open(element);
      hideCursor();
      fit();

      const createObserver =
        deps.createResizeObserver ??
        ((callback: () => void) =>
          typeof ResizeObserver !== "undefined" ? new ResizeObserver(callback) : undefined);
      observer = createObserver(() => {
        scheduleFit();
      });
      observer?.observe(element);

      const fontsReady =
        deps.fontsReady !== undefined
          ? deps.fontsReady
          : typeof document !== "undefined"
            ? document.fonts?.ready
            : undefined;
      if (fontsReady) {
        void fontsReady
          .then(() => {
            if (!disposed) {
              fit();
            }
          })
          .catch(() => {
            // Ignore font readiness rejections.
          });
      }
    },
    write(chunk: Uint8Array): boolean {
      if (disposed || chunk.byteLength === 0) {
        return false;
      }
      if (pending + chunk.byteLength > maxPendingBytes) {
        return false;
      }
      const copy = new Uint8Array(chunk);
      writeQueue.push(copy);
      pending += copy.byteLength;
      drainWrites();
      return true;
    },
    setTheme(theme: ResolvedTheme) {
      if (disposed) {
        return;
      }
      terminal.options.theme = { ...resolveReadonlyTerminalTheme(theme) };
    },
    clear() {
      if (disposed) {
        return;
      }
      terminal.clear();
      hideCursor();
    },
    reset() {
      if (disposed) {
        return;
      }
      clearQueue();
      pending = 0;
      pendingReset = true;
      applyPendingReset();
      drainWrites();
    },
    fit,
    getSelection(): string {
      if (disposed || typeof terminal.getSelection !== "function") {
        return "";
      }
      try {
        const value = terminal.getSelection();
        return typeof value === "string" ? value : "";
      } catch {
        return "";
      }
    },
    pendingBytes() {
      return pending;
    },
    dispose() {
      if (disposed) {
        return;
      }
      disposed = true;
      clearQueue();
      pending = 0;
      pendingReset = false;
      if (resizeTimer !== undefined) {
        clearTimeout(resizeTimer);
        resizeTimer = undefined;
      }
      observer?.disconnect();
      observer = undefined;
      terminal.dispose();
    },
  };
}
