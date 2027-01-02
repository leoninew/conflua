import { isExternalMember } from "@/domains/room/memberStatusHint";
import { isOptimisticMessage } from "@/domains/room/optimisticMessage";
import { canOpenMemberActivity } from "@/services/memberTerminal";
import type { Delivery, Member, RoomMessage } from "@/services/roomApi";
import type { LiveMemberActivityProgress } from "@/stores/memberActivity";

export type RecipientLiveActivity = {
  stepCount: number;
  startedAt: string;
};

const ACTIVE_DELIVERY_STATUSES = new Set<Delivery["status"]>([
  "pending",
  "submitting",
  "queued",
  "received",
]);

function setAttribution(
  result: Map<string, Map<string, RecipientLiveActivity>>,
  messageId: string,
  memberId: string,
  activity: RecipientLiveActivity,
): void {
  let byMember = result.get(messageId);
  if (!byMember) {
    byMember = new Map<string, RecipientLiveActivity>();
    result.set(messageId, byMember);
  }
  byMember.set(memberId, activity);
}

export function resolveRecipientLiveActivities(params: {
  directMode?: boolean;
  channelId?: string;
  messages: readonly RoomMessage[];
  members: readonly Member[];
  liveProgressBySession: Readonly<Record<string, LiveMemberActivityProgress>>;
}): Map<string, Map<string, RecipientLiveActivity>> {
  const result = new Map<string, Map<string, RecipientLiveActivity>>();
  if (params.directMode || params.messages.length === 0) {
    return result;
  }

  const busyManagedAgents = params.members.filter(
    (member) =>
      member.kind === "agent" &&
      !member.deletedAt &&
      member.presence === "busy" &&
      !isExternalMember(member) &&
      canOpenMemberActivity(member),
  );
  if (busyManagedAgents.length === 0) {
    return result;
  }

  const currentChannelId = params.channelId?.trim() || "";

  for (const member of busyManagedAgents) {
    const sessionKey = member.sessionId?.trim().toLowerCase() ?? "";
    const live = sessionKey ? params.liveProgressBySession[sessionKey] : undefined;

    if (live && currentChannelId && live.channelId && live.channelId !== currentChannelId) {
      continue;
    }

    // 1. Exact turn match via delivery.receivedTurnId / steeredTurnId
    if (live?.isRunning && live.turnId) {
      let bestExact: { message: RoomMessage; delivery: Delivery; index: number } | undefined;
      for (let index = 0; index < params.messages.length; index += 1) {
        const message = params.messages[index]!;
        const matchedDelivery = message.deliveries.find(
          (delivery) =>
            !delivery.deletedAt &&
            delivery.targetMemberId === member.id &&
            (delivery.receivedTurnId === live.turnId || delivery.steeredTurnId === live.turnId),
        );
        if (!matchedDelivery) {
          continue;
        }
        if (
          !bestExact ||
          message.seq > bestExact.message.seq ||
          (message.seq === bestExact.message.seq && index > bestExact.index)
        ) {
          bestExact = { message, delivery: matchedDelivery, index };
        }
      }
      if (bestExact) {
        setAttribution(result, bestExact.message.id, member.id, {
          stepCount: live.stepCount,
          startedAt: live.startedAt || bestExact.delivery.receivedAt || bestExact.message.createdAt,
        });
        continue;
      }
    }

    // 2. Fallback to latest active target message for this member if not yet replied to
    let bestFallback: { message: RoomMessage; delivery?: Delivery; index: number } | undefined;
    for (let index = 0; index < params.messages.length; index += 1) {
      const message = params.messages[index]!;
      const optimistic = isOptimisticMessage(message);
      let matchedDelivery: Delivery | undefined;
      if (optimistic) {
        const targeted =
          message.recipientIds.includes(member.id) ||
          message.mentionedMemberIds.includes(member.id);
        if (!targeted) {
          continue;
        }
      } else {
        matchedDelivery = message.deliveries.find(
          (delivery) =>
            !delivery.deletedAt &&
            delivery.targetMemberId === member.id &&
            ACTIVE_DELIVERY_STATUSES.has(delivery.status),
        );
        if (!matchedDelivery) {
          continue;
        }
      }

      if (
        !bestFallback ||
        message.seq > bestFallback.message.seq ||
        (message.seq === bestFallback.message.seq && index > bestFallback.index)
      ) {
        bestFallback = { message, delivery: matchedDelivery, index };
      }
    }

    if (!bestFallback) {
      continue;
    }

    const fallbackIsOptimistic = isOptimisticMessage(bestFallback.message);
    let hasLaterReply = false;
    for (let index = 0; index < params.messages.length; index += 1) {
      const candidate = params.messages[index]!;
      if (candidate.senderId !== member.id) {
        continue;
      }
      if (fallbackIsOptimistic) {
        if (index > bestFallback.index) {
          hasLaterReply = true;
          break;
        }
      } else if (!isOptimisticMessage(candidate) && candidate.seq > bestFallback.message.seq) {
        hasLaterReply = true;
        break;
      }
    }

    if (hasLaterReply) {
      continue;
    }

    setAttribution(result, bestFallback.message.id, member.id, {
      stepCount: live?.isRunning ? live.stepCount : 0,
      startedAt:
        (live?.isRunning ? live.startedAt : null) ||
        bestFallback.delivery?.receivedAt ||
        bestFallback.message.createdAt,
    });
  }

  return result;
}
