import { describe, expect, it } from "vitest";
import {
  formatSkillReference,
  inlineSkills,
  messageText,
  referencedCapabilities,
  removeInlineSkill,
  skillQueryAt,
  withoutInlineSkills,
} from "@/domains/room/inlineSkills";
import { renderMessage } from "@/domains/room/messageMarkdown";
import { enableRemoteMode, resetRemoteContextForTest } from "@/services/remoteContext";
import type { SkillReference } from "@/services/roomApi";

const check: SkillReference = { type: "skill", id: "skill-check", name: "dev-check" };
const fix: SkillReference = { type: "skill", id: "skill-fix", name: "dev-fix" };

describe("skill picker query", () => {
  it.each([
    { content: "/", before: "", text: "" },
    { content: "/dev-check", before: "", text: "dev-check" },
    { content: "请检查消息 /", before: "请检查消息 ", text: "" },
    { content: "第一行\n/dev-check", before: "第一行\n", text: "dev-check" },
    { content: "第一行\t/dev", before: "第一行\t", text: "dev" },
    { content: "第一行\n第二行 /dev", before: "第一行\n第二行 ", text: "dev" },
    { content: "请检查：/dev-check", before: "请检查：", text: "dev-check" },
    { content: "好的，/dev-check", before: "好的，", text: "dev-check" },
    { content: "先这样。/dev-check", before: "先这样。", text: "dev-check" },
    { content: "message！/dev-check", before: "message！", text: "dev-check" },
    { content: "用哪个？/dev-check", before: "用哪个？", text: "dev-check" },
    { content: "第一步；/dev-check", before: "第一步；", text: "dev-check" },
    { content: "或、/dev-check", before: "或、", text: "dev-check" },
    { content: "请用（/dev-check", before: "请用（", text: "dev-check" },
    { content: "按【/dev-check", before: "按【", text: "dev-check" },
    { content: "推荐「/dev-check", before: "推荐「", text: "dev-check" },
    { content: "使用“/dev-check", before: "使用“", text: "dev-check" },
    { content: "下一步——/dev-check", before: "下一步——", text: "dev-check" },
    { content: "等等……/dev-check", before: "等等……", text: "dev-check" },
    { content: "好的～/dev-check", before: "好的～", text: "dev-check" },
  ])("opens at a valid boundary and preserves it: $content", ({ content, before, text }) => {
    const query = skillQueryAt(content, content.length);
    expect(query).toEqual({ start: before.length, end: content.length, text });
    const replacement =
      content.slice(0, query!.start) + formatSkillReference(check) + content.slice(query!.end);
    expect(replacement).toBe(before + formatSkillReference(check));
  });

  it("replaces the whole query when the caret is inside its name", () => {
    const content = "正文 /dev-check 后面的消息";
    const query = skillQueryAt(content, "正文 /dev".length);
    expect(query).toEqual({ start: 3, end: "正文 /dev-check".length, text: "dev" });
    expect(content.slice(0, query!.start) + content.slice(query!.end)).toBe("正文  后面的消息");

    const quoted = "推荐「/dev-check」给成员";
    const quotedQuery = skillQueryAt(quoted, "推荐「/dev".length);
    expect(quotedQuery).toEqual({ start: 3, end: "推荐「/dev-check".length, text: "dev" });
    expect(quoted.slice(0, quotedQuery!.start) + quoted.slice(quotedQuery!.end)).toBe(
      "推荐「」给成员",
    );
  });

  it("does not trigger between double slashes or inside multi-segment paths", () => {
    expect(skillQueryAt("//", 1)).toBeUndefined();
    expect(skillQueryAt("//dev", 1)).toBeUndefined();
    expect(skillQueryAt("正文 //dev", "正文 /".length)).toBeUndefined();
    expect(skillQueryAt("/api/v1/users", "/api".length)).toBeUndefined();
    expect(skillQueryAt("请看 /api/v1/users", "请看 /api".length)).toBeUndefined();
    expect(skillQueryAt("请看：/api/v1/users", "请看：/api".length)).toBeUndefined();
  });

  it.each([
    "正常正文",
    "正文/dev",
    "a/b",
    "1/2",
    "$dev",
    "https://example.com",
    "https://example.com/path",
    "https://example.com/{id}/path",
    "C:/Users/dev",
    "//comment",
    "tenant/{tenant_code}/question",
    "请检查消息(/",
    "（甲）/（乙）",
    "“A”/“B”",
    "🙂/",
    "./script",
    "../path",
    "~/dir",
    "</div>",
    "items[0]/name",
    "foo_bar/baz",
    "foo-bar/baz",
    '"/etc/hosts"',
  ])("does not open a skill query for %s", (content) => {
    expect(skillQueryAt(content, content.length)).toBeUndefined();
  });
});

