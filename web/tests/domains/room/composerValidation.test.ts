import { describe, expect, it } from "vitest";

import { evaluateComposerValidation } from "@/domains/room/composerValidation";

describe("composer validation", () => {
  it("disables sending and suppresses validation prompts when content is empty or whitespace-only", () => {
    for (const content of ["", "   ", "\n\t"]) {
      const state = evaluateComposerValidation({
        content,
        capabilities: [],
        recipientIds: ["member-1"],
        mentionedGroupIds: [],
        insertionTooLong: false,
        uploading: false,
        ready: true,
        sending: false,
        attempted: true,
      });

      expect(state).toEqual({
        hasContent: false,
        hasRecipients: true,
        contentErrorKey: "validation.content",
        routingErrorKey: undefined,
        sendDisabledReasonKey: "validation.content",
        sendDisabled: true,
        showContentError: false,
        shouldRecordAttempt: false,
        canSubmit: false,
      });
    }
  });

  it("disables sending and suppresses submit attempts when no member is selected", () => {
    const noSelection = evaluateComposerValidation({
      content: "hello",
      capabilities: [],
      recipientIds: [],
      mentionedGroupIds: [],
      insertionTooLong: false,
      uploading: false,
      ready: true,
      sending: false,
      attempted: false,
    });
    expect(noSelection).toEqual({
      hasContent: true,
      hasRecipients: false,
      contentErrorKey: undefined,
      routingErrorKey: "validation.recipients",
      sendDisabledReasonKey: "validation.recipients",
      sendDisabled: true,
      showContentError: false,
      shouldRecordAttempt: false,
      canSubmit: false,
    });

    const emptyGroup = evaluateComposerValidation({
      content: "hello",
      capabilities: [],
      recipientIds: [],
      mentionedGroupIds: ["group-empty"],
      insertionTooLong: false,
      uploading: false,
      ready: true,
      sending: false,
      attempted: false,
    });
    expect(emptyGroup.routingErrorKey).toBe("errors.no_recipients");
    expect(emptyGroup.sendDisabledReasonKey).toBe("errors.no_recipients");
    expect(emptyGroup.sendDisabled).toBe(true);
    expect(emptyGroup.shouldRecordAttempt).toBe(false);
    expect(emptyGroup.canSubmit).toBe(false);
  });

  it("allows submitting when both content (or valid skill reference) and recipients exist", () => {
    const textSubmit = evaluateComposerValidation({
      content: "  hello  ",
      capabilities: [],
      recipientIds: ["member-1"],
      mentionedGroupIds: [],
      insertionTooLong: false,
      uploading: false,
      ready: true,
      sending: false,
      attempted: false,
    });
    expect(textSubmit).toEqual({
      hasContent: true,
      hasRecipients: true,
      contentErrorKey: undefined,
      routingErrorKey: undefined,
      sendDisabledReasonKey: undefined,
      sendDisabled: false,
      showContentError: false,
      shouldRecordAttempt: true,
      canSubmit: true,
    });

    const skillSubmit = evaluateComposerValidation({
      content: "[dev-check](skill:dev-check)",
      capabilities: [{ type: "skill", id: "dev-check", name: "dev-check" }],
      recipientIds: ["member-1"],
      mentionedGroupIds: [],
      insertionTooLong: false,
      uploading: false,
      ready: true,
      sending: false,
      attempted: false,
    });
    expect(skillSubmit.hasContent).toBe(true);
    expect(skillSubmit.sendDisabled).toBe(false);
    expect(skillSubmit.canSubmit).toBe(true);
  });

  it("surfaces length and invalid-skill errors without enabling send", () => {
    const tooLongPasteOnEmpty = evaluateComposerValidation({
      content: "",
      capabilities: [],
      recipientIds: ["member-1"],
      mentionedGroupIds: [],
      insertionTooLong: true,
      uploading: false,
      ready: true,
      sending: false,
      attempted: false,
    });
    expect(tooLongPasteOnEmpty.contentErrorKey).toBe("validation.contentTooLong");
    expect(tooLongPasteOnEmpty.showContentError).toBe(true);
    expect(tooLongPasteOnEmpty.sendDisabled).toBe(true);
    expect(tooLongPasteOnEmpty.shouldRecordAttempt).toBe(false);
    expect(tooLongPasteOnEmpty.canSubmit).toBe(false);

    const invalidSkillBeforeAttempt = evaluateComposerValidation({
      content: "[dev-check](skill:dev-check)",
      capabilities: [],
      recipientIds: ["member-1"],
      mentionedGroupIds: [],
      insertionTooLong: false,
      uploading: false,
      ready: true,
      sending: false,
      attempted: false,
    });
    expect(invalidSkillBeforeAttempt.contentErrorKey).toBe("validation.skillReference");
    expect(invalidSkillBeforeAttempt.showContentError).toBe(false);
    expect(invalidSkillBeforeAttempt.sendDisabled).toBe(true);
    expect(invalidSkillBeforeAttempt.shouldRecordAttempt).toBe(true);
    expect(invalidSkillBeforeAttempt.canSubmit).toBe(false);

    const invalidSkillAfterAttempt = evaluateComposerValidation({
      content: "[dev-check](skill:dev-check)",
      capabilities: [],
      recipientIds: ["member-1"],
      mentionedGroupIds: [],
      insertionTooLong: false,
      uploading: false,
      ready: true,
      sending: false,
      attempted: true,
    });
    expect(invalidSkillAfterAttempt.showContentError).toBe(true);
    expect(invalidSkillAfterAttempt.canSubmit).toBe(false);
  });

  it("blocks submission when uploading, sending, or not ready", () => {
    for (const flags of [
      { uploading: true, ready: true, sending: false, reason: "composer.imagesUploading" },
      { uploading: false, ready: false, sending: false, reason: undefined },
      { uploading: false, ready: true, sending: true, reason: undefined },
    ]) {
      const state = evaluateComposerValidation({
        content: "hello",
        capabilities: [],
        recipientIds: ["member-1"],
        mentionedGroupIds: [],
        insertionTooLong: false,
        uploading: flags.uploading,
        ready: flags.ready,
        sending: flags.sending,
        attempted: false,
      });
      expect(state.sendDisabledReasonKey).toBe(flags.reason);
      expect(state.sendDisabled).toBe(true);
      expect(state.shouldRecordAttempt).toBe(false);
      expect(state.canSubmit).toBe(false);
    }
  });
});
