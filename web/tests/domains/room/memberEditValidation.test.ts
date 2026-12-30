import { describe, expect, it } from "vitest";

import {
  canEditMemberSessionName,
  filterMigratableChannels,
  normalizeWorkingDirectory,
  validateMemberEditSubmission,
  validateMemberName,
  validateMemberSessionName,
  type MigratableChannel,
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

  it("normalizes Windows, UNC, and POSIX working directories consistently", () => {
    expect(normalizeWorkingDirectory("D:\\Workspace\\projects\\conflua\\")).toBe(
      "d:/workspace/projects/conflua",
    );
    expect(normalizeWorkingDirectory("d:/Workspace/tmp/../projects/conflua/")).toBe(
      "d:/workspace/projects/conflua",
    );
    expect(normalizeWorkingDirectory("C:\\")).toBe("c:/");
    expect(normalizeWorkingDirectory("\\\\Server\\Share\\Repo\\")).toBe("//server/share/repo");
    expect(normalizeWorkingDirectory("/workspace/App/")).toBe("/workspace/App");
    expect(normalizeWorkingDirectory("/workspace/sub/../App")).toBe("/workspace/App");
    expect(normalizeWorkingDirectory("   ")).toBe("");
  });

  it("filters migratable channels to active non-archived same-room same-directory channels", () => {
    const channels: MigratableChannel[] = [
      {
        id: "ch-default",
        roomId: "room-1",
        name: "默认",
        workingPath: "D:\\Workspace\\conflua",
        isDefault: true,
        status: "active",
        archivedAt: null,
      },
      {
        id: "ch-same-dir",
        roomId: "room-1",
        name: "前端",
        workingPath: "d:/workspace/conflua/",
        isDefault: false,
        status: "active",
        archivedAt: null,
      },
      {
        id: "ch-worktree",
        roomId: "room-1",
        name: "实验分支",
        workingPath: "D:\\Workspace\\conflua-wt",
        isDefault: false,
        status: "active",
        archivedAt: null,
      },
      {
        id: "ch-archived-status",
        roomId: "room-1",
        name: "已归档",
        workingPath: "D:\\Workspace\\conflua",
        isDefault: false,
        status: "archived",
        archivedAt: "2026-12-01T00:00:00Z",
      },
      {
        id: "ch-archived-timestamp",
        roomId: "room-1",
        name: "带归档时间",
        workingPath: "D:\\Workspace\\conflua",
        isDefault: false,
        status: "active",
        archivedAt: "2026-12-01T00:00:00Z",
      },
      {
        id: "ch-other-room",
        roomId: "room-2",
        name: "别的项目",
        workingPath: "D:\\Workspace\\conflua",
        isDefault: false,
        status: "active",
        archivedAt: null,
      },
    ];

    const filtered = filterMigratableChannels({
      channels,
      currentChannelId: "ch-default",
      currentWorkingPath: "D:/Workspace/conflua/",
    });

    expect(filtered.map((channel) => channel.id)).toEqual(["ch-default", "ch-same-dir"]);
  });

  it("supports cross-channel migration without sending groupId and validates targetChannelId", () => {
    const migrateOnly = validateMemberEditSubmission({
      name: "前端开发",
      groupId: null,
      originalGroupId: "g-1",
      groups: [{ id: "g-1" }],
      sessionName: "原始标题",
      originalSessionName: "原始标题",
      canEditSessionName: true,
      currentChannelId: "ch-1",
      targetChannelId: "ch-2",
      migratableChannelIds: ["ch-1", "ch-2"],
    });
    expect(migrateOnly.errors).toEqual({});
    expect(migrateOnly.invalidGroup).toBe(false);
    expect(migrateOnly.request).toEqual({
      name: "前端开发",
      targetChannelId: "ch-2",
    });
    expect("groupId" in (migrateOnly.request ?? {})).toBe(false);

    const migrateWithRenames = validateMemberEditSubmission({
      name: "前端专家",
      groupId: "stale-group",
      originalGroupId: "g-1",
      groups: [{ id: "g-1" }],
      sessionName: "迁移后的会话",
      originalSessionName: "原始标题",
      canEditSessionName: true,
      currentChannelId: "ch-1",
      targetChannelId: "ch-2",
      migratableChannelIds: ["ch-1", "ch-2"],
    });
    expect(migrateWithRenames.errors).toEqual({});
    expect(migrateWithRenames.invalidGroup).toBe(false);
    expect(migrateWithRenames.request).toEqual({
      name: "前端专家",
      sessionName: "迁移后的会话",
      targetChannelId: "ch-2",
    });

    const stayInCurrentChannel = validateMemberEditSubmission({
      name: "前端开发",
      groupId: "g-2",
      originalGroupId: "g-1",
      groups: [{ id: "g-1" }, { id: "g-2" }],
      sessionName: "原始标题",
      originalSessionName: "原始标题",
      canEditSessionName: true,
      currentChannelId: "ch-1",
      targetChannelId: "ch-1",
      migratableChannelIds: ["ch-1", "ch-2"],
    });
    expect(stayInCurrentChannel.errors).toEqual({});
    expect(stayInCurrentChannel.request).toEqual({
      name: "前端开发",
      groupId: "g-2",
    });

    const unavailableTarget = validateMemberEditSubmission({
      name: "前端开发",
      groupId: null,
      originalGroupId: "g-1",
      groups: [{ id: "g-1" }],
      sessionName: "原始标题",
      originalSessionName: "原始标题",
      canEditSessionName: true,
      currentChannelId: "ch-1",
      targetChannelId: "ch-archived",
      migratableChannelIds: ["ch-1", "ch-2"],
    });
    expect(unavailableTarget.request).toBeNull();
    expect(unavailableTarget.errors).toEqual({
      targetChannelId: { key: "validation.targetChannelUnavailable" },
    });
  });

  it("includes hostingMode in member edit payload only when changed", () => {
    const unchanged = validateMemberEditSubmission({
      name: "主责",
      groupId: null,
      originalGroupId: null,
      groups: [],
      sessionName: "",
      originalSessionName: "",
      canEditSessionName: false,
      hostingMode: "managed",
      originalHostingMode: "managed",
    });
    expect(unchanged.request).toEqual({ name: "主责" });
    expect("hostingMode" in (unchanged.request ?? {})).toBe(false);

    const switchedExternal = validateMemberEditSubmission({
      name: "主责",
      groupId: null,
      originalGroupId: null,
      groups: [],
      sessionName: "",
      originalSessionName: "",
      canEditSessionName: false,
      hostingMode: "external",
      originalHostingMode: "managed",
    });
    expect(switchedExternal.request).toEqual({ name: "主责", hostingMode: "external" });

    const switchedManaged = validateMemberEditSubmission({
      name: "主责",
      groupId: null,
      originalGroupId: null,
      groups: [],
      sessionName: "",
      originalSessionName: "",
      canEditSessionName: false,
      hostingMode: "managed",
      originalHostingMode: "external",
    });
    expect(switchedManaged.request).toEqual({ name: "主责", hostingMode: "managed" });
  });
});
