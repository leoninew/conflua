import {
  buildAgentMemberMenuActions,
  buildHumanMemberMenuActions,
  buildSidebarContextMenuItems,
  type MemberMenuActionKey,
  type MemberMenuActionOptions,
} from "@/domains/room/memberSidebarAction";
import { downloadImageInBrowser } from "@/services/capacitorShellMedia";
import type { ContextMenuItem } from "@/services/contextMenu";
import type { Member, RoomMessage } from "@/services/roomApi";

const SAFE_EXTERNAL_PROTOCOLS = new Set(["http:", "https:", "mailto:"]);
const SAFE_IMAGE_PROTOCOLS = new Set(["http:", "https:", "blob:"]);

export interface WorkspaceFileLinkPayload {
  path: string;
  line?: number;
  column?: number;
}

export type MessageContextHit =
  | { kind: "member"; memberId: string }
  | { kind: "selection"; text: string }
  | { kind: "code"; code: string }
  | { kind: "workspace-file"; path: string; line?: number; column?: number }
  | { kind: "link"; url: string }
  | { kind: "image"; src: string; alt: string; element: HTMLImageElement }
  | { kind: "message" };

interface ClosestCapableElement {
  closest: (selector: string) => Element | null;
  contains?: (node: Node | null) => boolean;
  querySelector?: (selector: string) => Element | null;
  getAttribute?: (name: string) => string | null;
  dataset?: Record<string, string | undefined>;
}

function isObjectRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object";
}

