import type { MessageDescriptor } from "@/i18n";

const USER_NAME_MAX_LENGTH = 80;

export function normalizeUserName(value: string): string {
  return value.replace(/^\p{White_Space}+|\p{White_Space}+$/gu, "");
}

export function userNameControlError(value: string): MessageDescriptor | null {
  for (const character of value) {
    if (character.charCodeAt(0) < 32) {
      return { key: "validation.userNameControlCharacters" };
    }
  }
  return null;
}

export function validateUserName(value: string): MessageDescriptor | null {
  const controlError = userNameControlError(value);
  if (controlError) {
    return controlError;
  }
  return Array.from(normalizeUserName(value)).length > USER_NAME_MAX_LENGTH
    ? { key: "validation.userNameTooLong", params: { max: USER_NAME_MAX_LENGTH } }
    : null;
}
