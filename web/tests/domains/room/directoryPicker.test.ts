import { describe, expect, it } from "vitest";

import {
  deriveProjectNameFromPath,
  deriveQuickParentPaths,
  extractParentDirectoryPath,
  filterDirectoryEntries,
  formatDirectoryChipLabel,
  formatDirectoryDisplayPath,
  normalizeDirectoryCompareKey,
  parseDirectoryBreadcrumbs,
} from "@/domains/room/directoryPicker";

describe("directoryPicker helpers", () => {
  it("splits Windows and POSIX paths into navigable breadcrumbs", () => {
    expect(parseDirectoryBreadcrumbs("D:/SourceCodes/mywork")).toEqual([
      { label: "D:", path: "D:/" },
      { label: "SourceCodes", path: "D:/SourceCodes" },
      { label: "mywork", path: "D:/SourceCodes/mywork" },
    ]);
    expect(parseDirectoryBreadcrumbs("D:\\SourceCodes\\mywork\\")).toEqual([
      { label: "D:", path: "D:/" },
      { label: "SourceCodes", path: "D:/SourceCodes" },
      { label: "mywork", path: "D:/SourceCodes/mywork" },
    ]);
    expect(parseDirectoryBreadcrumbs("D:/")).toEqual([{ label: "D:", path: "D:/" }]);
    expect(parseDirectoryBreadcrumbs("D:")).toEqual([{ label: "D:", path: "D:/" }]);

    expect(parseDirectoryBreadcrumbs("/Users/alice/app")).toEqual([
      { label: "/", path: "/" },
      { label: "Users", path: "/Users" },
      { label: "alice", path: "/Users/alice" },
      { label: "app", path: "/Users/alice/app" },
    ]);
    expect(parseDirectoryBreadcrumbs("/")).toEqual([{ label: "/", path: "/" }]);
    expect(parseDirectoryBreadcrumbs("   ")).toEqual([]);
  });

  it("derives project names from leaf folders, ignores roots, and clamps to 80 chars", () => {
    expect(deriveProjectNameFromPath("D:/SourceCodes/mywork/conflua")).toBe("conflua");
    expect(deriveProjectNameFromPath("D:\\SourceCodes\\mywork\\conflua\\")).toBe("conflua");
    expect(deriveProjectNameFromPath("/Users/alice/my-app/")).toBe("my-app");
    expect(deriveProjectNameFromPath("D:/")).toBe("");
    expect(deriveProjectNameFromPath("D:")).toBe("");
    expect(deriveProjectNameFromPath("/")).toBe("");
    expect(deriveProjectNameFromPath("   ")).toBe("");

    const longName = "a".repeat(95);
    expect(deriveProjectNameFromPath(`/work/${longName}`)).toBe("a".repeat(80));
  });

  it("normalizes compare keys with Windows case-insensitivity and POSIX case-sensitivity", () => {
    expect(normalizeDirectoryCompareKey("D:\\SourceCodes\\Conflua\\")).toBe(
      normalizeDirectoryCompareKey("d:/sourcecodes/conflua"),
    );
    expect(normalizeDirectoryCompareKey("D:/")).toBe("d:/");
    expect(normalizeDirectoryCompareKey("d:")).toBe("d:/");

    expect(normalizeDirectoryCompareKey("/Users/Alice/App/")).toBe("/Users/Alice/App");
    expect(normalizeDirectoryCompareKey("/Users/Alice/App")).not.toBe(
      normalizeDirectoryCompareKey("/users/alice/app"),
    );
    expect(normalizeDirectoryCompareKey("/")).toBe("/");
  });

  it("extracts parent paths and ranks frequent unique quick parents with exclusions and limit", () => {
    expect(extractParentDirectoryPath("D:/SourceCodes/mywork/conflua")).toBe(
      "D:/SourceCodes/mywork",
    );
    expect(extractParentDirectoryPath("D:/conflua")).toBe("D:/");
    expect(extractParentDirectoryPath("D:/")).toBeNull();
    expect(extractParentDirectoryPath("/Users/alice/conflua")).toBe("/Users/alice");
    expect(extractParentDirectoryPath("/conflua")).toBe("/");
    expect(extractParentDirectoryPath("/")).toBeNull();

    const rooms = [
      { workspacePath: "D:/other/a", rawWorkspacePath: "D:\\other\\a" },
      {
        workspacePath: "D:/SourceCodes/mywork/conflua",
        rawWorkspacePath: "D:\\SourceCodes\\mywork\\conflua",
      },
      {
        workspacePath: "d:/sourcecodes/mywork/gate",
        rawWorkspacePath: "d:\\sourcecodes\\mywork\\gate",
      },
      { workspacePath: "C:/Users/leon/demo", rawWorkspacePath: "C:\\Users\\leon\\demo" },
      { workspacePath: "D:/root-only", rawWorkspacePath: "D:\\root-only" },
      { workspacePath: "E:/lab/one", rawWorkspacePath: "E:\\lab\\one" },
      { workspacePath: "F:/code/two", rawWorkspacePath: "F:\\code\\two" },
      { workspacePath: "G:/extra/three", rawWorkspacePath: "G:\\extra\\three" },
      { workspacePath: "D:/", rawWorkspacePath: "D:\\" },
    ];

    expect(deriveQuickParentPaths(rooms, ["C:/Users/leon", "D:/"])).toEqual([
      "D:/SourceCodes/mywork",
      "D:/other",
      "E:/lab",
      "F:/code",
    ]);
  });

  it("filters directory entries case-insensitively and formats chip labels", () => {
    const entries = [
      { name: "Conflua", path: "D:/work/Conflua", hidden: false },
      { name: ".git", path: "D:/work/.git", hidden: true },
      { name: "gate-proxy", path: "D:/work/gate-proxy", hidden: false },
    ];

    expect(filterDirectoryEntries(entries, "")).toEqual(entries);
    expect(filterDirectoryEntries(entries, "  CON  ")).toEqual([entries[0]]);
    expect(filterDirectoryEntries(entries, "missing")).toEqual([]);

    expect(formatDirectoryChipLabel("D:/SourceCodes/mywork")).toBe("mywork");
    expect(formatDirectoryChipLabel("D:/")).toBe("D:");
    expect(formatDirectoryChipLabel("/")).toBe("/");

    expect(formatDirectoryDisplayPath("D:/SourceCodes/mywork")).toBe("D:\\SourceCodes\\mywork");
    expect(formatDirectoryDisplayPath("D:/")).toBe("D:\\");
    expect(formatDirectoryDisplayPath("D:\\SourceCodes\\mywork\\")).toBe("D:\\SourceCodes\\mywork");
    expect(formatDirectoryDisplayPath("/Users/alice/app")).toBe("/Users/alice/app");
    expect(formatDirectoryDisplayPath("/")).toBe("/");
    expect(formatDirectoryDisplayPath("   ")).toBe("");
  });
});
