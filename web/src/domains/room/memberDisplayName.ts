import { useI18n } from "vue-i18n";

import type { MessageDescriptor } from "@/i18n";
import {
  DEFAULT_SESSION_NAME_MAX_LENGTH,
  normalizeSessionNameMaxLength,
} from "@/services/appInfoApi";
import type { Member, MemberGroup, Session, UpdateMember } from "@/services/roomApi";
import { usePreferencesStore } from "@/stores/preferences";

export const MEMBER_NAME_DISPLAY_MAX_LENGTH = DEFAULT_SESSION_NAME_MAX_LENGTH;

export type LinkedMemberSession = Pick<Session, "id" | "name" | "runtime" | "canRename">;

export function hasWhitespace(value: string): boolean {
  return /\s/.test(value);
}

export function truncateMemberName(
  name: string,
  maxLength = MEMBER_NAME_DISPLAY_MAX_LENGTH,
): string {
  if (maxLength <= 0) {
    return "";
  }
  const characters = Array.from(name);
  return characters.length > maxLength ? `${characters.slice(0, maxLength).join("")}…` : name;
}

export function memberDisplayName(
  member: (Pick<Member, "name"> & Partial<Pick<Member, "kind">>) | undefined,
  fallback: string,
  humanLabel: string,
): string {
  return member?.kind === "human" ? humanLabel : (member?.name ?? fallback);
}

export function useMemberDisplayName() {
  const { t } = useI18n();
  const preferences = usePreferencesStore();
  return (member: Parameters<typeof memberDisplayName>[0], fallback: string): string =>
    memberDisplayName(member, fallback, preferences.userName || t("member.you"));
}

export function canEditMemberSessionName(
  member: Pick<Member, "sessionId"> | null | undefined,
  linkedSession: LinkedMemberSession | null | undefined,
): boolean {
  if (!member?.sessionId || !linkedSession) {
    return false;
  }
  return linkedSession.canRename ?? linkedSession.runtime === "codex";
}

export function validateMemberName(value: string): MessageDescriptor | null {
  const trimmed = value.trim();
  if (!trimmed) {
    return { key: "validation.name" };
  }
  if (hasWhitespace(trimmed)) {
    return { key: "validation.memberNameNoWhitespace" };
  }
  return null;
}

export function validateMemberSessionName(
  value: string,
  original: string,
  canEdit: boolean,
  maxLength?: number,
): MessageDescriptor | null {
  if (!canEdit) {
    return null;
  }
  const trimmed = value.trim();
  if (trimmed === original.trim()) {
    return null;
  }
  if (!trimmed) {
    return { key: "validation.sessionName" };
  }
  const limit = normalizeSessionNameMaxLength(maxLength);
  if (Array.from(trimmed).length > limit) {
    return { key: "validation.sessionNameTooLong", params: { max: limit } };
  }
  return null;
}

export type MemberEditValidationResult = {
  errors: Record<string, MessageDescriptor>;
  invalidGroup: boolean;
  request: UpdateMember | null;
};

export function validateMemberEditSubmission(input: {
  name: string;
  groupId: string | null;
  originalGroupId: string | null;
  groups?: Pick<MemberGroup, "id">[];
  sessionName: string;
  originalSessionName: string;
  canEditSessionName: boolean;
  sessionNameMaxLength?: number;
}): MemberEditValidationResult {
  const errors: Record<string, MessageDescriptor> = {};
  const nameError = validateMemberName(input.name);
  if (nameError) {
    errors.name = nameError;
  }
  const sessionNameError = validateMemberSessionName(
    input.sessionName,
    input.originalSessionName,
    input.canEditSessionName,
    input.sessionNameMaxLength,
  );
  if (sessionNameError) {
    errors.sessionName = sessionNameError;
  }
  const groupChanged = input.groupId !== input.originalGroupId;
  const invalidGroup =
    groupChanged && input.groupId !== null && !input.groups?.some(({ id }) => id === input.groupId);

  if (Object.keys(errors).length > 0 || invalidGroup) {
    return { errors, invalidGroup, request: null };
  }

  const trimmedSessionName = input.sessionName.trim();
  const sessionNameChanged =
    input.canEditSessionName && trimmedSessionName !== input.originalSessionName.trim();

  return {
    errors,
    invalidGroup: false,
    request: {
      name: input.name.trim(),
      ...(groupChanged ? { groupId: input.groupId } : {}),
      ...(sessionNameChanged ? { sessionName: trimmedSessionName } : {}),
    },
  };
}
