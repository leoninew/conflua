import {
  isInlineTriggerPrefix,
  isSourcePosition,
  skillQueryAt,
  type SkillQueryOptions,
} from "@/domains/room/inlineSkills";

export type ComposerQuery = { kind: "skill" | "member"; text: string; bare?: boolean };

export function shouldOpenComposerPicker(input: {
  query: (ComposerQuery & { start?: number; end?: number }) | undefined;
  ready: boolean;
  sending: boolean;
  optionCount: number;
  skillsLoading?: boolean;
  hasSkillIssues?: boolean;
}): boolean {
  if (!input.query || !input.ready || input.sending) {
    return false;
  }
  if (input.optionCount > 0 || input.query.kind === "member") {
    return true;
  }
  const bare =
    input.query.bare ??
    (input.query.text === "" &&
      (input.query.start === undefined ||
        input.query.end === undefined ||
        input.query.end - input.query.start === 1));
  return bare && Boolean(input.skillsLoading || input.hasSkillIssues);
}

export function composerPickerKeyAction(input: {
  pickerOpen: boolean;
  kind?: ComposerQuery["kind"];
  optionCount: number;
  key: string;
}): "dismiss" | "move" | "select" | "block" | undefined {
  if (!input.pickerOpen) {
    return undefined;
  }
  if (input.key === "Escape") {
    return "dismiss";
  }
  const hasOptions = input.optionCount > 0;
  const isEmptyMemberPicker = input.kind === "member" && !hasOptions;
  if (input.key === "ArrowDown" || input.key === "ArrowUp") {
    return hasOptions ? "move" : isEmptyMemberPicker ? "block" : undefined;
  }
  if (input.key === "Enter") {
    return hasOptions ? "select" : isEmptyMemberPicker ? "block" : undefined;
  }
  if (input.key === "Tab") {
    return hasOptions ? "select" : undefined;
  }
  return undefined;
}

export function composerQueryAt(
  content: string,
  position: number,
  options?: SkillQueryOptions,
): (ComposerQuery & { start: number; end: number }) | undefined {
  const skill = skillQueryAt(content, position, options);
  if (skill) {
    return { kind: "skill", ...skill };
  }

  const match = /@([\p{L}\p{M}\p{N}_-]*)$/u.exec(content.slice(0, position));
  if (
    !match ||
    (!isInlineTriggerPrefix(content, match.index) &&
      !options?.inlineBoundaryOffsets?.has(match.index))
  ) {
    return undefined;
  }
  if (!isSourcePosition(content, match.index)) {
    return undefined;
  }
  const suffix = /^[\p{L}\p{M}\p{N}_-]*/u.exec(content.slice(position))?.[0] ?? "";
  return { kind: "member", text: match[1], start: match.index, end: position + suffix.length };
}
