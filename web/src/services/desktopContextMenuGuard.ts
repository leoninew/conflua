import { isAndroidShell } from "@/services/capacitorShell";
import { CONTEXT_MENU_HOST_SELECTOR } from "@/services/contextMenu";
import { isDesktopShell } from "@/services/remoteContext";

export interface DesktopContextMenuGuardOptions {
  isDesktop?: boolean;
  isDev?: boolean;
  isAndroid?: boolean;
  isMobile?: boolean;
  isCoarsePointer?: boolean;
  getSelection?: () => Selection | null;
}

const EDITABLE_SELECTOR =
  'input, textarea, .ProseMirror, [contenteditable]:not([contenteditable="false"])';

function matchesMedia(query: string): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return false;
  }
  return Boolean(window.matchMedia(query)?.matches);
}

function isObjectRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object";
}

function resolveElementFromTarget(target: EventTarget | null | undefined): Element | null {
  if (!isObjectRecord(target)) {
    return null;
  }
  if (typeof target.closest === "function") {
    return target as unknown as Element;
  }
  const parent = target.parentElement;
  if (isObjectRecord(parent) && typeof parent.closest === "function") {
    return parent as unknown as Element;
  }
  return null;
}

function isEditableTarget(target: Element | null): boolean {
  if (!target) {
    return false;
  }
  if ((target as HTMLElement).isContentEditable === true) {
    return true;
  }
  if (typeof target.closest === "function" && target.closest(EDITABLE_SELECTOR) !== null) {
    return true;
  }
  return false;
}

function isNodeRelatedToTarget(target: Element, node: Node | null | undefined): boolean {
  if (!node) {
    return false;
  }
  if (node === (target as unknown as Node)) {
    return true;
  }
  if (typeof target.contains === "function" && target.contains(node)) {
    return true;
  }
  if (typeof (node as Element).contains === "function" && (node as Element).contains(target)) {
    return true;
  }
  return false;
}

function selectionMatchesTarget(selection: Selection, target: Element | null): boolean {
  if (!target) {
    return false;
  }
  if (
    typeof selection.rangeCount === "number" &&
    selection.rangeCount > 0 &&
    typeof selection.getRangeAt === "function"
  ) {
    for (let index = 0; index < selection.rangeCount; index += 1) {
      const range = selection.getRangeAt(index);
      if (!range || typeof range.intersectsNode !== "function") {
        continue;
      }
      try {
        if (range.intersectsNode(target)) {
          return true;
        }
      } catch {
        // 忽略跨文档或已分离节点导致的 DOMException。
      }
    }
  }
  if (typeof selection.containsNode === "function") {
    try {
      if (selection.containsNode(target, true)) {
        return true;
      }
    } catch {
      // 忽略已分离节点。
    }
  }
  return (
    isNodeRelatedToTarget(target, selection.anchorNode) ||
    isNodeRelatedToTarget(target, selection.focusNode)
  );
}

function defaultGetSelection(): Selection | null {
  if (typeof window === "undefined" || typeof window.getSelection !== "function") {
    return null;
  }
  return window.getSelection();
}

export function shouldAllowNativeContextMenu(
  event: Pick<MouseEvent, "target" | "defaultPrevented" | "shiftKey">,
  options?: DesktopContextMenuGuardOptions,
): boolean {
  const isDesktop = options?.isDesktop ?? isDesktopShell();
  if (!isDesktop) {
    return true;
  }
  const isAndroid = options?.isAndroid ?? isAndroidShell();
  if (isAndroid) {
    return true;
  }
  const isMobile = options?.isMobile ?? matchesMedia("(max-width: 720px)");
  if (isMobile) {
    return true;
  }
  const isCoarsePointer = options?.isCoarsePointer ?? matchesMedia("(pointer: coarse)");
  if (isCoarsePointer) {
    return true;
  }
  if (event.defaultPrevented) {
    return true;
  }
  const isDev = options?.isDev ?? Boolean(import.meta.env.DEV);
  if (isDev || event.shiftKey) {
    return true;
  }

  const target = resolveElementFromTarget(event.target);
  if (target && typeof target.closest === "function") {
    if (target.closest(CONTEXT_MENU_HOST_SELECTOR) !== null) {
      return true;
    }
    if (target.closest(".monaco-editor") !== null) {
      return true;
    }
  }
  if (isEditableTarget(target)) {
    return true;
  }

  const getSelection = options?.getSelection ?? defaultGetSelection;
  const selection = getSelection();
  if (selection && selection.isCollapsed !== true && selection.toString().trim().length > 0) {
    if (selectionMatchesTarget(selection, target)) {
      return true;
    }
  }

  return false;
}

export function initDesktopContextMenuGuard(options?: DesktopContextMenuGuardOptions): () => void {
  if (typeof window === "undefined" || typeof window.addEventListener !== "function") {
    return () => undefined;
  }
  const handleContextMenu = (event: MouseEvent): void => {
    if (!shouldAllowNativeContextMenu(event, options)) {
      event.preventDefault();
    }
  };
  // 冒泡阶段监听，确保组件级自定义右键先执行并标记 defaultPrevented。
  window.addEventListener("contextmenu", handleContextMenu);
  return () => {
    window.removeEventListener("contextmenu", handleContextMenu);
  };
}
