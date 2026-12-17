import { groupSubtreeIds } from "@/domains/room/memberTree";
import type { Member, MemberGroup, MessageDraft } from "@/services/roomApi";

type Targets = Pick<MessageDraft, "mentionedMemberIds" | "mentionedGroupIds">;

function isComposerRecipient(member: Member): boolean {
  return member.kind === "agent" && !member.deletedAt && Boolean(member.sessionId);
}

export function toggleRecipientClick(
  currentIds: readonly string[],
  memberId: string,
  options?: { multiSelect?: boolean },
): string[] {
  const isSelected = currentIds.includes(memberId);
  if (options?.multiSelect) {
    return isSelected ? currentIds.filter((id) => id !== memberId) : [...currentIds, memberId];
  }
  if (isSelected && currentIds.length === 1) {
    return [];
  }
  return [memberId];
}

export function createComposerRouting(members: readonly Member[], groups: readonly MemberGroup[]) {
  const eligibleMembers = members.filter(isComposerRecipient);
  const eligibleIds = new Set(eligibleMembers.map(({ id }) => id));
  const groupIds = new Set(groups.map(({ id }) => id));

  function membersInGroups(roots: readonly string[]): string[] {
    if (!roots.length) {
      return [];
    }
    const subtree = groupSubtreeIds(groups, roots);
    return eligibleMembers.flatMap(({ id, groupId }) =>
      groupId && subtree.has(groupId) ? [id] : [],
    );
  }

  function resolve(targets: Targets) {
    const mentionedMemberIds = targets.mentionedMemberIds.filter((id) => eligibleIds.has(id));
    const mentionedGroupIds = (targets.mentionedGroupIds ?? []).filter((id) => groupIds.has(id));
    const recipientIds = [
      ...new Set([...mentionedMemberIds, ...membersInGroups(mentionedGroupIds)]),
    ];
    return { mentionedMemberIds, mentionedGroupIds, recipientIds };
  }

  function editMembers(targets: Targets, selectedIds: readonly string[]) {
    const selected = new Set(selectedIds.filter((id) => eligibleIds.has(id)));
    const mentionedGroupIds = (targets.mentionedGroupIds ?? []).filter((id) => {
      if (!groupIds.has(id)) {
        return false;
      }
      const groupMembers = membersInGroups([id]);
      return groupMembers.length > 0 && groupMembers.every((memberId) => selected.has(memberId));
    });
    const covered = new Set(membersInGroups(mentionedGroupIds));
    const direct = new Set(targets.mentionedMemberIds);
    const mentionedMemberIds = [...selected].filter((id) => direct.has(id) || !covered.has(id));
    return { mentionedMemberIds, mentionedGroupIds };
  }

  function defaultSenderTarget(targets: Targets, senderId: string): Targets | undefined {
    if (resolve(targets).recipientIds.length > 0 || !eligibleIds.has(senderId)) {
      return undefined;
    }
    return { mentionedMemberIds: [senderId], mentionedGroupIds: [] };
  }

  return { eligibleMembers, eligibleIds, resolve, editMembers, defaultSenderTarget };
}
