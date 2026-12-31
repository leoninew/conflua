import { describe, expect, it } from "vitest";

import { highlightCodeHtml, normalizeCodeLanguage } from "@/domains/room/codeHighlight";

function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

describe("codeHighlight", () => {
  it("normalizes common language aliases and sanitizes unknown short names", () => {
    expect(normalizeCodeLanguage("TypeScript")).toBe("ts");
    expect(normalizeCodeLanguage("javascript")).toBe("js");
    expect(normalizeCodeLanguage("py")).toBe("python");
    expect(normalizeCodeLanguage("sh")).toBe("bash");
    expect(normalizeCodeLanguage("ps1")).toBe("powershell");
    expect(normalizeCodeLanguage("yml")).toBe("yaml");
    expect(normalizeCodeLanguage("c++")).toBe("cpp");
    expect(normalizeCodeLanguage("patch")).toBe("diff");
    expect(normalizeCodeLanguage("md")).toBe("markdown");
    expect(normalizeCodeLanguage("TOML")).toBe("toml");
    expect(normalizeCodeLanguage("  ")).toBe("");
  });

  it("highlights TypeScript/JavaScript, Python, Go, Rust, Java, C++, SQL, Shell, JSON, YAML, HTML, CSS, and Diff", () => {
    const tsHtml = highlightCodeHtml('const count: number = 42; // ok\nreturn "hi";', "ts", {
      escapeHtml,
    });
    expect(tsHtml).toContain('<span class="code-tok-keyword">const</span>');
    expect(tsHtml).toContain('<span class="code-tok-type">number</span>');
    expect(tsHtml).toContain('<span class="code-tok-number">42</span>');
    expect(tsHtml).toContain('<span class="code-tok-comment">// ok</span>');
    expect(tsHtml).toContain('<span class="code-tok-string">&quot;hi&quot;</span>');

    const pyHtml = highlightCodeHtml(
      'def greet(name: str) -> None:\n  # hi\n  return """ok"""',
      "py",
      {
        escapeHtml,
      },
    );
    expect(pyHtml).toContain('<span class="code-tok-keyword">def</span>');
    expect(pyHtml).toContain('<span class="code-tok-type">str</span>');
    expect(pyHtml).toContain('<span class="code-tok-comment"># hi</span>');
    expect(pyHtml).toContain(
      '<span class="code-tok-string">&quot;&quot;&quot;ok&quot;&quot;&quot;</span>',
    );

    const goHtml = highlightCodeHtml("func main() {\n\tvar n int = 1\n}", "golang", { escapeHtml });
    expect(goHtml).toContain('<span class="code-tok-keyword">func</span>');
    expect(goHtml).toContain('<span class="code-tok-type">int</span>');

    const rustHtml = highlightCodeHtml("pub fn run(x: usize) -> Option<u64> { Some(x) }", "rs", {
      escapeHtml,
    });
    expect(rustHtml).toContain('<span class="code-tok-keyword">pub</span>');
    expect(rustHtml).toContain('<span class="code-tok-type">usize</span>');

    const sqlHtml = highlightCodeHtml(
      "SELECT id, name FROM users WHERE age >= 18 -- active",
      "sql",
      {
        escapeHtml,
      },
    );
    expect(sqlHtml).toContain('<span class="code-tok-keyword">SELECT</span>');
    expect(sqlHtml).toContain('<span class="code-tok-number">18</span>');
    expect(sqlHtml).toContain('<span class="code-tok-comment">-- active</span>');

    const shHtml = highlightCodeHtml("pnpm test --watch # run\n$HOME", "bash", { escapeHtml });
    expect(shHtml).toContain('<span class="code-tok-flag">--watch</span>');
    expect(shHtml).toContain('<span class="code-tok-comment"># run</span>');
    expect(shHtml).toContain('<span class="code-tok-property">$HOME</span>');

    const jsonHtml = highlightCodeHtml('{"enabled": true, "count": 3}', "json", { escapeHtml });
    expect(jsonHtml).toContain('<span class="code-tok-property">&quot;enabled&quot;</span>');
    expect(jsonHtml).toContain('<span class="code-tok-keyword">true</span>');
    expect(jsonHtml).toContain('<span class="code-tok-number">3</span>');

    const yamlHtml = highlightCodeHtml("name: conflua # app\nretries: 3\nactive: true", "yml", {
      escapeHtml,
    });
    expect(yamlHtml).toContain('<span class="code-tok-property">name</span>');
    expect(yamlHtml).toContain('<span class="code-tok-comment"># app</span>');
    expect(yamlHtml).toContain('<span class="code-tok-number">3</span>');
    expect(yamlHtml).toContain('<span class="code-tok-keyword">true</span>');

    const htmlOut = highlightCodeHtml('<div class="card">hi</div>', "html", { escapeHtml });
    expect(htmlOut).toContain('<span class="code-tok-keyword">div</span>');
    expect(htmlOut).toContain('<span class="code-tok-property">class</span>');
    expect(htmlOut).toContain('<span class="code-tok-string">&quot;card&quot;</span>');

    const cssHtml = highlightCodeHtml(".card { color: #fff; gap: 8px; }", "css", { escapeHtml });
    expect(cssHtml).toContain('<span class="code-tok-property">color</span>');
    expect(cssHtml).toContain('<span class="code-tok-number">#fff</span>');
    expect(cssHtml).toContain('<span class="code-tok-number">8px</span>');

    const diffHtml = highlightCodeHtml("@@ -1,2 +1,2 @@\n-old\n+new\n context", "diff", {
      escapeHtml,
    });
    expect(diffHtml).toContain('<span class="code-tok-diff-hunk">@@ -1,2 +1,2 @@</span>');
    expect(diffHtml).toContain('<span class="code-tok-diff-del">-old</span>');
    expect(diffHtml).toContain('<span class="code-tok-diff-add">+new</span>');
  });

  it("escapes HTML and composes orthogonally with search keyword <mark> tags", () => {
    const html = highlightCodeHtml('const token = "<script>token</script>";', "ts", {
      highlightKeyword: "token",
      escapeHtml,
    });

    expect(html).not.toContain("<script>");
    expect(html).toContain("&lt;script&gt;");
    expect(html).toContain('<span class="code-tok-keyword">const</span>');
    expect(html).toContain(' <mark class="search-highlight">token</mark> = ');
    expect(html).toContain(
      '<span class="code-tok-string">&quot;&lt;script&gt;<mark class="search-highlight">token</mark>&lt;/script&gt;&quot;</span>',
    );

    const multiHtml = highlightCodeHtml("const alpha = beta;", "ts", {
      highlightKeyword: ["alpha", "beta"],
      escapeHtml,
    });
    expect(multiHtml).toContain('<mark class="search-highlight">alpha</mark>');
    expect(multiHtml).toContain('<mark class="search-highlight">beta</mark>');
  });

  it("bypasses syntax tokenization for oversized (>40KB) code blocks while preserving HTML escaping and search highlights", () => {
    const huge = `const marker = "<tag>";\n${"const x = 12345;\n".repeat(3000)}`;
    expect(huge.length).toBeGreaterThan(40 * 1024);

    const html = highlightCodeHtml(huge, "ts", {
      highlightKeyword: "marker",
      escapeHtml,
    });
    expect(html).not.toContain('<span class="code-tok-');
    expect(html).toContain("&lt;tag&gt;");
    expect(html).toContain('<mark class="search-highlight">marker</mark>');
  });
});
