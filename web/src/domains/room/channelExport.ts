import { messageText } from "@/domains/room/inlineSkills";
import { fetchRoomMessages, type Member, type RoomMessage } from "@/services/roomApi";

export const EXPORT_MAX_PAGES = 50;
export const EXPORT_PAGE_LIMIT = 100;

export interface FetchAllChannelMessagesOptions {
  signal?: AbortSignal;
  fetcher?: typeof fetchRoomMessages;
  maxPages?: number;
  pageLimit?: number;
}

export interface ChannelMarkdownExportOptions {
  roomName: string;
  channelName: string;
  exportedAt?: Date;
  messages: readonly RoomMessage[];
  members: readonly Member[];
  truncated?: boolean;
  resolveMemberName?: (memberId: string) => string;
}

/** Page backwards through channel history and return deduplicated messages sorted by `seq` ascending. */
export async function fetchAllChannelMessages(
  roomId: string,
  channelId: string,
  options: FetchAllChannelMessagesOptions = {},
): Promise<{ messages: RoomMessage[]; truncated: boolean }> {
  const fetcher = options.fetcher ?? fetchRoomMessages;
  const maxPages = Math.max(1, options.maxPages ?? EXPORT_MAX_PAGES);
  const pageLimit = Math.max(1, options.pageLimit ?? EXPORT_PAGE_LIMIT);

  const byId = new Map<string, RoomMessage>();
  let beforeSeq: number | undefined;
  let truncated = false;

  for (let pageIndex = 0; pageIndex < maxPages; pageIndex += 1) {
    const page = await fetcher(
      roomId,
      {
        ...(beforeSeq !== undefined ? { beforeSeq } : {}),
        limit: pageLimit,
      },
      options.signal,
      channelId,
    );
    let minSeqInPage = Infinity;
    for (const message of page.messages) {
      byId.set(message.id, message);
      if (message.seq < minSeqInPage) {
        minSeqInPage = message.seq;
      }
    }

    if (!page.hasMore) {
      truncated = false;
      break;
    }

    const candidateCursor =
      typeof page.nextBeforeSeq === "number" && Number.isFinite(page.nextBeforeSeq)
        ? page.nextBeforeSeq
        : Number.isFinite(minSeqInPage) && minSeqInPage > 1
          ? minSeqInPage - 1
          : null;

    if (candidateCursor === null || (beforeSeq !== undefined && candidateCursor >= beforeSeq)) {
      truncated = false;
      break;
    }

    if (pageIndex === maxPages - 1) {
      truncated = true;
      break;
    }

    beforeSeq = candidateCursor;
  }

  const messages = [...byId.values()].sort((a, b) => a.seq - b.seq);
  return { messages, truncated };
}

/** Format channel messages as a structured Markdown transcript. */
export function formatChannelMarkdownExport(options: ChannelMarkdownExportOptions): string {
  const exportedAt = options.exportedAt ?? new Date();
  const memberNames = new Map(options.members.map((member) => [member.id, member.name]));
  const resolveName = (memberId: string, fallback?: string): string =>
    options.resolveMemberName?.(memberId) ?? memberNames.get(memberId) ?? fallback ?? memberId;

  const sorted = [...options.messages].sort((a, b) => a.seq - b.seq);
  const byId = new Map(sorted.map((message) => [message.id, message]));

  const headerLines = [
    `# ${options.roomName} / #${options.channelName}`,
    "",
    `- Exported at: ${exportedAt.toISOString()}`,
    `- Messages: ${sorted.length}`,
  ];
  if (options.truncated) {
    headerLines.push(
      `- Note: History export reached the ${EXPORT_MAX_PAGES}-page limit and includes the latest ${sorted.length} messages.`,
    );
  }

  const sections: string[] = [headerLines.join("\n")];

  for (const message of sorted) {
    const author = resolveName(message.senderId, message.senderName);
    const recipients = (message.recipientIds ?? [])
      .map((id) => `@${resolveName(id)}`)
      .concat((message.groupMentions ?? []).map((group) => `@${group.name}`));
    const uniqueRecipients = [...new Set(recipients)];
    const recipientText = uniqueRecipients.length ? ` (${uniqueRecipients.join(", ")})` : "";

    const lines: string[] = [
      `## #${message.seq} · ${author}${recipientText} · ${message.createdAt}`,
    ];

    if (message.replyToMessageId) {
      const target = byId.get(message.replyToMessageId);
      const replyLabel = target
        ? `#${target.seq} (${resolveName(target.senderId, target.senderName)})`
        : message.replyToMessageId;
      lines.push(`> Reply to ${replyLabel}`);
    }

    const body = messageText(message.content, message.capabilities ?? []);
    if (body) {
      lines.push("", body);
    }

    sections.push(lines.join("\n"));
  }

  return `${sections.join("\n\n")}\n`;
}

/** Format a single message body as a standalone Markdown document. */
export function formatMessageMarkdownExport(
  message: Pick<RoomMessage, "content" | "capabilities">,
): string {
  const body = messageText(message.content, message.capabilities ?? []);
  if (!body) {
    return "";
  }
  return body.endsWith("\n") ? body : `${body}\n`;
}

function sanitizeFilenameSegment(raw: string, fallback: string): string {
  const cleaned = raw
    .trim()
    .replace(/[\\/:*?"<>|\s]+/g, "-")
    .replace(/^[-.]+|[-.]+$/g, "");
  return cleaned || fallback;
}

/** Build a filesystem-safe `.md` filename for channel export. */
export function buildChannelExportFilename(
  roomName: string,
  channelName: string,
  date: Date = new Date(),
): string {
  const year = String(date.getFullYear());
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  const safeRoom = sanitizeFilenameSegment(roomName, "room");
  const safeChannel = sanitizeFilenameSegment(channelName, "channel");
  return `${safeRoom}-${safeChannel}-${year}${month}${day}.md`;
}

/** Build a filesystem-safe `.md` filename for single-message export. */
export function buildMessageExportFilename(
  roomName: string,
  channelName: string,
  seq: number,
  date: Date = new Date(),
): string {
  const year = String(date.getFullYear());
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  const safeRoom = sanitizeFilenameSegment(roomName, "room");
  const safeChannel = sanitizeFilenameSegment(channelName, "channel");
  return `${safeRoom}-${safeChannel}-msg-${seq}-${year}${month}${day}.md`;
}

/** Trigger a UTF-8 `.md` download in browser/WebView environments and revoke the ObjectURL safely. */
export function downloadMarkdownFile(filename: string, content: string): boolean {
  if (
    typeof document === "undefined" ||
    typeof document.createElement !== "function" ||
    !document.body ||
    typeof URL === "undefined" ||
    typeof URL.createObjectURL !== "function"
  ) {
    return false;
  }

  const blob = new Blob([content], { type: "text/markdown;charset=utf-8" });
  const objectUrl = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = objectUrl;
  anchor.download = filename;
  anchor.style.display = "none";

  document.body.appendChild(anchor);
  try {
    anchor.click();
  } finally {
    anchor.remove();
    if (typeof URL.revokeObjectURL === "function") {
      URL.revokeObjectURL(objectUrl);
    }
  }
  return true;
}
