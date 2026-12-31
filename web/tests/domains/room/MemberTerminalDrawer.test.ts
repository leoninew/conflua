import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, ref } from "vue";

import {
  DARK_TERMINAL_THEME,
  HIDE_CURSOR_SEQUENCE,
  LIGHT_TERMINAL_THEME,
  MAX_TERMINAL_PENDING_BYTES,
  TERMINAL_RESIZE_DEBOUNCE_MS,
  applyActivityEvents,
  createEmptyActivityStreamState,
  createReadonlyTerminalViewport,
  useMemberTerminalDrawer,
  type FitAddonLike,
  type MemberTerminalCallbacks,
  type MemberTerminalClient,
  type MemberTerminalTarget,
  type MutationObserverLike,
  type ReadonlyTerminalLike,
  type ReadonlyTerminalOptions,
  type ResizeObserverLike,
  type ThemeDocumentRoot,
} from "@/services/memberTerminal";
import {
  MAX_ACTIVITY_TURNS,
  MAX_STEP_OUTPUT_CHARS,
  MAX_STEP_PROGRESS_LINES,
} from "@/services/terminal/activityStreamModel";
import type { AgentRuntime, Member } from "@/services/roomApi";
import type { ResolvedTheme } from "@/theme";

import { roomFixture } from "../../fixtures/room";

class FakeTerminal implements ReadonlyTerminalLike {
  loadedAddons: unknown[] = [];
  openedElement: HTMLElement | null = null;
  writes: Array<{ data: string | Uint8Array; cb?: () => void }> = [];
  clearCalls = 0;
  resetCalls = 0;
  disposed = false;
  autoFlush = true;

  constructor(readonly options: ReadonlyTerminalOptions) {}

  loadAddon(addon: unknown): void {
    this.loadedAddons.push(addon);
  }

  open(element: HTMLElement): void {
    this.openedElement = element;
  }

  write(data: string | Uint8Array, callback?: () => void): void {
    const entry = { data, cb: callback };
    this.writes.push(entry);
    if (this.autoFlush && callback) {
      callback();
    }
  }

  flushNext(): void {
    const pending = this.writes.find((entry) => entry.cb);
    if (!pending?.cb) {
      return;
    }
    const cb = pending.cb;
    pending.cb = undefined;
    cb();
  }

  clear(): void {
    this.clearCalls += 1;
  }

  reset(): void {
    this.resetCalls += 1;
  }

  dispose(): void {
    this.disposed = true;
  }
}

class FakeFitAddon implements FitAddonLike {
  fitCalls = 0;

  fit(): void {
    this.fitCalls += 1;
  }
}

class FakeResizeObserver implements ResizeObserverLike {
  observed: Element[] = [];
  disconnected = false;

  constructor(private readonly callback: () => void) {}

  observe(target: Element): void {
    this.observed.push(target);
  }

  disconnect(): void {
    this.disconnected = true;
  }

  trigger(): void {
    if (!this.disconnected) {
      this.callback();
    }
  }
}

class FakeMutationObserver implements MutationObserverLike {
  observed: Array<{ target: Node; options?: MutationObserverInit }> = [];
  disconnected = false;

  constructor(private readonly callback: () => void) {}

  observe(target: Node, options?: MutationObserverInit): void {
    this.observed.push({ target, options });
  }

  disconnect(): void {
    this.disconnected = true;
  }

  trigger(): void {
    if (!this.disconnected) {
      this.callback();
    }
  }
}

function createFakeThemeRoot(initial: ResolvedTheme): ThemeDocumentRoot & {
  setTheme: (theme: ResolvedTheme) => void;
} {
  const classes = new Set<string>(initial === "dark" ? ["dark"] : []);
  const dataset: { theme?: string } = { theme: initial };
  return {
    dataset,
    classList: {
      contains: (name: string) => classes.has(name),
    },
    setTheme(theme: ResolvedTheme) {
      dataset.theme = theme;
      if (theme === "dark") {
        classes.add("dark");
      } else {
        classes.delete("dark");
      }
    },
  };
}

function fakeHostElement(): HTMLElement {
  return {} as HTMLElement;
}

