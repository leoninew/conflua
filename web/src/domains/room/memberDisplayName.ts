import { useI18n } from "vue-i18n";

import type { MessageDescriptor } from "@/i18n";
import {
  DEFAULT_SESSION_NAME_MAX_LENGTH,
  normalizeSessionNameMaxLength,
} from "@/services/appInfoApi";
import type { Channel } from "@/services/channelApi";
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

export type MigratableChannel = Pick<
  Channel,
  "id" | "name" | "workingPath" | "workingPathKey" | "isDefault" | "status" | "archivedAt"
> & { roomId?: string };

function resolvePathSegments(pathBody: string): string {
  const segments: string[] = [];
  for (const part of pathBody.split("/")) {
    if (!part || part === ".") {
      continue;
    }
    if (part === "..") {
      segments.pop();
      continue;
    }
    segments.push(part);
  }
  return segments.join("/");
}

export function normalizeWorkingDirectory(value: string | null | undefined): string {
  const trimmed = value?.trim() ?? "";
  if (!trimmed) {
    return "";
  }
  const windowsDrive = /^([a-zA-Z]):(.*)$/.exec(trimmed);
  if (windowsDrive) {
    const drive = windowsDrive[1].toLowerCase();
    const rest = resolvePathSegments(windowsDrive[2].replace(/\\/g, "/")).toLowerCase();
    return rest ? `${drive}:/${rest}` : `${drive}:/`;
  }
  const uncMatch = /^(?:\\\\|\/\/)([^\\/]+)[\\/]([^\\/]+)(.*)$/.exec(trimmed);
  if (uncMatch) {
    const host = uncMatch[1].toLowerCase();
    const share = uncMatch[2].toLowerCase();
    const rest = resolvePathSegments(uncMatch[3].replace(/\\/g, "/")).toLowerCase();
    return rest ? `//${host}/${share}/${rest}` : `//${host}/${share}`;
  }
  if (trimmed.startsWith("/")) {
    const rest = resolvePathSegments(trimmed);
    return rest ? `/${rest}` : "/";
  }
  return resolvePathSegments(trimmed.replace(/\\/g, "/"));
}

export function isSameWorkingDirectory(
  left: string | null | undefined,
  right: string | null | undefined,
): boolean {
  const normalizedLeft = normalizeWorkingDirectory(left);
  const normalizedRight = normalizeWorkingDirectory(right);
  return Boolean(normalizedLeft && normalizedRight && normalizedLeft === normalizedRight);
}

export function filterMigratableChannels<T extends MigratableChannel>(input: {
  channels: readonly T[];
  currentChannelId?: string | null;
  currentWorkingPath?: string | null;
  currentRoomId?: string | null;
}): T[] {
  const currentId = input.currentChannelId?.trim() || null;
  const currentChannel = currentId
    ? input.channels.find((channel) => channel.id === currentId)
    : undefined;
  const baseRoomId = input.currentRoomId?.trim() || currentChannel?.roomId?.trim() || null;
  const baseWorkingPath = input.currentWorkingPath?.trim() || currentChannel?.workingPath || "";
  const baseNormalizedPath = normalizeWorkingDirectory(baseWorkingPath);
  const basePathKey = currentChannel?.workingPathKey?.trim() || "";

  return input.channels.filter((channel) => {
    if (baseRoomId && channel.roomId && channel.roomId !== baseRoomId) {
      return false;
    }
    if (channel.status !== "active" || Boolean(channel.archivedAt)) {
      return false;
    }
    if (currentId && channel.id === currentId) {
      return true;
    }
    if (baseNormalizedPath) {
      return normalizeWorkingDirectory(channel.workingPath) === baseNormalizedPath;
    }
    if (basePathKey && channel.workingPathKey?.trim()) {
      return channel.workingPathKey.trim() === basePathKey;
    }
    return false;
  });
}

export function validateMemberEditSubmission(input: {
  name: string;
  groupId: string | null;
  originalGroupId: string | null;
  groups?: Pick<MemberGroup, "id">[];
  sessionName: string;
  originalSessionName: string;
  canEditSessionName: boolean;
  sessionNameMaxLength?: number;
  currentChannelId?: string | null;
  targetChannelId?: string | null;
  migratableChannelIds?: readonly string[];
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

  const normalizedCurrentChannelId = input.currentChannelId?.trim() || null;
  const normalizedTargetChannelId = input.targetChannelId?.trim() || null;
  const isMigrating = Boolean(
    normalizedTargetChannelId &&
    normalizedCurrentChannelId &&
    normalizedTargetChannelId !== normalizedCurrentChannelId,
  );
  if (
    isMigrating &&
    input.migratableChannelIds &&
    !input.migratableChannelIds.includes(normalizedTargetChannelId!)
  ) {
    errors.targetChannelId = { key: "validation.targetChannelUnavailable" };
  }

  const groupChanged = !isMigrating && input.groupId !== input.originalGroupId;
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
      ...(isMigrating && normalizedTargetChannelId
        ? { targetChannelId: normalizedTargetChannelId }
        : {}),
    },
  };
}
