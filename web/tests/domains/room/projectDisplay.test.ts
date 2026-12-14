import { describe, expect, it } from "vitest";

import {
  countUnreadProjects,
  filterProjects,
  formatProjectPathSummary,
  projectDisplayPath,
  resolveChannelDisplayWorkingPath,
} from "@/domains/room/projectDisplay";
import type { Room } from "@/services/roomApi";

const sampleRooms: Room[] = [
  {
    id: "r1",
    name: "Conflua",
    workspacePath: "D:\\SourceCodes\\mywork\\conflua",
    rawWorkspacePath: "D:\\SourceCodes\\mywork\\conflua",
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
        workspacePath: "d:/sourcecodes/mywork/conflua",
        rawWorkspacePath: "D:\\SourceCodes\\MyWork\\Conflua",
      }),
    ).toBe("D:\\SourceCodes\\MyWork\\Conflua");
    expect(
      projectDisplayPath({
        workspacePath: "/tmp/scratch",
        rawWorkspacePath: "",
      }),
    ).toBe("/tmp/scratch");
    expect(projectDisplayPath(undefined)).toBe("");
  });

  it("keeps full paths up to the character limit and truncates longer paths at segment boundaries", () => {
    expect(formatProjectPathSummary("D:\\SourceCodes\\mywork\\conflua")).toBe(
      "D:\\SourceCodes\\mywork\\conflua",
    );
    expect(formatProjectPathSummary("/Users/alice/projects/docs-portal/")).toBe(
      "/Users/alice/projects/docs-portal",
    );
    expect(
      formatProjectPathSummary(
        "D:\\SourceCodes\\organization\\workspace\\my-long-group\\sub-module\\conflua-app",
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
      workspacePath: "D:/SourceCodes/mywork/conflua",
      rawWorkspacePath: "D:\\SourceCodes\\mywork\\conflua",
    };
    expect(
      resolveChannelDisplayWorkingPath({
        room,
        channel: {
          workspaceKind: "existing",
          workingPath: "D:/SourceCodes/mywork/conflua",
        },
        snapshotWorkingPath: "D:/SourceCodes/mywork/conflua",
      }),
    ).toBe("D:\\SourceCodes\\mywork\\conflua");

    expect(
      resolveChannelDisplayWorkingPath({
        room,
        channel: {
          workspaceKind: "worktree",
          workingPath: "D:/SourceCodes/mywork/conflua-feat",
        },
        snapshotWorkingPath: "D:/SourceCodes/mywork/conflua-feat",
      }),
    ).toBe("D:/SourceCodes/mywork/conflua-feat");

    expect(
      resolveChannelDisplayWorkingPath({
        room,
        channel: undefined,
        snapshotWorkingPath: "D:/SourceCodes/mywork/conflua-feat",
      }),
    ).toBe("D:/SourceCodes/mywork/conflua-feat");

    expect(
      resolveChannelDisplayWorkingPath({
        room,
        channel: undefined,
        snapshotWorkingPath: "D:/SourceCodes/mywork/conflua",
      }),
    ).toBe("D:\\SourceCodes\\mywork\\conflua");

    expect(
      resolveChannelDisplayWorkingPath({
        room: undefined,
        channel: {
          workspaceKind: "existing",
          workingPath: "D:/SourceCodes/mywork/conflua",
        },
      }),
    ).toBe("D:/SourceCodes/mywork/conflua");
  });
});
