import { inlineSkills, withoutInlineSkills } from "@/domains/room/inlineSkills";
import { messageMaxLength } from "@/domains/room/skillEditorModel";
import type { CapabilityReference } from "@/services/roomApi";

export type ComposerContentErrorKey =
  "validation.contentTooLong" | "validation.skillReference" | "validation.content";

export type ComposerRoutingErrorKey = "errors.no_recipients" | "validation.recipients";

export type ComposerDisabledReasonKey =
  "composer.imagesUploading" | ComposerContentErrorKey | ComposerRoutingErrorKey;

export type ComposerValidationInput = {
  content: string;
  capabilities?: readonly CapabilityReference[];
  recipientIds: readonly string[];
  mentionedGroupIds?: readonly string[];
  insertionTooLong: boolean;
  uploading: boolean;
  ready: boolean;
  sending: boolean;
  attempted: boolean;
};

export type ComposerValidationState = {
  hasContent: boolean;
  hasRecipients: boolean;
  contentErrorKey?: ComposerContentErrorKey;
  routingErrorKey?: ComposerRoutingErrorKey;
  sendDisabledReasonKey?: ComposerDisabledReasonKey;
  sendDisabled: boolean;
  showContentError: boolean;
  shouldRecordAttempt: boolean;
  canSubmit: boolean;
};

/** Evaluates room composer send eligibility, disabled reason, and inline validation state. */
export function evaluateComposerValidation(
  input: ComposerValidationInput,
): ComposerValidationState {
  const inline = inlineSkills(input.content);
  const hasContent = Boolean(withoutInlineSkills(input.content).trim()) || inline.length > 0;
  const hasRecipients = input.recipientIds.length > 0;

  let contentErrorKey: ComposerContentErrorKey | undefined;
  if (input.insertionTooLong || input.content.length > messageMaxLength) {
    contentErrorKey = "validation.contentTooLong";
  } else {
    const skillIds = new Set(
      (input.capabilities ?? [])
        .filter((reference) => reference.type === "skill")
        .map((item) => item.id),
    );
    if (inline.some((reference) => !skillIds.has(reference.id))) {
      contentErrorKey = "validation.skillReference";
    } else if (!hasContent) {
      contentErrorKey = "validation.content";
    }
  }

  const routingErrorKey: ComposerRoutingErrorKey | undefined = hasRecipients
    ? undefined
    : input.mentionedGroupIds?.length
      ? "errors.no_recipients"
      : "validation.recipients";

  const sendDisabledReasonKey: ComposerDisabledReasonKey | undefined = input.uploading
    ? "composer.imagesUploading"
    : (contentErrorKey ?? routingErrorKey);

  const sendDisabled = !input.ready || input.sending || Boolean(sendDisabledReasonKey);
  const showContentError =
    Boolean(contentErrorKey) &&
    contentErrorKey !== "validation.content" &&
    (input.attempted || input.insertionTooLong);
  const shouldRecordAttempt =
    input.ready && !input.sending && !input.uploading && hasContent && hasRecipients;
  const canSubmit = shouldRecordAttempt && !contentErrorKey;

  return {
    hasContent,
    hasRecipients,
    contentErrorKey,
    routingErrorKey,
    sendDisabledReasonKey,
    sendDisabled,
    showContentError,
    shouldRecordAttempt,
    canSubmit,
  };
}
