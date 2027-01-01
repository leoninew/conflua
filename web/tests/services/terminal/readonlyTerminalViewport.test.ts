import { describe, expect, it, vi } from "vitest";

import {
  createReadonlyTerminalViewport,
  type ReadonlyTerminalLike,
} from "@/services/terminal/readonlyTerminalViewport";

function makeTerminal(getSelection?: () => string): ReadonlyTerminalLike {
  return {
    options: {},
    loadAddon: vi.fn(),
    open: vi.fn(),
    write: vi.fn((_data, cb) => cb?.()),
    clear: vi.fn(),
    reset: vi.fn(),
    getSelection,
    dispose: vi.fn(),
  };
}

describe("readonlyTerminalViewport selection", () => {
  it("returns active terminal selection and falls back to empty string when missing, throwing, or disposed", () => {
    const selected = createReadonlyTerminalViewport({
      createTerminal: () => makeTerminal(() => "picked output"),
      createFitAddon: () => ({ fit: vi.fn() }),
    });
    expect(selected.getSelection()).toBe("picked output");
    selected.dispose();
    expect(selected.getSelection()).toBe("");

    const missing = createReadonlyTerminalViewport({
      createTerminal: () => makeTerminal(undefined),
      createFitAddon: () => ({ fit: vi.fn() }),
    });
    expect(missing.getSelection()).toBe("");
    missing.dispose();

    const throwing = createReadonlyTerminalViewport({
      createTerminal: () =>
        makeTerminal(() => {
          throw new Error("unavailable");
        }),
      createFitAddon: () => ({ fit: vi.fn() }),
    });
    expect(throwing.getSelection()).toBe("");
    throwing.dispose();
  });
});
