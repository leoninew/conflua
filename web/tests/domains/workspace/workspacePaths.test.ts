import { describe, expect, it } from "vitest";

import {
  fileBaseName,
  fileParentDir,
  formatFileSize,
  formatLanguageLabel,
  formatStatusLetter,
  inferLanguageFromPath,
  isImagePath,
  isMarkdownPath,
  isPreviewablePath,
  isSvgPath,
  makeTabKey,
  normalizeRelativePath,
  parseMarkdownLineFragment,
  resolveRelativeAssetPath,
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
    expect(formatLanguageLabel("assets/logo.png")).toBe("PNG");
    expect(formatLanguageLabel("assets/photo.jpg")).toBe("JPEG");
    expect(formatLanguageLabel("assets/photo.jpeg")).toBe("JPEG");
    expect(formatLanguageLabel("assets/anim.gif")).toBe("GIF");
    expect(formatLanguageLabel("assets/hero.webp")).toBe("WebP");
    expect(formatLanguageLabel("assets/icon.svg", "xml")).toBe("SVG");
    expect(formatLanguageLabel("assets/favicon.ico")).toBe("ICO");
    expect(formatLanguageLabel("assets/raw.bmp")).toBe("BMP");
    expect(formatLanguageLabel("assets/next.avif")).toBe("AVIF");
  });

  it("detects whitelisted image paths, svg paths, and resolves safe relative asset paths", () => {
    for (const ext of ["png", "jpg", "jpeg", "gif", "webp", "svg", "ico", "bmp", "avif"]) {
      expect(isImagePath(`assets/demo.${ext}`), ext).toBe(true);
    }
    expect(isImagePath("assets/DEMO.PNG")).toBe(true);
    expect(isImagePath("docs/readme.md")).toBe(false);
    expect(isImagePath("assets/archive.zip")).toBe(false);

    expect(isSvgPath("assets/icon.svg")).toBe(true);
    expect(isSvgPath("assets/logo.png")).toBe(false);

    expect(isPreviewablePath("docs/plan.md")).toBe(true);
    expect(isPreviewablePath("assets/icon.svg")).toBe(true);
    expect(isPreviewablePath("assets/logo.png")).toBe(false);
    expect(isPreviewablePath("src/app.ts")).toBe(false);

    expect(resolveRelativeAssetPath("docs/plan/spec.md", "./img/arch.png#top?v=1")).toBe(
      "docs/plan/img/arch.png",
    );
    expect(resolveRelativeAssetPath("docs/plan/spec.md", "../assets/my%20pic.webp")).toBe(
      "docs/assets/my pic.webp",
    );
    expect(resolveRelativeAssetPath("", "screenshots/home.jpg")).toBe("screenshots/home.jpg");
    expect(resolveRelativeAssetPath("docs/a.md", "img/100%bad.png")).toBe("docs/img/100%bad.png");

    expect(resolveRelativeAssetPath("docs/a.md", "https://example.com/a.png")).toBeNull();
    expect(resolveRelativeAssetPath("docs/a.md", "http://example.com/a.png")).toBeNull();
    expect(resolveRelativeAssetPath("docs/a.md", "mailto:test@example.com")).toBeNull();
    expect(resolveRelativeAssetPath("docs/a.md", "javascript:alert(1)")).toBeNull();
    expect(resolveRelativeAssetPath("docs/a.md", "data:image/png;base64,AAA")).toBeNull();
    expect(resolveRelativeAssetPath("docs/a.md", "vbscript:msgbox(1)")).toBeNull();
    expect(resolveRelativeAssetPath("docs/a.md", "file:///C:/secret.png")).toBeNull();
    expect(resolveRelativeAssetPath("docs/a.md", "/etc/passwd")).toBeNull();
    expect(resolveRelativeAssetPath("docs/a.md", "C:/Windows/a.png")).toBeNull();
    expect(resolveRelativeAssetPath("docs/a.md", "\\\\server\\share\\a.png")).toBeNull();
    expect(resolveRelativeAssetPath("docs/a.md", "../../outside.png")).toBeNull();
    expect(resolveRelativeAssetPath("", ".git/logo.png")).toBeNull();
    expect(resolveRelativeAssetPath("docs/a.md", "#only-hash")).toBeNull();

    expect(parseMarkdownLineFragment("docs/a.ts#L42")).toEqual({ line: 42 });
    expect(parseMarkdownLineFragment("docs/a.ts#L10C3-L20C5")).toEqual({ line: 10, column: 3 });
    expect(parseMarkdownLineFragment("docs/a.ts#section-title")).toBeNull();
    expect(parseMarkdownLineFragment("docs/a.ts")).toBeNull();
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
