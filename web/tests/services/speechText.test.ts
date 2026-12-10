import { describe, expect, it } from "vitest";

import { detectSpeechLang, prepareSpeechText, splitSpeechChunks } from "@/services/speechText";

describe("speechText", () => {
  it("strips code blocks, markdown markers, links, and raw URLs while preserving readable text", () => {
    const markdown = [
      "## 修复完成",
      "",
      "已完成 **自动朗读**，详情见 [设计文档](https://example.com/spec) 和 https://example.com/raw。",
      "",
      "```ts",
      "const hidden = 'do not read code';",
      "```",
      "",
      "- 保留 `speechText.ts` 文件名",
      "- > 支持引用内容",
      "![预览图](https://example.com/a.png)",
    ].join("\n");

    const cleaned = prepareSpeechText(markdown);
    expect(cleaned).toContain("修复完成");
    expect(cleaned).toContain("已完成 自动朗读，详情见 设计文档 和 。");
    expect(cleaned).toContain("保留 speechText.ts 文件名");
    expect(cleaned).toContain("支持引用内容");
    expect(cleaned).toContain("预览图");
    expect(cleaned).not.toContain("do not read code");
    expect(cleaned).not.toContain("https://");
    expect(cleaned).not.toContain("**");
    expect(cleaned).not.toContain("```");
    expect(cleaned).not.toContain("`");
  });

  it("returns empty string when content has only code fences or raw URLs", () => {
    expect(prepareSpeechText('```json\n{"ok":true}\n```')).toBe("");
    expect(prepareSpeechText("https://example.com/only-link")).toBe("");
  });

  it("splits long prose into bounded sentence chunks", () => {
    const longText =
      "第一句已完成检查。第二句准备开始构建。第三句输出验证报告，包含很多需要拆分的细节内容，以确保不会触发浏览器长文本静默截断。";
    const chunks = splitSpeechChunks(longText, 24);
    expect(chunks.length).toBeGreaterThan(2);
    for (const chunk of chunks) {
      expect(chunk.length).toBeLessThanOrEqual(24);
      expect(chunk.trim().length).toBeGreaterThan(0);
    }
  });

  it("detects Chinese vs English speech language with locale fallback", () => {
    expect(detectSpeechLang("你好，世界", "en")).toBe("zh-CN");
    expect(detectSpeechLang("Build passed cleanly.", "zh-CN")).toBe("en-US");
    expect(detectSpeechLang("12345", "en")).toBe("en-US");
    expect(detectSpeechLang("12345", "zh-CN")).toBe("zh-CN");
  });
});
