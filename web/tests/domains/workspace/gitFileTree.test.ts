import { describe, expect, it } from "vitest";

import {
  buildGitChangedFileTree,
  flattenGitChangedFileTree,
} from "@/domains/workspace/gitFileTree";
import type { WorkspaceChangedFile, WorkspaceGitCommitFile } from "@/services/workspaceFilesApi";

function makeCommitFile(
  path: string,
  overrides: Partial<WorkspaceGitCommitFile> = {},
): WorkspaceGitCommitFile {
  return {
    path,
    oldPath: null,
    status: "M",
    insertions: 1,
    deletions: 0,
    isBinary: false,
    ...overrides,
  };
}

describe("gitFileTree", () => {
  it("handles empty inputs and skips blank paths cleanly", () => {
    const empty = buildGitChangedFileTree([]);
    expect(empty).toEqual({
      nodes: [],
      filteredFiles: [],
      defaultExpandedPaths: [],
      totalCount: 0,
      matchedCount: 0,
      dirCount: 0,
      stats: { insertions: 0, deletions: 0 },
    });

    const blanks = buildGitChangedFileTree([makeCommitFile("  "), makeCommitFile("./")]);
    expect(blanks.totalCount).toBe(0);
    expect(blanks.nodes).toEqual([]);
  });

  it("compacts single-child directory chains and stops compaction at branches or direct files", () => {
    const files: WorkspaceGitCommitFile[] = [
      makeCommitFile("crates/conflua-workspace/src/git.rs", { insertions: 20, deletions: 5 }),
      makeCommitFile("crates/conflua-workspace/src/lib.rs", { insertions: 4, deletions: 1 }),
      makeCommitFile("web/src/domains/workspace/gitFileTree.ts", { insertions: 100, deletions: 0 }),
      makeCommitFile("web/package.json", { insertions: 2, deletions: 1 }),
      makeCommitFile("README.md", { insertions: 3, deletions: 0 }),
    ];

    const result = buildGitChangedFileTree(files);
    expect(result.totalCount).toBe(5);
    expect(result.matchedCount).toBe(5);
    expect(result.dirCount).toBe(3);
    expect(result.stats).toEqual({ insertions: 129, deletions: 7 });
    expect(result.defaultExpandedPaths).toEqual([
      "crates/conflua-workspace/src",
      "web",
      "web/src/domains/workspace",
    ]);

    // Directories appear before root files
    expect(result.nodes.map((node) => [node.kind, node.name, node.depth])).toEqual([
      ["dir", "crates/conflua-workspace/src", 0],
      ["dir", "web", 0],
      ["file", "README.md", 0],
    ]);

    const cratesDir = result.nodes[0]!;
    expect(cratesDir.kind).toBe("dir");
    if (cratesDir.kind === "dir") {
      expect(cratesDir.path).toBe("crates/conflua-workspace/src");
      expect(cratesDir.fileCount).toBe(2);
      expect(cratesDir.insertions).toBe(24);
      expect(cratesDir.deletions).toBe(6);
      expect(cratesDir.children.map((c) => [c.kind, c.name, c.depth])).toEqual([
        ["file", "git.rs", 1],
        ["file", "lib.rs", 1],
      ]);
    }

    // "web" has a direct file so it does NOT compact with "src", while "src/domains/workspace" compacts
    const webDir = result.nodes[1]!;
    expect(webDir.kind).toBe("dir");
    if (webDir.kind === "dir") {
      expect(webDir.path).toBe("web");
      expect(webDir.fileCount).toBe(2);
      expect(webDir.children.map((c) => [c.kind, c.name, c.path, c.depth])).toEqual([
        ["dir", "src/domains/workspace", "web/src/domains/workspace", 1],
        ["file", "package.json", "web/package.json", 1],
      ]);
      const nestedDir = webDir.children[0]!;
      if (nestedDir.kind === "dir") {
        expect(nestedDir.children.map((c) => [c.kind, c.name, c.depth])).toEqual([
          ["file", "gitFileTree.ts", 2],
        ]);
      }
    }
  });

  it("sorts directories before files with case-insensitive stable ordering and normalizes separators", () => {
    const files: WorkspaceGitCommitFile[] = [
      makeCommitFile("zeta.ts"),
      makeCommitFile("./Alpha.ts"),
      makeCommitFile("beta/z.ts"),
      makeCommitFile("AlphaDir\\a.ts"),
      makeCommitFile("beta/A.ts"),
      makeCommitFile("beta/sub/deep.ts"),
    ];

    const result = buildGitChangedFileTree(files);
    expect(result.nodes.map((node) => `${node.kind}:${node.name}`)).toEqual([
      "dir:AlphaDir",
      "dir:beta",
      "file:Alpha.ts",
      "file:zeta.ts",
    ]);

    const betaDir = result.nodes[1]!;
    expect(betaDir.kind).toBe("dir");
    if (betaDir.kind === "dir") {
      expect(betaDir.children.map((node) => `${node.kind}:${node.name}`)).toEqual([
        "dir:sub",
        "file:A.ts",
        "file:z.ts",
      ]);
    }
    expect(result.filteredFiles.map((file) => file.path)).toEqual([
      "AlphaDir\\a.ts",
      "beta/sub/deep.ts",
      "beta/A.ts",
      "beta/z.ts",
      "./Alpha.ts",
      "zeta.ts",
    ]);
  });

  it("filters files case-insensitively by path or rename oldPath and recomputes compaction and stats", () => {
    const files: WorkspaceGitCommitFile[] = [
      makeCommitFile("web/src/domains/workspace/gitGraphLayout.ts", {
        insertions: 15,
        deletions: 2,
      }),
      makeCommitFile("web/src/domains/workspace/useWorkspaceGitGraph.ts", {
        insertions: 40,
        deletions: 10,
      }),
      makeCommitFile("web/src/services/workspaceFilesApi.ts", {
        oldPath: "web/src/services/legacyFilesClient.ts",
        status: "R",
        insertions: 8,
        deletions: 1,
      }),
      makeCommitFile("assets/logo.png", {
        status: "A",
        insertions: null,
        deletions: null,
        isBinary: true,
      }),
    ];

    // Filter matching only gitGraphLayout collapses the whole web/src/domains/workspace chain
    const byName = buildGitChangedFileTree(files, "  GRAPHlayout ");
    expect(byName.totalCount).toBe(4);
    expect(byName.matchedCount).toBe(1);
    expect(byName.stats).toEqual({ insertions: 15, deletions: 2 });
    expect(byName.defaultExpandedPaths).toEqual(["web/src/domains/workspace"]);
    expect(byName.nodes[0]).toMatchObject({
      kind: "dir",
      name: "web/src/domains/workspace",
      path: "web/src/domains/workspace",
      fileCount: 1,
    });

    // Filter matches renamed oldPath
    const byOldPath = buildGitChangedFileTree(files, "LEGACYfiles");
    expect(byOldPath.matchedCount).toBe(1);
    expect(byOldPath.filteredFiles[0]?.path).toBe("web/src/services/workspaceFilesApi.ts");

    // Binary file null stats do not produce NaN
    const binaryOnly = buildGitChangedFileTree(files, ".png");
    expect(binaryOnly.matchedCount).toBe(1);
    expect(binaryOnly.stats).toEqual({ insertions: 0, deletions: 0 });
  });

  it("preserves generic WorkspaceChangedFile metadata and flattens tree according to expandedPaths", () => {
    const workingFiles: WorkspaceChangedFile[] = [
      {
        path: "src/app/main.ts",
        oldPath: null,
        status: "M",
        insertions: 6,
        deletions: 2,
        staged: true,
        unstaged: false,
        conflicted: false,
      },
      {
        path: "src/app/utils.ts",
        oldPath: null,
        status: "A",
        insertions: 12,
        deletions: 0,
        staged: false,
        unstaged: true,
        conflicted: false,
      },
      {
        path: "README.md",
        oldPath: null,
        status: "M",
        insertions: 1,
        deletions: 1,
        staged: false,
        unstaged: true,
        conflicted: false,
      },
    ];

    const tree = buildGitChangedFileTree(workingFiles);
    const expandedAll = flattenGitChangedFileTree(tree.nodes, new Set(tree.defaultExpandedPaths));
    expect(expandedAll.map((item) => [item.kind, item.path, item.depth])).toEqual([
      ["dir", "src/app", 0],
      ["file", "src/app/main.ts", 1],
      ["file", "src/app/utils.ts", 1],
      ["file", "README.md", 0],
    ]);
    const mainItem = expandedAll[1]!;
    expect(mainItem.kind).toBe("file");
    if (mainItem.kind === "file") {
      expect(mainItem.file.staged).toBe(true);
    }

    // Collapsing "src/app" hides its descendant files while keeping root files visible
    const collapsed = flattenGitChangedFileTree(tree.nodes, new Set());
    expect(
      collapsed.map((item) => [item.kind, item.path, item.kind === "dir" ? item.expanded : null]),
    ).toEqual([
      ["dir", "src/app", false],
      ["file", "README.md", null],
    ]);
  });
});