describe("readonly terminal viewport", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("configures readonly options, dark 16-color palette, fit debounce and fonts.ready refit", async () => {
    let terminal!: FakeTerminal;
    let fitAddon!: FakeFitAddon;
    let observer!: FakeResizeObserver;
    let resolveFonts!: () => void;
    const fontsReady = new Promise<void>((resolve) => {
      resolveFonts = resolve;
    });

    const viewport = createReadonlyTerminalViewport({
      createTerminal: (options) => {
        terminal = new FakeTerminal(options);
        return terminal;
      },
      createFitAddon: () => {
        fitAddon = new FakeFitAddon();
        return fitAddon;
      },
      createResizeObserver: (cb) => {
        observer = new FakeResizeObserver(cb);
        return observer;
      },
      initialTheme: "dark",
      fontsReady,
    });

    expect(terminal.options).toMatchObject({
      disableStdin: true,
      cursorBlink: false,
      cursorInactiveStyle: "none",
      scrollback: 5000,
      fontSize: 13,
      fontFamily: "Cascadia Mono, Cascadia Code, Consolas, Liberation Mono, monospace",
      theme: DARK_TERMINAL_THEME,
    });
    expect(terminal.loadedAddons).toEqual([fitAddon]);

    viewport.setTheme("light");
    expect(terminal.options.theme).toEqual(LIGHT_TERMINAL_THEME);

    const host = fakeHostElement();
    viewport.open(host);
    expect(terminal.openedElement).toBe(host);
    expect(fitAddon.fitCalls).toBe(1);
    expect(terminal.writes[0]?.data).toBe(HIDE_CURSOR_SEQUENCE);
    expect(observer.observed).toEqual([host]);

    // Debounces bursts of ResizeObserver triggers to a single fit after 80ms
    observer.trigger();
    observer.trigger();
    vi.advanceTimersByTime(TERMINAL_RESIZE_DEBOUNCE_MS - 1);
    expect(fitAddon.fitCalls).toBe(1);
    vi.advanceTimersByTime(1);
    expect(fitAddon.fitCalls).toBe(2);

    // Re-fits once document.fonts.ready resolves
    resolveFonts();
    await Promise.resolve();
    expect(fitAddon.fitCalls).toBe(3);

    viewport.dispose();
    expect(observer.disconnected).toBe(true);
    expect(terminal.disposed).toBe(true);
  });

  it("drains writes serially, hides cursor after drain, and enforces 4 MiB backpressure", () => {
    let terminal!: FakeTerminal;
    const viewport = createReadonlyTerminalViewport({
      createTerminal: (options) => {
        terminal = new FakeTerminal(options);
        terminal.autoFlush = false;
        return terminal;
      },
      createFitAddon: () => new FakeFitAddon(),
      createResizeObserver: () => undefined,
      fontsReady: null,
    });
    viewport.open(fakeHostElement());
    terminal.writes.length = 0;

    const first = new Uint8Array([1, 2, 3]);
    const second = new Uint8Array([4, 5]);
    expect(viewport.write(first)).toBe(true);
    expect(viewport.write(second)).toBe(true);
    expect(viewport.pendingBytes()).toBe(5);
    expect(terminal.writes).toHaveLength(1);
    expect(Array.from(terminal.writes[0].data as Uint8Array)).toEqual([1, 2, 3]);

    const huge = new Uint8Array(MAX_TERMINAL_PENDING_BYTES);
    expect(viewport.write(huge)).toBe(false);
    expect(viewport.pendingBytes()).toBe(5);

    terminal.flushNext();
    expect(viewport.pendingBytes()).toBe(2);
    expect(terminal.writes).toHaveLength(2);
    expect(Array.from(terminal.writes[1].data as Uint8Array)).toEqual([4, 5]);

    terminal.flushNext();
    expect(viewport.pendingBytes()).toBe(0);
    expect(terminal.writes).toHaveLength(3);
    expect(terminal.writes[2].data).toBe(HIDE_CURSOR_SEQUENCE);

    viewport.clear();
    expect(terminal.clearCalls).toBe(1);
    expect(terminal.writes.at(-1)?.data).toBe(HIDE_CURSOR_SEQUENCE);
  });

  it("resets safely while an async write is in flight without leaking queued chunks", () => {
    let terminal!: FakeTerminal;
    const viewport = createReadonlyTerminalViewport({
      createTerminal: (options) => {
        terminal = new FakeTerminal(options);
        terminal.autoFlush = false;
        return terminal;
      },
      createFitAddon: () => new FakeFitAddon(),
      createResizeObserver: () => undefined,
      fontsReady: null,
    });
    viewport.open(fakeHostElement());
    terminal.writes.length = 0;

    viewport.write(new Uint8Array([10, 11]));
    viewport.write(new Uint8Array([12, 13]));
    viewport.reset();
    expect(viewport.pendingBytes()).toBe(0);
    viewport.write(new Uint8Array([20]));

    terminal.flushNext();
    expect(terminal.resetCalls).toBe(1);
    const nonCursorWrites = terminal.writes.filter((item) => item.data instanceof Uint8Array);
    expect(nonCursorWrites.map((item) => Array.from(item.data as Uint8Array))).toEqual([
      [10, 11],
      [20],
    ]);
  });

  it("coalesces multiple queued ansi chunks into a single batch terminal write", () => {
    let terminal!: FakeTerminal;
    const viewport = createReadonlyTerminalViewport({
      createTerminal: (options) => {
        terminal = new FakeTerminal(options);
        terminal.autoFlush = false;
        return terminal;
      },
      createFitAddon: () => new FakeFitAddon(),
      createResizeObserver: () => undefined,
      fontsReady: null,
    });
    viewport.open(fakeHostElement());
    terminal.writes.length = 0;

    viewport.write(new Uint8Array([1, 2]));
    viewport.write(new Uint8Array([3, 4]));
    viewport.write(new Uint8Array([5, 6, 7]));
    expect(terminal.writes).toHaveLength(1);
    expect(viewport.pendingBytes()).toBe(7);

    // Flushing first write coalesces both remaining queued chunks into one write
    terminal.flushNext();
    expect(terminal.writes).toHaveLength(2);
    expect(Array.from(terminal.writes[1].data as Uint8Array)).toEqual([3, 4, 5, 6, 7]);
    expect(viewport.pendingBytes()).toBe(5);

    terminal.flushNext();
    expect(viewport.pendingBytes()).toBe(0);
    expect(terminal.writes[2].data).toBe(HIDE_CURSOR_SEQUENCE);
  });
});

