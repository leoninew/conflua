import { watch, type WatchStopHandle } from "vue";

export interface DocumentTitleInput {
  roomName?: string;
  pageTitle?: string;
  hasUnread: boolean;
  appName?: string;
}

/** Formats the dynamic browser document title with optional unread dot prefix. */
export function formatDocumentTitle({
  roomName,
  pageTitle,
  hasUnread,
  appName = "Conflua",
}: DocumentTitleInput): string {
  const app = appName.trim() || "Conflua";
  const prefix = hasUnread ? "(•) " : "";
  const room = roomName?.trim();
  if (room) {
    return `${prefix}${room} · ${app}`;
  }
  const page = pageTitle?.trim();
  if (page) {
    return `${prefix}${page} · ${app}`;
  }
  return `${prefix}${app}`;
}

/** Synchronizes document.title reactively from a title source getter; safely no-ops without DOM. */
export function useDocumentTitle(source: () => DocumentTitleInput): WatchStopHandle {
  return watch(
    () => formatDocumentTitle(source()),
    (title) => {
      if (typeof document !== "undefined") {
        document.title = title;
      }
    },
    { immediate: true },
  );
}
