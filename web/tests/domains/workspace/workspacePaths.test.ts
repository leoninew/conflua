import { describe, expect, it } from "vitest";

import {
  fileBaseName,
  fileParentDir,
  formatFileSize,
  formatLanguageLabel,
  formatStatusLetter,
  inferLanguageFromPath,
  isMarkdownPath,
  makeTabKey,
  normalizeRelativePath,
  shortRootBadge,
  statusTone,
  summarizeRootChanges,
} from "@/domains/workspace/workspacePaths";

describe("workspacePaths", () => {
  it("normalizes relative paths and extracts names/directories", () => {
    expect(normalizeRelativePath("./src\\conflua\\routes.py")).toBe("src/conflua/routes.py");
    expect(normalizeRelativePath("/README.md")).toBe("README.md");
    expect(fileBaseName("src/conflua/routes.py")).toBe("routes.py");
    expect(fileParentDir("src/conflua/routes.py")).toBe("src/conflua");
    expect(fileParentDir("README.md")).toBe("");
  });

  it("detects markdown files and infers monaco languages", () => {
    expect(isMarkdownPath("docs/plan.md")).toBe(true);
    expect(isMarkdownPath("GUIDE.MDX")).toBe(true);
    expect(isMarkdownPath("notes.markdown")).toBe(true);
    expect(isMarkdownPath("src/app.ts")).toBe(false);

    expect(inferLanguageFromPath("src/app.ts")).toBe("typescript");
    expect(inferLanguageFromPath("src/View.vue")).toBe("html");
    expect(inferLanguageFromPath("script.unknown", "py")).toBe("python");
    expect(inferLanguageFromPath("Dockerfile")).toBe("dockerfile");
    expect(inferLanguageFromPath("README.txt")).toBe("plaintext");

    expect(formatLanguageLabel("docs/plan.md", "markdown")).toBe("Markdown");
    expect(formatLanguageLabel("src/View.vue", "html")).toBe("Vue");
    expect(formatLanguageLabel(".env.local", "dotenv")).toBe("ENV");
    expect(formatLanguageLabel("pyproject.toml", "toml")).toBe("TOML");
    expect(formatLanguageLabel("alembic.ini", "ini")).toBe("INI");
    expect(formatLanguageLabel("src/app.ts", "typescript")).toBe("TypeScript");
    expect(formatLanguageLabel("README.txt")).toBe("Plain Text");
  });

  it("creates distinct tab keys per (rootId, path, viewKind)", () => {
    const previewMain = makeTabKey("main", "docs/plan.md", "preview");
    const sourceMain = makeTabKey("main", "docs/plan.md", "source");
    const previewWt = makeTabKey("channel:ch-1", "docs/plan.md", "preview");
    const diffWt = makeTabKey("channel:ch-1", "docs/plan.md", "diff");

    expect(new Set([previewMain, sourceMain, previewWt, diffWt]).size).toBe(4);
  });

  it("formats badges, file sizes, status letters, and change summaries", () => {
    expect(shortRootBadge({ kind: "main", label: "conflua" }, "主工作区")).toBe("主工作区");
    expect(shortRootBadge({ kind: "worktree", label: "conflua-wb", channelName: "file-wb" })).toBe(
      "file-wb",
    );
    expect(formatFileSize(512)).toBe("512 B");
    expect(formatFileSize(2048)).toBe("2.0 KB");
    expect(formatFileSize(3 * 1024 * 1024)).toBe("3.00 MB");

    expect(formatStatusLetter("?")).toBe("U");
    expect(formatStatusLetter("??")).toBe("U");
    expect(formatStatusLetter("A")).toBe("A");
    expect(formatStatusLetter("MM")).toBe("M");
    expect(formatStatusLetter("D")).toBe("D");
    expect(statusTone("?")).toBe("untracked");
    expect(statusTone("??")).toBe("untracked");
    expect(statusTone("A")).toBe("added");
    expect(statusTone("D")).toBe("deleted");
    expect(statusTone("R100")).toBe("renamed");

    expect(
      summarizeRootChanges({
        files: [
          { path: "a.ts", oldPath: null, status: "M", insertions: 10, deletions: 3 },
          { path: "b.ts", oldPath: null, status: "A", insertions: 25, deletions: null },
        ],
      }),
    ).toEqual({ count: 2, insertions: 35, deletions: 3 });
  });
});
