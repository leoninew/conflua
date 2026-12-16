import type { EditorView } from "@tiptap/pm/view";

const TEXT_NODE = 3;
const ELEMENT_NODE = 1;
const FOCUS_RESET_GUARD_KEYS = new Set(["ArrowUp", "ArrowDown", "ArrowLeft", "Home"]);

type SelectionLike = {
  focusNode: Node | null;
  focusOffset: number;
  isCollapsed: boolean;
  collapse: (node: Node | null, offset?: number) => void;
  extend?: (node: Node, offset?: number) => void;
};

type ViewInputWithFocusTimestamp = {
  lastFocus?: number;
};

type VerticalNavigationView = Pick<EditorView, "dom" | "root"> & {
  input?: ViewInputWithFocusTimestamp;
};

type NavigationKeyEvent = Pick<KeyboardEvent, "key" | "ctrlKey" | "altKey" | "metaKey">;

function readSelection(view: VerticalNavigationView): SelectionLike | null {
  const rootWithSelection = view.root as { getSelection?: () => SelectionLike | null };
  if (typeof rootWithSelection.getSelection === "function") {
    return rootWithSelection.getSelection();
  }
  return view.dom.ownerDocument?.defaultView?.getSelection?.() ?? null;
}

function childIndex(parent: ParentNode, target: Node): number {
  const children = parent.childNodes;
  for (let index = 0; index < children.length; index++) {
    if (children[index] === target) {
      return index;
    }
  }
  return -1;
}

/**
 * Work around two prosemirror-view vertical-navigation bugs around inline `<br>` hard breaks:
 * 1. When DOM focus sits at the boundary of a text node adjacent to `<br>` (`offset === 0` after
 *    `<br>` on ArrowUp, or `offset === length` before `<br>` on ArrowDown), ProseMirror's
 *    `skipIgnoredNodes` walks across `<br>` (childNodes.length === 0) into a preceding/following
 *    `ProseMirror-separator` `<img>`, moves the DOM caret across the line break, marks that caret
 *    as current, and schedules a 50ms timer that snaps the caret back to the original line.
 *    Normalizing the DOM focus to the equivalent parent element offset directly adjacent to `<br>`
 *    keeps `skipIgnoredNodes` from crossing `<br>` while preserving native vertical motion.
 * 2. Within 200ms of focus, ProseMirror's `DOMObserver.flush` treats any collapsed selection at
 *    document start as a spurious browser focus reset and reverts it. Explicit navigation keys
 *    clear `input.lastFocus` so moving onto an empty first line is respected immediately.
 */
export function prepareHardBreakVerticalNavigation(
  view: VerticalNavigationView,
  event: NavigationKeyEvent,
): void {
  if (event.ctrlKey || event.altKey || event.metaKey) {
    return;
  }
  if (FOCUS_RESET_GUARD_KEYS.has(event.key)) {
    const input = view.input;
    if (input && typeof input === "object" && typeof input.lastFocus === "number") {
      input.lastFocus = 0;
    }
  }
  if (event.key !== "ArrowUp" && event.key !== "ArrowDown") {
    return;
  }
  const selection = readSelection(view);
  if (!selection?.focusNode || selection.focusNode.nodeType !== TEXT_NODE) {
    return;
  }
  const focusNode = selection.focusNode;
  const parent = focusNode.parentNode;
  if (!parent || parent.nodeType !== ELEMENT_NODE || !view.dom.contains(parent)) {
    return;
  }
  const textLength = focusNode.nodeValue?.length ?? 0;
  let targetOffset = -1;
  if (
    event.key === "ArrowUp" &&
    selection.focusOffset === 0 &&
    focusNode.previousSibling?.nodeName === "BR"
  ) {
    targetOffset = childIndex(parent, focusNode);
  } else if (
    event.key === "ArrowDown" &&
    selection.focusOffset === textLength &&
    focusNode.nextSibling?.nodeName === "BR"
  ) {
    const index = childIndex(parent, focusNode);
    targetOffset = index >= 0 ? index + 1 : -1;
  }
  if (targetOffset < 0) {
    return;
  }
  if (selection.isCollapsed) {
    selection.collapse(parent, targetOffset);
  } else if (typeof selection.extend === "function") {
    selection.extend(parent, targetOffset);
  }
}
