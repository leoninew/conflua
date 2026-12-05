import { describe, expect, it } from "vitest";
import {
  composerPickerKeyAction,
  composerQueryAt,
  shouldOpenComposerPicker,
} from "@/domains/room/composerQuery";

describe("composer suggestions", () => {
  it("opens an unfiltered member query at a bare @", () => {
    expect(composerQueryAt("@", 1)).toEqual({ kind: "member", text: "", start: 0, end: 1 });
  });

  it("matches Unicode member names and includes the remaining token for replacement", () => {
    const prefix = "你好，@开发";
    expect(composerQueryAt(`${prefix}者 请查看`, prefix.length)).toEqual({
      kind: "member",
      text: "开发",
      start: 3,
      end: 7,
    });
  });

  it("keeps @ inside a skill query", () => {
    const content = "/plugin@market";
    expect(composerQueryAt(content, content.length)).toEqual({
      kind: "skill",
      text: "plugin@market",
      start: 0,
      end: content.length,
    });
  });

  it("does not activate inside inline code", () => {
    expect(composerQueryAt("`@member`", "`@member".length)).toBeUndefined();
    expect(composerQueryAt("`/skill`", "`/skill".length)).toBeUndefined();
  });

  it.each([
    "name@example",
    "\\@member",
    "\\/skill",
    "```\n@member",
    "```\n/skill",
    "#topic",
    "https://example.com",
    "D:/work/repo",
    "tenant/{tenant_code}/question",
    "./script",
    "</div>",
  ])("does not open a query for %s", (content) =>
    expect(composerQueryAt(content, content.length)).toBeUndefined(),
  );

  it("does not open between double slashes or inside multi-segment paths", () => {
    expect(composerQueryAt("//dev", 1)).toBeUndefined();
    expect(composerQueryAt("/api/v1", "/api".length)).toBeUndefined();
  });

  it("opens after common Chinese punctuation", () => {
    expect(composerQueryAt("请看下：/lead", "请看下：/lead".length)).toEqual({
      kind: "skill",
      text: "lead",
      start: 4,
      end: 9,
    });
  });
});

describe("composer picker visibility", () => {
  it("hides the skill picker when no skills match", () => {
    expect(
      shouldOpenComposerPicker({
        query: { kind: "skill", text: "question" },
        ready: true,
        sending: false,
        optionCount: 0,
      }),
    ).toBe(false);
    expect(
      shouldOpenComposerPicker({
        query: { kind: "skill", text: "" },
        ready: true,
        sending: false,
        optionCount: 0,
      }),
    ).toBe(false);
    expect(
      shouldOpenComposerPicker({
        query: { kind: "skill", text: "question" },
        ready: true,
        sending: false,
        optionCount: 0,
        skillsLoading: true,
        hasSkillIssues: true,
      }),
    ).toBe(false);
    expect(
      shouldOpenComposerPicker({
        query: { kind: "skill", text: "", bare: false },
        ready: true,
        sending: false,
        optionCount: 0,
        skillsLoading: true,
        hasSkillIssues: true,
      }),
    ).toBe(false);
    expect(
      shouldOpenComposerPicker({
        query: composerQueryAt("/不存在", 1),
        ready: true,
        sending: false,
        optionCount: 0,
        skillsLoading: true,
        hasSkillIssues: true,
      }),
    ).toBe(false);
  });

  it("opens the skill picker for matching options or loading/error status on bare slash", () => {
    expect(
      shouldOpenComposerPicker({
        query: { kind: "skill", text: "dev" },
        ready: true,
        sending: false,
        optionCount: 1,
      }),
    ).toBe(true);
    expect(
      shouldOpenComposerPicker({
        query: { kind: "skill", text: "" },
        ready: true,
        sending: false,
        optionCount: 0,
        skillsLoading: true,
      }),
    ).toBe(true);
    expect(
      shouldOpenComposerPicker({
        query: { kind: "skill", text: "" },
        ready: true,
        sending: false,
        optionCount: 0,
        hasSkillIssues: true,
      }),
    ).toBe(true);
  });

  it("keeps disabled, sending, and member picker states intact", () => {
    expect(
      shouldOpenComposerPicker({
        query: { kind: "skill", text: "" },
        ready: false,
        sending: false,
        optionCount: 2,
      }),
    ).toBe(false);
    expect(
      shouldOpenComposerPicker({
        query: { kind: "skill", text: "" },
        ready: true,
        sending: true,
        optionCount: 2,
      }),
    ).toBe(false);
    expect(
      shouldOpenComposerPicker({
        query: { kind: "member", text: "unknown" },
        ready: true,
        sending: false,
        optionCount: 0,
      }),
    ).toBe(true);
  });
});

describe("composer picker keyboard handling", () => {
  it("lets keys pass through when the picker is closed", () => {
    for (const key of ["Enter", "Tab", "ArrowUp", "ArrowDown", "Escape"]) {
      expect(
        composerPickerKeyAction({ pickerOpen: false, kind: "skill", optionCount: 1, key }),
      ).toBeUndefined();
    }
  });

  it("handles skill picker keys only when options exist except Escape", () => {
    expect(
      composerPickerKeyAction({ pickerOpen: true, kind: "skill", optionCount: 2, key: "Enter" }),
    ).toBe("select");
    expect(
      composerPickerKeyAction({ pickerOpen: true, kind: "skill", optionCount: 2, key: "Tab" }),
    ).toBe("select");
    expect(
      composerPickerKeyAction({
        pickerOpen: true,
        kind: "skill",
        optionCount: 2,
        key: "ArrowDown",
      }),
    ).toBe("move");
    expect(
      composerPickerKeyAction({ pickerOpen: true, kind: "skill", optionCount: 0, key: "Enter" }),
    ).toBeUndefined();
    expect(
      composerPickerKeyAction({ pickerOpen: true, kind: "skill", optionCount: 0, key: "Tab" }),
    ).toBeUndefined();
    expect(
      composerPickerKeyAction({ pickerOpen: true, kind: "skill", optionCount: 0, key: "ArrowUp" }),
    ).toBeUndefined();
    expect(
      composerPickerKeyAction({ pickerOpen: true, kind: "skill", optionCount: 0, key: "Escape" }),
    ).toBe("dismiss");
  });

  it("keeps blocking Enter and arrow keys when the member picker has no matches", () => {
    expect(
      composerPickerKeyAction({ pickerOpen: true, kind: "member", optionCount: 0, key: "Enter" }),
    ).toBe("block");
    expect(
      composerPickerKeyAction({
        pickerOpen: true,
        kind: "member",
        optionCount: 0,
        key: "ArrowDown",
      }),
    ).toBe("block");
    expect(
      composerPickerKeyAction({ pickerOpen: true, kind: "member", optionCount: 0, key: "ArrowUp" }),
    ).toBe("block");
    expect(
      composerPickerKeyAction({ pickerOpen: true, kind: "member", optionCount: 0, key: "Tab" }),
    ).toBeUndefined();
    expect(
      composerPickerKeyAction({ pickerOpen: true, kind: "member", optionCount: 0, key: "Escape" }),
    ).toBe("dismiss");
  });
});