describe("inline skill format", () => {
  it("records a position in text that survives earlier edits and Unicode", () => {
    const marker = formatSkillReference(check);
    const content = `新增内容🙂\n在这里 ${marker} 检查`;
    expect(inlineSkills(content)).toEqual([
      {
        id: check.id,
        start: content.indexOf(marker),
        end: content.indexOf(marker) + marker.length,
      },
    ]);
    expect(messageText(content, [check])).toBe("新增内容🙂\n在这里 $dev-check 检查");
  });

  it("escapes names while keeping identity independent of the editable label", () => {
    const marker = formatSkillReference({ ...check, name: "a[b]\\c" });
    expect(inlineSkills(marker).map((reference) => reference.id)).toEqual([check.id]);
    expect(messageText(marker, [check])).toBe("$dev-check");
  });

  it("removes all occurrences of a skill while preserving literal examples and other skills", () => {
    const content = `${formatSkillReference(check)} 文本 ${formatSkillReference(fix)} ${formatSkillReference(check)} \`${formatSkillReference(check)}\``;
    expect(removeInlineSkill(content, check.id)).toBe(
      ` 文本 ${formatSkillReference(fix)}  \`${formatSkillReference(check)}\``,
    );
    expect(referencedCapabilities(content, [check, fix, check])).toEqual([check, fix]);
    expect(referencedCapabilities(removeInlineSkill(content, check.id), [check, fix])).toEqual([
      fix,
    ]);
    // A restored marker can reuse its selected identity after native textarea undo.
    expect(referencedCapabilities(content, [check, fix])).toEqual([check, fix]);
    expect(
      referencedCapabilities(`${formatSkillReference(fix)} ${formatSkillReference(check)}`, [
        check,
        fix,
        { type: "mcp_server", id: "mcp-example", name: "Example" },
      ]),
    ).toEqual([fix, check, { type: "mcp_server", id: "mcp-example", name: "Example" }]);
  });

  it("treats only skill markers as an empty body and preserves ordinary content", () => {
    expect(withoutInlineSkills(` ${formatSkillReference(check)}\n`)).toBe(" \n");
    expect(withoutInlineSkills(`检查 ${formatSkillReference(check)}`)).toBe("检查 ");
  });
});

describe("message skill rendering", () => {
  it("renders repeated skill chips in place and avoids a duplicate list above the body", () => {
    const rendered = renderMessage(
      `前 ${formatSkillReference(check)} 中 ${formatSkillReference(check)} 后`,
      [check, fix],
    );
    expect(rendered.html.match(/class="message-skill-chip"/g)).toHaveLength(2);
    expect(rendered.html).toMatch(/前 <span class="message-skill-chip"/);
    expect(rendered.html).toContain("</span></span> 中 <span");
    expect(rendered.html).toContain("</span></span> 后");
    expect(rendered.remainingCapabilities).toEqual([fix]);
  });

  it("leaves code, escaped examples, images, and unknown references literal", () => {
    const marker = formatSkillReference(check);
    for (const content of [
      `\`${marker}\``,
      `\`\`\`\n${marker}\n\`\`\``,
      `\\${marker}`,
      `!${marker}`,
    ]) {
      expect(renderMessage(content, [check]).html).not.toContain('class="message-skill-chip"');
    }
    expect(renderMessage(marker).html).not.toContain('class="message-skill-chip"');
  });

  it("escapes untrusted names and keeps ordinary Markdown rendering", () => {
    const rendered = renderMessage(`**加粗** ${formatSkillReference(check)}`, [
      { ...check, name: '\"><img src=x onerror="alert(1)">' },
    ]);
    expect(rendered.html).toContain("<strong>加粗</strong>");
    expect(rendered.html).toContain("&lt;img");
    expect(rendered.html).not.toContain("<img");
  });

  it("appends ?instance= to rendered /api/ image src in remote mode without changing Markdown source", () => {
    const source =
      "截图 ![shot](/api/channel/01ABC23456789/image/img-0123456789abcdef0123456789abcdef) 与外链 ![ext](https://example.com/a.png)";
    expect(renderMessage(source).html).toContain(
      'src="/api/channel/01ABC23456789/image/img-0123456789abcdef0123456789abcdef"',
    );

    try {
      enableRemoteMode("pc-home-01");
      const remoteHtml = renderMessage(source).html;
      expect(remoteHtml).toContain(
        'src="/api/channel/01ABC23456789/image/img-0123456789abcdef0123456789abcdef?instance=pc-home-01"',
      );
      expect(remoteHtml).toContain('src="https://example.com/a.png"');
      expect(source).not.toContain("instance=");
    } finally {
      resetRemoteContextForTest();
    }
  });
});
