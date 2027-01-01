import type { ContextMenuItem } from "@/services/contextMenu";
import { copyText } from "@/utils/clipboard";

export type ContextLabelTranslator = (key: string) => string;

function resolveLabel(translate: ContextLabelTranslator, key: string, fallback: string): string {
  const translated = translate(key);
  return translated && translated !== key ? translated : fallback;
}

function isNodeInsideContainer(container: Element | null, node: Node | null | undefined): boolean {
  if (!container || !node) {
    return false;
  }
  if (node === (container as unknown as Node)) {
    return true;
  }
  if (typeof container.contains === "function") {
    try {
      return container.contains(node);
    } catch {
      return false;
    }
  }
  return false;
}

export function snapshotSelectionWithinContainer(
  selection: Selection | null | undefined,
  container: Element | null,
): string {
  if (!selection || !container || selection.isCollapsed === true) {
    return "";
  }
  const text = typeof selection.toString === "function" ? selection.toString().trim() : "";
  if (!text) {
    return "";
  }
  const anchorNode = selection.anchorNode;
  const focusNode = selection.focusNode;
  const hasAnchor = Boolean(anchorNode);
  const hasFocus = Boolean(focusNode);
  if (!hasAnchor && !hasFocus) {
    return "";
  }
  if (hasAnchor && !isNodeInsideContainer(container, anchorNode)) {
    return "";
  }
  if (hasFocus && !isNodeInsideContainer(container, focusNode)) {
    return "";
  }
  return text;
}

export function resolveTerminalSelectionText(params: {
  getTerminalSelection: () => string;
  getWindowSelection?: () => Selection | null;
  container: Element | null;
}): string {
  const xtermSelection = params.getTerminalSelection().trim();
  if (xtermSelection) {
    return xtermSelection;
  }
  const windowSelection = params.getWindowSelection?.() ?? null;
  return snapshotSelectionWithinContainer(windowSelection, params.container);
}

export function safeCopyText(
  text: string,
  options: {
    copyFn?: (value: string) => Promise<void>;
    onSuccess?: () => void;
    onError?: () => void;
  } = {},
): Promise<boolean> {
  const writer = options.copyFn ?? copyText;
  return Promise.resolve()
    .then(() => writer(text))
    .then(() => {
      options.onSuccess?.();
      return true;
    })
    .catch(() => {
      options.onError?.();
      return false;
    });
}

export function buildMessageQueueContextMenuItems(params: {
  removeDisabled: boolean;
  t: ContextLabelTranslator;
  onViewDetails: () => void;
  onRemove: () => void;
}): ContextMenuItem[] {
  return [
    {
      id: "view-details",
      label: resolveLabel(params.t, "timeline.view", "View details"),
      icon: "info",
      onSelect: params.onViewDetails,
    },
    { kind: "separator" },
    {
      id: "remove-queue-item",
      label: resolveLabel(params.t, "queue.removeAction", "Remove from queue"),
      icon: "trash",
      tone: "destructive",
      disabled: params.removeDisabled,
      onSelect: params.onRemove,
    },
  ];
}

export function buildActivityStreamContextMenuItems(params: {
  selectionText: string;
  t: ContextLabelTranslator;
  onCopySelection: (text: string) => void | Promise<void>;
  onExpandAll: () => void;
  onCollapseAll: () => void;
  onSwitchToRaw: () => void;
  onClearView: () => void;
}): ContextMenuItem[] {
  const items: ContextMenuItem[] = [];
  const selection = params.selectionText.trim();
  if (selection) {
    items.push(
      {
        id: "copy-selection",
        label: resolveLabel(params.t, "timeline.copySelection", "Copy selection"),
        icon: "copy",
        onSelect: () => params.onCopySelection(selection),
      },
      { kind: "separator" },
    );
  }
  items.push(
    {
      id: "expand-all",
      label: resolveLabel(params.t, "terminal.activity.expandAll", "Expand all"),
      icon: "chevrons-up-down",
      onSelect: params.onExpandAll,
    },
    {
      id: "collapse-all",
      label: resolveLabel(params.t, "terminal.activity.collapseAll", "Collapse all"),
      icon: "chevrons-down-up",
      onSelect: params.onCollapseAll,
    },
    {
      id: "switch-to-raw",
      label: resolveLabel(params.t, "terminal.activity.switchToRaw", "Switch to raw log"),
      icon: "file-text",
      onSelect: params.onSwitchToRaw,
    },
    { kind: "separator" },
    {
      id: "clear-view",
      label: resolveLabel(params.t, "terminal.activity.clearView", "Clear view"),
      icon: "eraser",
      onSelect: params.onClearView,
    },
  );
  return items;
}

export function buildRawLogContextMenuItems(params: {
  selectionText: string;
  hasRawLog: boolean;
  t: ContextLabelTranslator;
  onCopySelection: (text: string) => void | Promise<void>;
  onCopyAllLogs: () => void | Promise<void>;
  onSwitchToActivity: () => void;
  onClearView: () => void;
}): ContextMenuItem[] {
  const items: ContextMenuItem[] = [];
  const selection = params.selectionText.trim();
  if (selection) {
    items.push({
      id: "copy-selection",
      label: resolveLabel(params.t, "timeline.copySelection", "Copy selection"),
      icon: "copy",
      onSelect: () => params.onCopySelection(selection),
    });
  }
  items.push(
    {
      id: "copy-all-logs",
      label: resolveLabel(params.t, "terminal.activity.copyAllLogs", "Copy all logs"),
      icon: "copy",
      disabled: !params.hasRawLog,
      onSelect: params.onCopyAllLogs,
    },
    { kind: "separator" },
    {
      id: "switch-to-activity",
      label: resolveLabel(
        params.t,
        "terminal.activity.switchToActivity",
        "Switch to activity view",
      ),
      icon: "list",
      onSelect: params.onSwitchToActivity,
    },
    {
      id: "clear-view",
      label: resolveLabel(params.t, "terminal.activity.clearView", "Clear view"),
      icon: "eraser",
      onSelect: params.onClearView,
    },
  );
  return items;
}

export function buildTerminalCanvasContextMenuItems(params: {
  selectionText: string;
  t: ContextLabelTranslator;
  onCopySelection: (text: string) => void | Promise<void>;
  onClearTerminal: () => void;
}): ContextMenuItem[] {
  const selection = params.selectionText.trim();
  return [
    {
      id: "copy-selection",
      label: resolveLabel(params.t, "timeline.copySelection", "Copy selection"),
      icon: "copy",
      disabled: !selection,
      onSelect: () => {
        if (selection) {
          return params.onCopySelection(selection);
        }
      },
    },
    { kind: "separator" },
    {
      id: "clear-terminal",
      label: resolveLabel(params.t, "terminal.clearTerminal", "Clear terminal"),
      icon: "eraser",
      onSelect: params.onClearTerminal,
    },
  ];
}