describe("MemberTerminalDrawer controller", () => {
  type RecordedConnection = {
    target: MemberTerminalTarget;
    callbacks: MemberTerminalCallbacks;
    closeCalls: number;
  };

  afterEach(() => {
    vi.useRealTimers();
  });

  function setupHarness(
    initialMember: Member | undefined = roomFixture().members[0],
    initialTheme: ResolvedTheme = "light",
  ) {
    const open = ref(false);
    const roomId = ref("room-1");
    const channelId = ref("ch-1");
    const member = ref<Member | undefined>(initialMember);
    const runtime = ref<AgentRuntime | undefined>("codex");
    const hostElement = ref<HTMLElement | null>(null);
    const themeRoot = createFakeThemeRoot(initialTheme);

    const terminals: FakeTerminal[] = [];
    const observers: FakeResizeObserver[] = [];
    const themeObservers: FakeMutationObserver[] = [];
    const connections: RecordedConnection[] = [];

    const scope = effectScope();
    const controller = scope.run(() =>
      useMemberTerminalDrawer(
        {
          open: () => open.value,
          roomId: () => roomId.value,
          channelId: () => channelId.value,
          member: () => member.value,
          runtime: () => runtime.value,
          hostElement,
        },
        {
          createViewport: (resolvedTheme) =>
            createReadonlyTerminalViewport({
              createTerminal: (options) => {
                const instance = new FakeTerminal(options);
                terminals.push(instance);
                return instance;
              },
              createFitAddon: () => new FakeFitAddon(),
              createResizeObserver: (cb) => {
                const observer = new FakeResizeObserver(cb);
                observers.push(observer);
                return observer;
              },
              initialTheme: resolvedTheme,
              fontsReady: null,
            }),
          themeRoot,
          createMutationObserver: (cb) => {
            const observer = new FakeMutationObserver(cb);
            themeObservers.push(observer);
            return observer;
          },
          connect: (target, callbacks): MemberTerminalClient => {
            const record: RecordedConnection = { target, callbacks, closeCalls: 0 };
            connections.push(record);
            return {
              connect: vi.fn(),
              ping: vi.fn().mockReturnValue(true),
              close() {
                record.closeCalls += 1;
              },
              generation: connections.length,
            };
          },
        },
      ),
    )!;

    return {
      open,
      roomId,
      channelId,
      member,
      runtime,
      hostElement,
      themeRoot,
      terminals,
      observers,
      themeObservers,
      connections,
      controller,
      scope,
    };
  }

  it("streams structured events without mounting xterm, tracks elapsed timer, and supports clear/overrides/modes", async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-12-15T12:30:10.000Z"));

    const harness = setupHarness();
    // Open drawer without any xterm hostElement -> still connects immediately in events mode
    harness.open.value = true;
    await nextTick();

    expect(harness.connections).toHaveLength(1);
    expect(harness.terminals).toHaveLength(0);
    expect(harness.controller.protocol.value).toBe("events");
    expect(harness.controller.status.value).toBe("connecting");

    harness.connections[0].callbacks.onReady?.({
      protocol: "events",
      runtime: "codex",
      sessionId: "session-frontend",
      hasHistory: true,
    });
    expect(harness.controller.status.value).toBe("waiting");
    expect(harness.terminals).toHaveLength(0);

    harness.connections[0].callbacks.onSnapshot?.([
      {
        seq: 1,
        ts: "2026-12-15T12:30:05.000Z",
        type: "turn_started",
        turnId: "turn-1",
        prompt: "Build web",
      },
      {
        seq: 2,
        ts: "2026-12-15T12:30:08.000Z",
        type: "step_started",
        turnId: "turn-1",
        itemId: "step-1",
        kind: "command",
        title: "pnpm build",
      },
    ]);
    await nextTick();

    expect(harness.controller.status.value).toBe("streaming");
    expect(harness.controller.hasOutput.value).toBe(true);
    expect(harness.controller.turns.value).toHaveLength(1);
    expect(harness.controller.activeOperation.value?.label).toBe("pnpm build");
    expect(harness.controller.elapsedSeconds.value).toBe(2);

    // Advances every second while active
    vi.advanceTimersByTime(3000);
    expect(harness.controller.elapsedSeconds.value).toBe(5);

    // Expansion overrides & view/filter modes
    const runningStep = harness.controller.turns.value[0].items[0];
    expect(harness.controller.isItemExpanded(runningStep)).toBe(false);
    harness.controller.toggleItemExpanded(runningStep);
    expect(harness.controller.isItemExpanded(runningStep)).toBe(true);
    harness.controller.collapseAll();
    expect(harness.controller.isItemExpanded(runningStep)).toBe(false);
    harness.controller.expandAll();
    expect(harness.controller.isItemExpanded(runningStep)).toBe(true);
    harness.controller.setViewMode("raw");
    harness.controller.setFilterMode("concise");
    expect(harness.controller.viewMode.value).toBe("raw");
    expect(harness.controller.filterMode.value).toBe("concise");
    expect(harness.controller.rawLogText.value).toContain("pnpm build");

    // Finishing the step clears active operation and stops interval timer
    harness.connections[0].callbacks.onEvent?.({
      seq: 3,
      ts: "2026-12-15T12:30:13.000Z",
      type: "step_finished",
      turnId: "turn-1",
      itemId: "step-1",
      kind: "command",
      status: "completed",
      exitCode: 0,
    });
    await nextTick();
    expect(harness.controller.activeOperation.value).toBeNull();
    expect(harness.controller.elapsedSeconds.value).toBe(0);
    expect(vi.getTimerCount()).toBe(0);

    // Clear resets local turns without closing socket; subsequent events continue flowing
    harness.controller.clear();
    expect(harness.connections[0].closeCalls).toBe(0);
    expect(harness.controller.turns.value).toHaveLength(0);
    expect(harness.controller.status.value).toBe("waiting");

    harness.connections[0].callbacks.onEvent?.({
      seq: 4,
      ts: "2026-12-15T12:30:15.000Z",
      type: "assistant_completed",
      turnId: "turn-2",
      itemId: "msg-2",
      text: "New message after clear",
    });
    expect(harness.controller.turns.value).toHaveLength(1);
    expect(harness.controller.status.value).toBe("streaming");
    expect(harness.terminals).toHaveLength(0);

    harness.scope.stop();
  });

  it("buffers early legacy ansi output until hostElement mounts and handles reconnect/error", async () => {
    const harness = setupHarness();
    harness.open.value = true;
    await nextTick();

    expect(harness.connections).toHaveLength(1);
    expect(harness.terminals).toHaveLength(0);

    // Legacy server replies with protocol="ansi" and sends bytes before hostElement mounts
    harness.connections[0].callbacks.onReady?.({
      protocol: "ansi",
      runtime: "antigravity",
      sessionId: "session-frontend",
      hasHistory: true,
    });
    harness.connections[0].callbacks.onOutput?.(new Uint8Array([0x68, 0x69]));
    expect(harness.controller.protocol.value).toBe("ansi");
    expect(harness.controller.status.value).toBe("streaming");
    expect(harness.controller.resolvedRuntime.value).toBe("antigravity");
    expect(harness.terminals).toHaveLength(0);

    // Mounting hostElement initializes xterm lazily and flushes buffered chunks in order
    harness.hostElement.value = fakeHostElement();
    await nextTick();
    expect(harness.terminals).toHaveLength(1);
    const writtenChunks = harness.terminals[0].writes
      .filter((entry) => entry.data instanceof Uint8Array)
      .map((entry) => Array.from(entry.data as Uint8Array));
    expect(writtenChunks).toEqual([[0x68, 0x69]]);

    // Unexpected close enters disconnected state with reconnect key
    harness.connections[0].callbacks.onClose?.({
      code: 1006,
      reason: "",
      wasClean: false,
      hadError: false,
    });
    expect(harness.controller.status.value).toBe("disconnected");
    expect(harness.controller.errorKey.value).toBe("terminal.errors.disconnected");

    // Reconnect resets terminal and creates a new connection
    harness.controller.reconnect();
    expect(harness.connections).toHaveLength(2);
    expect(harness.terminals[0].resetCalls).toBe(1);
    expect(harness.controller.status.value).toBe("connecting");

    // Structured backend error maps to frozen error key
    harness.connections[1].callbacks.onError?.("terminal_limit_reached", "limit");
    expect(harness.controller.status.value).toBe("error");
    expect(harness.controller.errorKey.value).toBe("terminal.errors.terminal_limit_reached");

    harness.scope.stop();
  });

  it("resets and reconnects when switching member or sessionId, and cleans up completely on close", async () => {
    const fixture = roomFixture();
    const harness = setupHarness(fixture.members[0]);
    harness.open.value = true;
    harness.hostElement.value = fakeHostElement();
    await nextTick();

    expect(harness.connections).toHaveLength(1);
    const firstConnection = harness.connections[0];
    firstConnection.callbacks.onReady?.({
      protocol: "ansi",
      runtime: "codex",
      sessionId: "session-frontend",
      hasHistory: false,
    });
    await nextTick();
    expect(harness.terminals).toHaveLength(1);

    // Switch to another member while drawer stays open
    harness.member.value = fixture.members[1];
    await nextTick();
    expect(firstConnection.closeCalls).toBe(1);
    expect(harness.terminals[0].resetCalls).toBe(1);
    expect(harness.connections).toHaveLength(2);
    expect(harness.connections[1].target.memberId).toBe("backend-worker");

    // Stale output from closed first connection is ignored
    firstConnection.callbacks.onOutput?.(new Uint8Array([65]));
    expect(harness.controller.hasOutput.value).toBe(false);

    // Session rebind for the same member also resets and reconnects
    harness.member.value = { ...fixture.members[1], sessionId: "session-backend-new" };
    await nextTick();
    expect(harness.connections[1].closeCalls).toBe(1);
    expect(harness.terminals[0].resetCalls).toBe(2);
    expect(harness.connections).toHaveLength(3);

    // Closing drawer disposes socket, ResizeObserver and Terminal
    harness.open.value = false;
    harness.hostElement.value = null;
    await nextTick();
    expect(harness.connections[2].closeCalls).toBe(1);
    expect(harness.observers[0].disconnected).toBe(true);
    expect(harness.terminals[0].disposed).toBe(true);
    expect(harness.controller.status.value).toBe("idle");

    harness.scope.stop();
  });

  it("releases active socket, ResizeObserver and Terminal when scope unmounts while open in ansi mode", async () => {
    const harness = setupHarness();
    harness.open.value = true;
    harness.hostElement.value = fakeHostElement();
    await nextTick();

    harness.connections[0].callbacks.onReady?.({
      protocol: "ansi",
      runtime: "codex",
      sessionId: "session-frontend",
      hasHistory: false,
    });
    await nextTick();

    expect(harness.connections).toHaveLength(1);
    expect(harness.observers[0].disconnected).toBe(false);
    expect(harness.terminals[0].disposed).toBe(false);

    harness.scope.stop();
    expect(harness.connections[0].closeCalls).toBe(1);
    expect(harness.observers[0].disconnected).toBe(true);
    expect(harness.themeObservers[0].disconnected).toBe(true);
    expect(harness.terminals[0].disposed).toBe(true);
  });

  it("initializes legacy ansi xterm with active document theme and updates live without reconnecting", async () => {
    const harness = setupHarness(roomFixture().members[0], "light");
    harness.open.value = true;
    harness.hostElement.value = fakeHostElement();
    await nextTick();

    harness.connections[0].callbacks.onReady?.({
      protocol: "ansi",
      runtime: "codex",
      sessionId: "session-frontend",
      hasHistory: false,
    });
    await nextTick();

    expect(harness.connections).toHaveLength(1);
    expect(harness.terminals[0].options.theme).toEqual(LIGHT_TERMINAL_THEME);
    expect(harness.themeObservers).toHaveLength(1);
    expect(harness.themeObservers[0].observed[0]?.options).toEqual({
      attributes: true,
      attributeFilter: ["data-theme", "class"],
    });

    harness.connections[0].callbacks.onOutput?.(new Uint8Array([0x6f, 0x6b]));
    expect(harness.controller.hasOutput.value).toBe(true);
    expect(harness.terminals[0].resetCalls).toBe(0);

    // Switch to dark theme while drawer is open -> updates theme live without reconnect or reset
    harness.themeRoot.setTheme("dark");
    harness.themeObservers[0].trigger();
    expect(harness.terminals[0].options.theme).toEqual(DARK_TERMINAL_THEME);
    expect(harness.connections).toHaveLength(1);
    expect(harness.connections[0].closeCalls).toBe(0);
    expect(harness.terminals[0].resetCalls).toBe(0);
    expect(harness.controller.hasOutput.value).toBe(true);

    // Switch back to light theme -> updates live again without reconnect
    harness.themeRoot.setTheme("light");
    harness.themeObservers[0].trigger();
    expect(harness.terminals[0].options.theme).toEqual(LIGHT_TERMINAL_THEME);
    expect(harness.connections).toHaveLength(1);

    // Closing drawer disconnects the theme observer cleanly
    harness.open.value = false;
    harness.hostElement.value = null;
    await nextTick();
    expect(harness.themeObservers[0].disconnected).toBe(true);

    // Reopening while document is dark initializes directly with the dark palette once ansi ready arrives
    harness.themeRoot.setTheme("dark");
    harness.open.value = true;
    harness.hostElement.value = fakeHostElement();
    await nextTick();
    harness.connections[1].callbacks.onReady?.({
      protocol: "ansi",
      runtime: "codex",
      sessionId: "session-frontend",
      hasHistory: false,
    });
    await nextTick();
    expect(harness.terminals[1].options.theme).toEqual(DARK_TERMINAL_THEME);

    harness.scope.stop();
    expect(harness.themeObservers[1].disconnected).toBe(true);
  });

  it("batches high-frequency delta events, computes rawLogText lazily, and trims excessive activity buffers", async () => {
    vi.useFakeTimers();
    const harness = setupHarness();
    harness.open.value = true;
    await nextTick();

    harness.connections[0].callbacks.onReady?.({
      protocol: "events",
      runtime: "codex",
      sessionId: "session-frontend",
      hasHistory: false,
    });

    // High-frequency streaming deltas are queued rather than cloning state on every token
    harness.connections[0].callbacks.onEvent?.({
      seq: 1,
      ts: "2026-12-15T12:30:01.000Z",
      type: "assistant_delta",
      turnId: "turn-1",
      itemId: "msg-1",
      delta: "Hel",
    });
    harness.connections[0].callbacks.onEvent?.({
      seq: 2,
      ts: "2026-12-15T12:30:01.010Z",
      type: "assistant_delta",
      turnId: "turn-1",
      itemId: "msg-1",
      delta: "lo",
    });
    expect(harness.controller.turns.value).toHaveLength(0);

    // Flush batched deltas once frame/timer fires
    vi.advanceTimersByTime(50);
    expect(harness.controller.turns.value).toHaveLength(1);
    expect(harness.controller.turns.value[0].items[0]).toMatchObject({
      kind: "assistant",
      text: "Hello",
    });

    // Raw log stays empty while in activity mode and populates lazily when switching to raw
    expect(harness.controller.rawLogText.value).toBe("");
    harness.controller.setViewMode("raw");
    expect(harness.controller.rawLogText.value).toContain("Hello");

    // Non-delta event flushes queued deltas immediately in seq order
    harness.connections[0].callbacks.onEvent?.({
      seq: 3,
      ts: "2026-12-15T12:30:01.020Z",
      type: "assistant_delta",
      turnId: "turn-1",
      itemId: "msg-1",
      delta: " world",
    });
    harness.connections[0].callbacks.onEvent?.({
      seq: 4,
      ts: "2026-12-15T12:30:01.030Z",
      type: "assistant_completed",
      turnId: "turn-1",
      itemId: "msg-1",
    });
    expect(harness.controller.turns.value[0].items[0]).toMatchObject({
      kind: "assistant",
      status: "completed",
      text: "Hello world",
    });

    harness.scope.stop();

    // Buffer limits trim turns, step output, and progress lines cleanly
    let state = createEmptyActivityStreamState();
    for (let i = 1; i <= MAX_ACTIVITY_TURNS + 5; i += 1) {
      state = applyActivityEvents(state, [
        {
          seq: i,
          ts: "2026-12-15T12:30:00.000Z",
          type: "turn_started",
          turnId: `turn-${i}`,
        },
      ]);
    }
    expect(state.turns).toHaveLength(MAX_ACTIVITY_TURNS);
    expect(state.turns[0].turnId).toBe("turn-6");

    let stepState = applyActivityEvents(createEmptyActivityStreamState(), [
      {
        seq: 1,
        ts: "2026-12-15T12:30:00.000Z",
        type: "step_output_delta",
        turnId: "t-buf",
        itemId: "s-1",
        stream: "output",
        delta: "x".repeat(MAX_STEP_OUTPUT_CHARS + 64),
      },
    ]);
    for (let line = 1; line <= MAX_STEP_PROGRESS_LINES + 10; line += 1) {
      stepState = applyActivityEvents(stepState, [
        {
          seq: line + 1,
          ts: "2026-12-15T12:30:00.000Z",
          type: "step_output_delta",
          turnId: "t-buf",
          itemId: "s-1",
          stream: "progress",
          delta: `line-${line}`,
        },
      ]);
    }
    const step = stepState.turns[0].items[0];
    expect(step.kind).toBe("step");
    if (step.kind === "step") {
      expect(step.output.length).toBe(MAX_STEP_OUTPUT_CHARS);
      expect(step.progressLines).toHaveLength(MAX_STEP_PROGRESS_LINES);
      expect(step.progressLines[0]).toBe("line-11");
      expect(step.truncated).toBe(true);
    }
  });
});
