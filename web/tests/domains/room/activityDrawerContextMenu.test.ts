import { describe, expect, it, vi } from "vitest";

import {
  buildActivityStreamContextMenuItems,
  buildMessageQueueContextMenuItems,
  buildRawLogContextMenuItems,
  buildTerminalCanvasContextMenuItems,
  resolveTerminalSelectionText,
  safeCopyText,
  snapshotSelectionWithinContainer,
} from "@/domains/room/activityDrawerContextMenu";

const identityT = (key: string) => key;

function makeContainer(containsSet: Set<unknown>): Element {
  const el = {
    contains: (node: unknown) => node === el || containsSet.has(node),
  };
  return el as unknown as Element;
}

describe("activityDrawerContextMenu", () => {
  it("builds MessageQueue context menu items and honors removeDisabled guard", () => {
    const onViewDetails = vi.fn();
    const onRemove = vi.fn();
    const activeItems = buildMessageQueueContextMenuItems({
      removeDisabled: false,
      t: identityT,
      onViewDetails,
      onRemove,
    });
    expect(activeItems.map((item) => item.id ?? item.kind)).toEqual([
      "view-details",
      "separator",
      "remove-queue-item",
    ]);
    const removeItem = activeItems[2]!;
    if (removeItem.kind !== "separator" && removeItem.kind !== "submenu") {
      expect(removeItem.tone).toBe("destructive");
      expect(removeItem.disabled).toBe(false);
      void removeItem.onSelect();
    }
    const viewItem = activeItems[0]!;
    if (viewItem.kind !== "separator" && viewItem.kind !== "submenu") {
      void viewItem.onSelect();
    }
    expect(onViewDetails).toHaveBeenCalledOnce();
    expect(onRemove).toHaveBeenCalledOnce();

    const busyItems = buildMessageQueueContextMenuItems({
      removeDisabled: true,
      t: identityT,
      onViewDetails,
      onRemove,
    });
    const busyRemove = busyItems[2]!;
    if (busyRemove.kind !== "separator" && busyRemove.kind !== "submenu") {
      expect(busyRemove.disabled).toBe(true);
    }
  });

  it("builds activity stream context menu with optional selection section", () => {
    const callbacks = {
      t: identityT,
      onCopySelection: vi.fn(),
      onExpandAll: vi.fn(),
      onCollapseAll: vi.fn(),
      onSwitchToRaw: vi.fn(),
      onClearView: vi.fn(),
    };
    const withoutSelection = buildActivityStreamContextMenuItems({
      ...callbacks,
      selectionText: "   ",
    });
    expect(withoutSelection.map((item) => item.id ?? item.kind)).toEqual([
      "expand-all",
      "collapse-all",
      "switch-to-raw",
      "separator",
      "clear-view",
    ]);

    const withSelection = buildActivityStreamContextMenuItems({
      ...callbacks,
      selectionText: "step output",
    });
    expect(withSelection.map((item) => item.id ?? item.kind)).toEqual([
      "copy-selection",
      "separator",
      "expand-all",
      "collapse-all",
      "switch-to-raw",
      "separator",
      "clear-view",
    ]);
    const copySel = withSelection[0]!;
    if (copySel.kind !== "separator" && copySel.kind !== "submenu") {
      void copySel.onSelect();
    }
    expect(callbacks.onCopySelection).toHaveBeenCalledWith("step output");
  });

  it("builds raw log context menu with copy-all disabled when empty and selection optional", () => {
    const callbacks = {
      t: identityT,
      onCopySelection: vi.fn(),
      onCopyAllLogs: vi.fn(),
      onSwitchToActivity: vi.fn(),
      onClearView: vi.fn(),
    };
    const empty = buildRawLogContextMenuItems({
      ...callbacks,
      selectionText: "",
      hasRawLog: false,
    });
    expect(empty.map((item) => item.id ?? item.kind)).toEqual([
      "copy-all-logs",
      "separator",
      "switch-to-activity",
      "clear-view",
    ]);
    const copyAllEmpty = empty[0]!;
    if (copyAllEmpty.kind !== "separator" && copyAllEmpty.kind !== "submenu") {
      expect(copyAllEmpty.disabled).toBe(true);
    }

    const populated = buildRawLogContextMenuItems({
      ...callbacks,
      selectionText: "log line",
      hasRawLog: true,
    });
    expect(populated.map((item) => item.id ?? item.kind)).toEqual([
      "copy-selection",
      "copy-all-logs",
      "separator",
      "switch-to-activity",
      "clear-view",
    ]);
    const copyAll = populated[1]!;
    if (copyAll.kind !== "separator" && copyAll.kind !== "submenu") {
      expect(copyAll.disabled).toBe(false);
    }
  });

  it("builds terminal canvas menu prioritizing Xterm selection over window selection and disabling copy when empty", () => {
    const insideNode = {} as Node;
    const outsideNode = {} as Node;
    const container = makeContainer(new Set([insideNode]));

    expect(
      resolveTerminalSelectionText({
        getTerminalSelection: () => "  xterm selected  ",
        getWindowSelection: () =>
          ({
            isCollapsed: false,
            anchorNode: insideNode,
            focusNode: insideNode,
            toString: () => "dom selected",
          }) as unknown as Selection,
        container,
      }),
    ).toBe("xterm selected");

    expect(
      resolveTerminalSelectionText({
        getTerminalSelection: () => "",
        getWindowSelection: () =>
          ({
            isCollapsed: false,
            anchorNode: insideNode,
            focusNode: insideNode,
            toString: () => "dom selected",
          }) as unknown as Selection,
        container,
      }),
    ).toBe("dom selected");

    // Cross-container window selection is ignored
    expect(
      snapshotSelectionWithinContainer(
        {
          isCollapsed: false,
          anchorNode: outsideNode,
          focusNode: outsideNode,
          toString: () => "outside",
        } as unknown as Selection,
        container,
      ),
    ).toBe("");

    const onCopySelection = vi.fn();
    const onClearTerminal = vi.fn();
    const disabledItems = buildTerminalCanvasContextMenuItems({
      selectionText: "",
      t: identityT,
      onCopySelection,
      onClearTerminal,
    });
    expect(disabledItems.map((item) => item.id ?? item.kind)).toEqual([
      "copy-selection",
      "separator",
      "clear-terminal",
    ]);
    const copyEmpty = disabledItems[0]!;
    if (copyEmpty.kind !== "separator" && copyEmpty.kind !== "submenu") {
      expect(copyEmpty.disabled).toBe(true);
    }
  });

  it("safely swallows synchronous throws and async rejections in safeCopyText", async () => {
    const onSuccess = vi.fn();
    const onError = vi.fn();

    await expect(
      safeCopyText("ok", {
        copyFn: async () => undefined,
        onSuccess,
        onError,
      }),
    ).resolves.toBe(true);
    expect(onSuccess).toHaveBeenCalledOnce();
    expect(onError).not.toHaveBeenCalled();

    await expect(
      safeCopyText("reject", {
        copyFn: async () => {
          throw new Error("denied");
        },
        onSuccess,
        onError,
      }),
    ).resolves.toBe(false);
    expect(onError).toHaveBeenCalledTimes(1);

    await expect(
      safeCopyText("sync-throw", {
        copyFn: () => {
          throw new Error("sync boom");
        },
        onSuccess,
        onError,
      }),
    ).resolves.toBe(false);
    expect(onError).toHaveBeenCalledTimes(2);
  });
});
