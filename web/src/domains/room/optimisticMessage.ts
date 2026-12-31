import { createComposerRouting } from "@/domains/room/composerRecipients";
import type { Member, MemberGroup, MessageDraft, RoomMessage } from "@/services/roomApi";

export const OPTIMISTIC_MESSAGE_PREFIX = "optimistic:";

export function optimisticMessageId(publicationId: string): string {
  return `${OPTIMISTIC_MESSAGE_PREFIX}${publicationId}`;
}

export function isOptimisticMessageId(id: string | null | undefined): boolean {
  return typeof id === "string" && id.startsWith(OPTIMISTIC_MESSAGE_PREFIX);
}

export function isOptimisticMessage(message: Pick<RoomMessage, "id"> | null | undefined): boolean {
  return isOptimisticMessageId(message?.id);
}

export function findLastConfirmedMessage(
  messages: readonly RoomMessage[],
): RoomMessage | undefined {
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    const candidate = messages[index];
    if (candidate && !isOptimisticMessage(candidate)) {
      return candidate;
    }
  }
  return undefined;
}

export function lastConfirmedSeq(messages: readonly RoomMessage[]): number {
  return findLastConfirmedMessage(messages)?.seq ?? 0;
}

export function buildOptimisticMessage(options: {
  publicationId: string;
  draft: MessageDraft;
  members: readonly Member[];
  groups: readonly MemberGroup[];
  fallbackSenderName: string;
  seq: number;
  createdAt?: string;
}): RoomMessage {
  const human =
    options.members.find((member) => member.kind === "human" && !member.deletedAt) ??
    options.members.find((member) => member.kind === "human");
  const routing = createComposerRouting(options.members, options.groups).resolve(options.draft);
  const recipientIds = routing.recipientIds.length
    ? routing.recipientIds
    : [...options.draft.mentionedMemberIds];

  return {
    id: optimisticMessageId(options.publicationId),
    publicationId: options.publicationId,
    seq: options.seq,
    senderId: human?.id ?? "human",
    senderName: human?.name || options.fallbackSenderName,
    content: options.draft.content,
    ...(options.draft.capabilities?.length
      ? { capabilities: options.draft.capabilities.map((capability) => ({ ...capability })) }
      : {}),
    mentionedMemberIds: [...options.draft.mentionedMemberIds],
    ...(options.draft.mentionedGroupIds?.length
      ? { mentionedGroupIds: [...options.draft.mentionedGroupIds] }
      : {}),
    recipientIds,
    replyToMessageId: options.draft.replyToMessageId ?? null,
    createdAt: options.createdAt ?? new Date().toISOString(),
    deliveries: [],
  };
}
