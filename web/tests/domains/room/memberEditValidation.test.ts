import { describe, expect, it } from "vitest";

import {
  canEditMemberSessionName,
  validateMemberEditSubmission,
  validateMemberName,
  validateMemberSessionName,
} from "@/domains/room/memberDisplayName";

describe("member validation and session rename rules", () => {
  it("determines session name editability from canRename and runtime fallback", () => {
    expect(
      canEditMemberSessionName(
        { sessionId: "sess-1" },
        { id: "sess-1", name: "Codex", runtime: "codex", canRename: true },
      ),
    ).toBe(true);
    expect(
      canEditMemberSessionName(
        { sessionId: "sess-1" },
        { id: "sess-1", name: "Codex", runtime: "codex" },
      ),
    ).toBe(true);
    expect(
      canEditMemberSessionName(
        { sessionId: "sess-1" },
        { id: "sess-1", name: "Codex", runtime: "codex", canRename: false },
      ),
    ).toBe(false);
    expect(
      canEditMemberSessionName(
        { sessionId: "sess-2" },
        { id: "sess-2", name: "AGY", runtime: "antigravity", canRename: false },
      ),
    ).toBe(false);
    expect(
      canEditMemberSessionName(
        { sessionId: "sess-2" },
        { id: "sess-2", name: "AGY", runtime: "antigravity" },
      ),
    ).toBe(false);
    expect(
      canEditMemberSessionName(
        { sessionId: null },
        { id: "sess-1", name: "Codex", runtime: "codex", canRename: true },
      ),
    ).toBe(false);
    expect(canEditMemberSessionName({ sessionId: "sess-1" }, undefined)).toBe(false);
  });

  it("rejects empty or whitespace-containing member names", () => {
    expect(validateMemberName("")).toEqual({ key: "validation.name" });
    expect(validateMemberName("   ")).toEqual({ key: "validation.name" });
    expect(validateMemberName("Front End")).toEqual({
      key: "validation.memberNameNoWhitespace",
    });
    expect(validateMemberName("Front\tEnd")).toEqual({
      key: "validation.memberNameNoWhitespace",
    });
    expect(validateMemberName("Front\u3000End")).toEqual({
      key: "validation.memberNameNoWhitespace",
    });
    expect(validateMemberName("  前端开发3  ")).toBeNull();
    expect(validateMemberName("dev-3")).toBeNull();
  });

  it("validates editable session names only when changed and respects configurable max length", () => {
    // Unchanged session name is valid and skipped
    expect(validateMemberSessionName("Old title", "Old title", true, 60)).toBeNull();
    expect(validateMemberSessionName("  Old title  ", "Old title", true, 60)).toBeNull();
    // Clearing an existing session name fails validation
    expect(validateMemberSessionName("   ", "Old title", true, 60)).toEqual({
      key: "validation.sessionName",
    });
    // Exceeding configured max length fails with max param
    expect(validateMemberSessionName("a".repeat(21), "Old title", true, 20)).toEqual({
      key: "validation.sessionNameTooLong",
      params: { max: 20 },
    });
    // Unicode characters are counted by code points
    expect(validateMemberSessionName("🚀".repeat(20), "Old title", true, 20)).toBeNull();
    expect(validateMemberSessionName("🚀".repeat(21), "Old title", true, 20)).toEqual({
      key: "validation.sessionNameTooLong",
      params: { max: 20 },
    });
    // Readonly runtime skips validation completely
    expect(validateMemberSessionName("x".repeat(100), "AGY title", false, 60)).toBeNull();
  });

  it("submits sessionName only when editable and changed", () => {
    const unchanged = validateMemberEditSubmission({
      name: "开发3",
      groupId: null,
      originalGroupId: null,
      groups: [],
      sessionName: "原始标题",
      originalSessionName: "原始标题",
      canEditSessionName: true,
      sessionNameMaxLength: 60,
    });
    expect(unchanged.errors).toEqual({});
    expect(unchanged.request).toEqual({ name: "开发3" });

    const renamed = validateMemberEditSubmission({
      name: "开发3",
      groupId: "g-1",
      originalGroupId: null,
      groups: [{ id: "g-1" }],
      sessionName: "  前端需求会话  ",
      originalSessionName: "原始标题",
      canEditSessionName: true,
      sessionNameMaxLength: 60,
    });
    expect(renamed.errors).toEqual({});
    expect(renamed.request).toEqual({
      name: "开发3",
      groupId: "g-1",
      sessionName: "前端需求会话",
    });

    const readonlyRuntime = validateMemberEditSubmission({
      name: "开发3",
      groupId: null,
      originalGroupId: null,
      groups: [],
      sessionName: "尝试修改",
      originalSessionName: "原始标题",
      canEditSessionName: false,
      sessionNameMaxLength: 60,
    });
    expect(readonlyRuntime.errors).toEqual({});
    expect(readonlyRuntime.request).toEqual({ name: "开发3" });
  });

  it("reports independent field errors when both member name and session name are invalid", () => {
    const invalid = validateMemberEditSubmission({
      name: "Dev 3",
      groupId: null,
      originalGroupId: null,
      groups: [],
      sessionName: "x".repeat(41),
      originalSessionName: "旧标题",
      canEditSessionName: true,
    });
    expect(invalid.request).toBeNull();
    expect(invalid.errors).toEqual({
      name: { key: "validation.memberNameNoWhitespace" },
      sessionName: { key: "validation.sessionNameTooLong", params: { max: 40 } },
    });
  });
});
