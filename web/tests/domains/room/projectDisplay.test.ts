import { describe, expect, it } from "vitest";

import {
  countUnreadProjects,
  displayRoomName,
  filterProjects,
  formatProjectPathSummary,
  isDirectRoom,
  omitRoomMenuEntries,
  pinDirectRoomsFirst,
  projectDisplayPath,
  resolveChannelDisplayWorkingPath,
} from "@/domains/room/projectDisplay";
import { createAppI18n } from "@/i18n";
import type { Room } from "@/services/roomApi";

const sampleRooms: Room[] = [
  {
    id: "r1",
    name: "Conflua",
    workspacePath: "D:\\Workspace\\projects\\conflua",
    rawWorkspacePath: "D:\\Workspace\\projects\\conflua",
    description: "",
  },
  {
    id: "r2",
    name: "Docs Portal",
    workspacePath: "/Users/alice/projects/docs-portal/",
    rawWorkspacePath: "/Users/alice/projects/docs-portal/",
    description: "",
  },
  {
    id: "r3",
    name: "Scratch",
    workspacePath: "/tmp/scratch",
    rawWorkspacePath: "/tmp/scratch",
    description: "",
  },
];

describe("projectDisplay", () => {
  it("prefers rawWorkspacePath for display and falls back to workspacePath", () => {
    expect(
      projectDisplayPath({
        workspacePath: "d:/workspace/projects/conflua",
        rawWorkspacePath: "D:\\Workspace\\Projects\\Conflua",
      }),
    ).toBe("D:\\Workspace\\Projects\\Conflua");
    expect(
      projectDisplayPath({
        workspacePath: "/tmp/scratch",
        rawWorkspacePath: "",
      }),
    ).toBe("/tmp/scratch");
    expect(projectDisplayPath(undefined)).toBe("");
  });

  it("keeps full paths up to the character limit and truncates longer paths at segment boundaries", () => {
    expect(formatProjectPathSummary("D:\\Workspace\\projects\\conflua")).toBe(
      "D:\\Workspace\\projects\\conflua",
    );
    expect(formatProjectPathSummary("/Users/alice/projects/docs-portal/")).toBe(
      "/Users/alice/projects/docs-portal",
    );
    expect(
      formatProjectPathSummary(
        "D:\\Workspace\\organization\\workspace\\my-long-group\\sub-module\\conflua-app",
      ),
    ).toBe("…/workspace/my-long-group/sub-module/conflua-app");
    expect(formatProjectPathSummary("/tmp/scratch")).toBe("/tmp/scratch");
    expect(formatProjectPathSummary("")).toBe("");
  });

  it("filters projects by name or workspace path case-insensitively", () => {
    expect(filterProjects(sampleRooms, "")).toHaveLength(3);
    expect(filterProjects(sampleRooms, "CONFLUA").map((r) => r.id)).toEqual(["r1"]);
    expect(filterProjects(sampleRooms, "docs-portal").map((r) => r.id)).toEqual(["r2"]);
    expect(filterProjects(sampleRooms, "nonexistent")).toEqual([]);
  });

  it("counts unread projects excluding the currently active project", () => {
    const unreadIds = new Set(["r1", "r2", "r3"]);
    expect(countUnreadProjects(sampleRooms, "r1", (id) => unreadIds.has(id))).toBe(2);
    expect(countUnreadProjects(sampleRooms, undefined, (id) => unreadIds.has(id))).toBe(3);
  });

  it("uses room rawWorkspacePath when displaying non-worktree channel directories", () => {
    const room = {
      workspacePath: "D:/Workspace/projects/conflua",
      rawWorkspacePath: "D:\\Workspace\\projects\\conflua",
    };
    expect(
      resolveChannelDisplayWorkingPath({
        room,
        channel: {
          workspaceKind: "existing",
          workingPath: "D:/Workspace/projects/conflua",
        },
        snapshotWorkingPath: "D:/Workspace/projects/conflua",
      }),
    ).toBe("D:\\Workspace\\projects\\conflua");

    expect(
      resolveChannelDisplayWorkingPath({
        room,
        channel: {
          workspaceKind: "worktree",
          workingPath: "D:/Workspace/projects/conflua-feat",
        },
        snapshotWorkingPath: "D:/Workspace/projects/conflua-feat",
      }),
    ).toBe("D:/Workspace/projects/conflua-feat");

    expect(
      resolveChannelDisplayWorkingPath({
        room,
        channel: undefined,
        snapshotWorkingPath: "D:/Workspace/projects/conflua-feat",
      }),
    ).toBe("D:/Workspace/projects/conflua-feat");

    expect(
      resolveChannelDisplayWorkingPath({
        room,
        channel: undefined,
        snapshotWorkingPath: "D:/Workspace/projects/conflua",
      }),
    ).toBe("D:\\Workspace\\projects\\conflua");

    expect(
      resolveChannelDisplayWorkingPath({
        room: undefined,
        channel: {
          workspaceKind: "existing",
          workingPath: "D:/Workspace/projects/conflua",
        },
      }),
    ).toBe("D:/Workspace/projects/conflua");
  });

  it("identifies direct rooms, localizes names, pins them first, filters localized queries, and strips collapse/delete menu entries", () => {
    const directRoom: Room = {
      id: "direct-1",
      name: "Chats",
      roomKind: "direct",
      workspacePath: "/home/alice/.conflua/chats",
      rawWorkspacePath: "/home/alice/.conflua/chats",
      description: "",
    };
    const legacyRoom: Room = {
      id: "legacy-1",
      name: "Legacy",
      workspacePath: "/home/alice/legacy",
      rawWorkspacePath: "/home/alice/legacy",
      description: "",
    };
    const projectRoom: Room = {
      id: "project-1",
      name: "Conflua",
      roomKind: "project",
      workspacePath: "/home/alice/conflua",
      rawWorkspacePath: "/home/alice/conflua",
      description: "",
    };

    expect(isDirectRoom(directRoom)).toBe(true);
    expect(isDirectRoom(projectRoom)).toBe(false);
    expect(isDirectRoom(legacyRoom)).toBe(false);
    expect(isDirectRoom(undefined)).toBe(false);

    const zhI18n = createAppI18n("zh-CN");
    const enI18n = createAppI18n("en");
    expect(displayRoomName(directRoom, zhI18n.global.t)).toBe("对话");
    expect(displayRoomName(directRoom, enI18n.global.t)).toBe("Chats");
    expect(displayRoomName(projectRoom, zhI18n.global.t)).toBe("Conflua");
    expect(displayRoomName(legacyRoom, enI18n.global.t)).toBe("Legacy");

    const mixed = [legacyRoom, projectRoom, directRoom];
    expect(pinDirectRoomsFirst(mixed).map((r) => r.id)).toEqual([
      "direct-1",
      "legacy-1",
      "project-1",
    ]);

    expect(filterProjects(mixed, "对话", zhI18n.global.t).map((r) => r.id)).toEqual(["direct-1"]);
    expect(filterProjects(mixed, "chats", enI18n.global.t).map((r) => r.id)).toEqual(["direct-1"]);
    expect(filterProjects(mixed, "legacy", zhI18n.global.t).map((r) => r.id)).toEqual(["legacy-1"]);
    expect(filterProjects(mixed, ".conflua/chats", zhI18n.global.t).map((r) => r.id)).toEqual([
      "direct-1",
    ]);

    const actions = [
      { kind: "action", key: "markRead" },
      { kind: "action", key: "edit" },
      { kind: "action", key: "collapse" },
      { kind: "separator" },
      { kind: "action", key: "openExplorer" },
      { kind: "separator" },
      { kind: "action", key: "delete" },
    ];
    expect(omitRoomMenuEntries(actions, directRoom)).toEqual([
      { kind: "action", key: "markRead" },
      { kind: "action", key: "edit" },
      { kind: "separator" },
      { kind: "action", key: "openExplorer" },
    ]);
    expect(
      omitRoomMenuEntries(
        [{ kind: "action", key: "edit" }, { kind: "separator" }, { kind: "action", key: "delete" }],
        directRoom,
      ),
    ).toEqual([{ kind: "action", key: "edit" }]);
    expect(omitRoomMenuEntries(actions, projectRoom)).toEqual(actions);
  });
});