export function normalizeTargetElement(target: EventTarget | null | undefined): Element | null {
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

function isNodeInside(container: Element | null, node: Node | null | undefined): boolean {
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

function readAttr(el: Element, dataKey: string, attrName: string): string | undefined {
  const datasetValue = (el as unknown as ClosestCapableElement).dataset?.[dataKey];
  if (typeof datasetValue === "string" && datasetValue.length > 0) {
    return datasetValue;
  }
  if (typeof el.getAttribute === "function") {
    const attrValue = el.getAttribute(attrName);
    if (typeof attrValue === "string" && attrValue.length > 0) {
      return attrValue;
    }
  }
  return undefined;
}

function parsePositiveInt(raw: string | undefined): number | undefined {
  if (!raw) {
    return undefined;
  }
  const value = Number(raw);
  return Number.isInteger(value) && value >= 1 ? value : undefined;
}

export function sanitizeSafeExternalUrl(rawHref: string | null | undefined): string | null {
  if (typeof rawHref !== "string") {
    return null;
  }
  const trimmed = rawHref.trim();
  if (!trimmed) {
    return null;
  }
  const base =
    typeof window !== "undefined" && typeof window.location?.href === "string"
      ? window.location.href
      : "http://localhost";
  try {
    const parsed = new URL(trimmed, base);
    if (!SAFE_EXTERNAL_PROTOCOLS.has(parsed.protocol)) {
      return null;
    }
    return parsed.protocol === "mailto:" ? trimmed : parsed.href;
  } catch {
    return null;
  }
}

export function snapshotSelectionWithinElement(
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
  if (hasAnchor && !isNodeInside(container, anchorNode)) {
    return "";
  }
  if (hasFocus && !isNodeInside(container, focusNode)) {
    return "";
  }
  return text;
}

function isSelectionInsideElement(
  selection: Selection | null | undefined,
  element: Element,
): boolean {
  if (!selection || selection.isCollapsed === true) {
    return false;
  }
  const text = typeof selection.toString === "function" ? selection.toString().trim() : "";
  if (!text) {
    return false;
  }
  return isNodeInside(element, selection.anchorNode) || isNodeInside(element, selection.focusNode);
}

export function resolveMessageContextHit(params: {
  target: EventTarget | null | undefined;
  articleEl: Element | null;
  selection?: Selection | null;
  workspaceLinksEnabled?: boolean;
}): MessageContextHit {
  const targetEl = normalizeTargetElement(params.target);
  const articleEl = params.articleEl;
  const selectionText = snapshotSelectionWithinElement(params.selection, articleEl);

  // ① 消息头成员按钮（若选区正在该按钮内部拖选，则让位于选区复制）
  if (targetEl && typeof targetEl.closest === "function") {
    const memberBtn = targetEl.closest("[data-member-action-id]");
    if (memberBtn && (!articleEl || isNodeInside(articleEl, memberBtn as unknown as Node))) {
      const memberId = readAttr(memberBtn, "memberActionId", "data-member-action-id");
      if (memberId && !isSelectionInsideElement(params.selection, memberBtn)) {
        return { kind: "member", memberId };
      }
    }
  }

  // ② 非空文本选区（同步快照并校验归属当前消息卡片）
  if (selectionText) {
    return { kind: "selection", text: selectionText };
  }

  if (!targetEl || typeof targetEl.closest !== "function") {
    return { kind: "message" };
  }

  // ③ 代码块
  const codeBlock = targetEl.closest(".message-code-block");
  if (codeBlock && (!articleEl || isNodeInside(articleEl, codeBlock as unknown as Node))) {
    const codeText = codeBlock.querySelector?.("pre code")?.textContent ?? "";
    if (codeText.length > 0) {
      return { kind: "code", code: codeText };
    }
  }

  // ④ 工作区文件路径链接
  if (params.workspaceLinksEnabled !== false) {
    const fileLink = targetEl.closest("[data-workspace-file-path]");
    if (fileLink && (!articleEl || isNodeInside(articleEl, fileLink as unknown as Node))) {
      const path = readAttr(fileLink, "workspaceFilePath", "data-workspace-file-path");
      if (path) {
        const line = parsePositiveInt(
          readAttr(fileLink, "workspaceFileLine", "data-workspace-file-line"),
        );
        const column = parsePositiveInt(
          readAttr(fileLink, "workspaceFileColumn", "data-workspace-file-column"),
        );
        return {
          kind: "workspace-file",
          path,
          ...(line !== undefined ? { line } : {}),
          ...(column !== undefined ? { column } : {}),
        };
      }
    }
  }

  // ⑤ 安全外链（仅 http:/https:/mailto:，排除工作区文件链接）
  const anchor = targetEl.closest("a[href]");
  if (anchor && (!articleEl || isNodeInside(articleEl, anchor as unknown as Node))) {
    const isWorkspaceFile = Boolean(
      readAttr(anchor, "workspaceFilePath", "data-workspace-file-path"),
    );
    if (!isWorkspaceFile) {
      const safeUrl = sanitizeSafeExternalUrl(anchor.getAttribute?.("href"));
      if (safeUrl) {
        return { kind: "link", url: safeUrl };
      }
    }
  }

  // ⑥ 非隐藏态消息图片
  const img = targetEl.closest(".message-image-frame img");
  if (img && (!articleEl || isNodeInside(articleEl, img as unknown as Node))) {
    const imageEl = img as HTMLImageElement;
    const src = imageEl.currentSrc || imageEl.src || img.getAttribute?.("src") || "";
    if (!imageEl.hidden && src) {
      return {
        kind: "image",
        src,
        alt: imageEl.alt || img.getAttribute?.("alt") || "",
        element: imageEl,
      };
    }
  }

  // ⑦ 消息卡片常规区
  return { kind: "message" };
}

export interface MessageContextMenuCallbacks {
  copySelection: (text: string) => void | Promise<void>;
  copyCode: (code: string) => void | Promise<void>;
  copyPath: (path: string) => void | Promise<void>;
  copyUrl: (url: string) => void | Promise<void>;
  copyImageUrl: (src: string) => void | Promise<void>;
  openWorkspaceFile: (payload: WorkspaceFileLinkPayload) => void;
  openWorkspaceFileExternal: (payload: WorkspaceFileLinkPayload) => void;
  openExternalLink: (url: string) => void;
  viewFullImage: (element: HTMLImageElement, src: string, alt: string) => void;
  downloadImage: (src: string, alt: string) => void | Promise<void>;
  reply: (message: RoomMessage) => void;
  copyMessage: (message: RoomMessage) => void | Promise<void>;
  toggleSpeak: (message: RoomMessage) => void;
  viewDetails: (message: RoomMessage) => void;
  copyLink: (message: RoomMessage) => void | Promise<void>;
  exportMessage: (message: RoomMessage) => void;
  toggleCollapse: (messageId: string) => void;
  deleteMessage: (message: RoomMessage) => void;
  onMemberAction: (key: MemberMenuActionKey, member: Member) => void;
}

export interface BuildMessageContextMenuItemsParams {
  hit: MessageContextHit;
  message: RoomMessage;
  isOptimistic: boolean;
  readonly: boolean;
  directMode?: boolean;
  showDirectFilterAction?: boolean;
  showDetailsAction?: boolean;
  showDeleteAction?: boolean;
  busy: boolean;
  speechSupported: boolean;
  isSpeaking: boolean;
  showCollapseToggle: boolean;
  isCollapsed: boolean;
  canOpenLocalActions: boolean;
  targetMember?: Member;
  memberActionOptions?: MemberMenuActionOptions;
  t: (key: string) => string;
  callbacks: MessageContextMenuCallbacks;
}

function buildCoreMessageItems(
  params: Pick<
    BuildMessageContextMenuItemsParams,
    "message" | "readonly" | "showDetailsAction" | "t" | "callbacks"
  >,
): ContextMenuItem[] {
  const items: ContextMenuItem[] = [];
  if (!params.readonly) {
    items.push({
      id: "reply",
      label: params.t("timeline.reply"),
      icon: "reply",
      onSelect: () => params.callbacks.reply(params.message),
    });
  }
  if (params.showDetailsAction !== false) {
    items.push({
      id: "view-details",
      label: params.t("timeline.view"),
      icon: "info",
      onSelect: () => params.callbacks.viewDetails(params.message),
    });
  }
  items.push({
    id: "copy-link",
    label: params.t("timeline.copyLink"),
    icon: "link",
    onSelect: () => params.callbacks.copyLink(params.message),
  });
  return items;
}

export function buildMessageContextMenuItems(
  params: BuildMessageContextMenuItemsParams,
): ContextMenuItem[] {
  const { hit, message, isOptimistic, readonly, busy, t, callbacks } = params;

  // ① 消息头成员菜单（乐观消息不提供成员管理）
  if (hit.kind === "member") {
    if (isOptimistic || !params.targetMember) {
      return [];
    }
    const targetMember = params.targetMember;
    if (targetMember.kind === "human") {
      return buildSidebarContextMenuItems(buildHumanMemberMenuActions(), t, (key) =>
        callbacks.onMemberAction(key, targetMember),
      );
    }
    if (targetMember.kind === "agent" && !targetMember.deletedAt) {
      const entries = buildAgentMemberMenuActions(targetMember, {
        ...params.memberActionOptions,
        readonly,
      });
      const filteredEntries = params.directMode
        ? entries.filter(
            (entry) =>
              entry.kind !== "separator" &&
              (entry.key === "activity" ||
                (entry.key === "filterMessages" && params.showDirectFilterAction !== false)),
          )
        : entries;
      if (filteredEntries.length === 0) {
        return [];
      }
      return buildSidebarContextMenuItems(filteredEntries, t, (key) =>
        callbacks.onMemberAction(key, targetMember),
      );
    }
    return buildMessageContextMenuItems({ ...params, hit: { kind: "message" } });
  }

  // ②–⑥ 上下文优先项
  if (hit.kind === "selection") {
    const items: ContextMenuItem[] = [
      {
        id: "copy-selection",
        label: t("timeline.copySelection"),
        icon: "copy",
        onSelect: () => callbacks.copySelection(hit.text),
      },
    ];
    if (!isOptimistic) {
      items.push({ kind: "separator" }, ...buildCoreMessageItems(params));
    }
    return items;
  }

  if (hit.kind === "code") {
    const items: ContextMenuItem[] = [
      {
        id: "copy-code",
        label: t("timeline.copyCodeBlock"),
        icon: "copy",
        onSelect: () => callbacks.copyCode(hit.code),
      },
    ];
    if (!isOptimistic) {
      items.push({ kind: "separator" }, ...buildCoreMessageItems(params));
    }
    return items;
  }

  if (hit.kind === "workspace-file") {
    const payload: WorkspaceFileLinkPayload = {
      path: hit.path,
      ...(hit.line !== undefined ? { line: hit.line } : {}),
      ...(hit.column !== undefined ? { column: hit.column } : {}),
    };
    const items: ContextMenuItem[] = [];
    if (!isOptimistic) {
      items.push({
        id: "open-file-view",
        label: t("timeline.openInFileView"),
        icon: "file-text",
        onSelect: () => callbacks.openWorkspaceFile(payload),
      });
    }
    items.push({
      id: "copy-path",
      label: t("timeline.copyPath"),
      icon: "copy",
      onSelect: () => callbacks.copyPath(hit.path),
    });
    if (!isOptimistic && params.canOpenLocalActions) {
      items.push({
        id: "open-editor",
        label: t("externalEditor.openAction"),
        icon: "external-link",
        onSelect: () => callbacks.openWorkspaceFileExternal(payload),
      });
    }
    if (!isOptimistic) {
      items.push({ kind: "separator" }, ...buildCoreMessageItems(params));
    }
    return items;
  }

  if (hit.kind === "link") {
    const items: ContextMenuItem[] = [
      {
        id: "open-link",
        label: t("timeline.openLink"),
        icon: "external-link",
        onSelect: () => callbacks.openExternalLink(hit.url),
      },
      {
        id: "copy-url",
        label: t("timeline.copyUrl"),
        icon: "link",
        onSelect: () => callbacks.copyUrl(hit.url),
      },
    ];
    if (!isOptimistic) {
      items.push({ kind: "separator" }, ...buildCoreMessageItems(params));
    }
    return items;
  }

  if (hit.kind === "image") {
    const items: ContextMenuItem[] = [
      {
        id: "view-full-image",
        label: t("timeline.viewFullImage"),
        icon: "zoom-in",
        onSelect: () => callbacks.viewFullImage(hit.element, hit.src, hit.alt),
      },
      {
        id: "download-image",
        label: t("timeline.downloadImage"),
        icon: "download",
        onSelect: () => callbacks.downloadImage(hit.src, hit.alt),
      },
      {
        id: "copy-image-url",
        label: t("timeline.copyImageUrl"),
        icon: "link",
        onSelect: () => callbacks.copyImageUrl(hit.src),
      },
    ];
    if (!isOptimistic) {
      items.push({ kind: "separator" }, ...buildCoreMessageItems(params));
    }
    return items;
  }

  // ⑦ 常规消息卡片区：乐观发送中消息禁止写/删除/导出操作
  if (isOptimistic) {
    return [
      {
        id: "copy",
        label: t("timeline.copy"),
        icon: "copy",
        onSelect: () => callbacks.copyMessage(message),
      },
    ];
  }

  const items: ContextMenuItem[] = [];
  if (!readonly) {
    items.push({
      id: "reply",
      label: t("timeline.reply"),
      icon: "reply",
      onSelect: () => callbacks.reply(message),
    });
  }
  items.push({
    id: "copy",
    label: t("timeline.copy"),
    icon: "copy",
    onSelect: () => callbacks.copyMessage(message),
  });
  if (params.speechSupported) {
    items.push({
      id: "toggle-speak",
      label: params.isSpeaking ? t("timeline.stopSpeak") : t("timeline.speak"),
      icon: params.isSpeaking ? "stop" : "volume",
      onSelect: () => callbacks.toggleSpeak(message),
    });
  }
  items.push({ kind: "separator" });
  if (params.showDetailsAction !== false) {
    items.push({
      id: "view-details",
      label: t("timeline.view"),
      icon: "info",
      onSelect: () => callbacks.viewDetails(message),
    });
  }
  items.push(
    {
      id: "copy-link",
      label: t("timeline.copyLink"),
      icon: "link",
      onSelect: () => callbacks.copyLink(message),
    },
    {
      id: "export-message",
      label: t("channel.exportMarkdown"),
      icon: "download",
      disabled: busy,
      onSelect: () => callbacks.exportMessage(message),
    },
  );
  if (params.showCollapseToggle) {
    items.push({
      id: "toggle-collapse",
      label: params.isCollapsed ? t("timeline.expandMessage") : t("timeline.collapseMessage"),
      icon: params.isCollapsed ? "chevrons-up-down" : "chevrons-down-up",
      onSelect: () => callbacks.toggleCollapse(message.id),
    });
  }
  if (!readonly && params.showDeleteAction !== false) {
    items.push(
      { kind: "separator" },
      {
        id: "delete-message",
        label: t("common.delete"),
        icon: "trash",
        tone: "destructive",
        disabled: busy,
        onSelect: () => callbacks.deleteMessage(message),
      },
    );
  }
  return items;
}

export function buildSearchResultContextMenuItems(params: {
  t: (key: string) => string;
  onViewContext: () => void;
  onCopyContent: () => void | Promise<void>;
  onCopyLink: () => void | Promise<void>;
}): ContextMenuItem[] {
  return [
    {
      id: "view-context",
      label: params.t("room.viewContext"),
      icon: "fit-view",
      onSelect: params.onViewContext,
    },
    {
      id: "copy-content",
      label: params.t("timeline.copyMessageContent"),
      icon: "copy",
      onSelect: params.onCopyContent,
    },
    {
      id: "copy-link",
      label: params.t("timeline.copyLink"),
      icon: "link",
      onSelect: params.onCopyLink,
    },
  ];
}

export function openSafeExternalLink(url: string): void {
  const safeUrl = sanitizeSafeExternalUrl(url);
  if (!safeUrl || typeof window === "undefined" || typeof window.open !== "function") {
    return;
  }
  window.open(safeUrl, "_blank", "noopener,noreferrer");
}

function isSafeImageDownloadUrl(rawSrc: string): boolean {
  const trimmed = rawSrc.trim();
  if (!trimmed) {
    return false;
  }
  if (/^data:image\//i.test(trimmed)) {
    return true;
  }
  const base =
    typeof window !== "undefined" && typeof window.location?.href === "string"
      ? window.location.href
      : "http://localhost";
  try {
    const parsed = new URL(trimmed, base);
    return SAFE_IMAGE_PROTOCOLS.has(parsed.protocol);
  } catch {
    return false;
  }
}

export async function downloadSafeMessageImage(src: string, fallbackName?: string): Promise<void> {
  if (!isSafeImageDownloadUrl(src)) {
    throw new Error("Unsupported image URL.");
  }
  try {
    await downloadImageInBrowser(src, fallbackName);
  } catch {
    if (typeof document === "undefined" || typeof document.createElement !== "function") {
      throw new Error("Download unavailable.");
    }
    const anchor = document.createElement("a");
    anchor.href = src;
    anchor.download = fallbackName?.trim() || "image";
    anchor.rel = "noopener noreferrer";
    anchor.style.display = "none";
    document.body?.appendChild(anchor);
    try {
      anchor.click();
    } finally {
      anchor.remove?.();
    }
  }
}
