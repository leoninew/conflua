import { afterEach, describe, expect, it } from "vitest";
import { createSSRApp, h } from "vue";
import { renderToString } from "vue/server-renderer";

import ComposerAutocompletePopup from "@/domains/room/ComposerAutocompletePopup.vue";
import type { ComposerQuery } from "@/domains/room/composerQuery";
import type { ComposerCatalog } from "@/domains/room/useRoomCapabilities";
import { createAppI18n, i18n, type ResolvedLanguage } from "@/i18n";

const initialLocale = i18n.global.locale.value;

afterEach(() => {
  i18n.global.locale.value = initialLocale;
});

async function renderPopup(options: {
  query: ComposerQuery;
  catalog?: ComposerCatalog;
  locale?: ResolvedLanguage;
}): Promise<string> {
  const locale = options.locale ?? "zh-CN";
  i18n.global.locale.value = locale;
  const app = createSSRApp({
    render: () =>
      h(ComposerAutocompletePopup, {
        query: options.query,
        ready: true,
        sending: false,
        agentMembers: [],
        members: [],
        sessions: [],
        catalog: options.catalog,
      }),
  });
  app.use(createAppI18n(locale));
  return renderToString(app);
}

describe("ComposerAutocompletePopup status line", () => {
  it("renders a single deduplicated load-failure line without stacking noSkills", async () => {
    const html = await renderPopup({
      query: { kind: "skill", text: "", bare: true },
      catalog: {
        skills: [],
        skillsLoading: false,
        issues: [{ key: "errors.skills" }, { key: "errors.skills" }],
      },
      locale: "zh-CN",
    });

    const statusParagraphs = html.match(/<p[^>]*>[\s\S]*?<\/p>/g) ?? [];
    expect(statusParagraphs).toHaveLength(1);
    expect(html).toContain("Skill 目录加载失败，请刷新重试。");
    expect(html).not.toContain("未找到可选 Skill");

    const enHtml = await renderPopup({
      query: { kind: "skill", text: "", bare: true },
      catalog: {
        skills: [],
        skillsLoading: false,
        issues: [{ key: "errors.skills" }],
      },
      locale: "en",
    });
    expect(enHtml.match(/<p[^>]*>[\s\S]*?<\/p>/g) ?? []).toHaveLength(1);
    expect(enHtml).toContain("Could not load the skill catalog. Refresh to try again.");
    expect(enHtml).not.toContain("No skills found");
  });

  it("renders a single loading line while skills are loading", async () => {
    const html = await renderPopup({
      query: { kind: "skill", text: "", bare: true },
      catalog: {
        skills: [],
        skillsLoading: true,
        issues: [{ key: "errors.skills" }],
      },
      locale: "zh-CN",
    });

    expect(html.match(/<p[^>]*>[\s\S]*?<\/p>/g) ?? []).toHaveLength(1);
    expect(html).toContain("正在加载 Skill…");
    expect(html).not.toContain("Skill 目录加载失败");
  });

  it("keeps options visible with a single issue line on partial catalog failure", async () => {
    const html = await renderPopup({
      query: { kind: "skill", text: "", bare: true },
      catalog: {
        skills: [
          {
            type: "skill",
            id: "check",
            name: "check",
            displayName: "check",
            description: "Run checks",
            scope: "user",
            source: "plugin",
            pluginId: null,
            enabled: true,
          },
        ],
        skillsLoading: false,
        issues: [{ key: "errors.skills" }],
      },
      locale: "zh-CN",
    });

    expect(html).toContain("check");
    expect(html.match(/<p[^>]*>[\s\S]*?<\/p>/g) ?? []).toHaveLength(1);
    expect(html).toContain("Skill 目录加载失败，请刷新重试。");
    expect(html).not.toContain("未找到可选 Skill");
  });

  it("keeps empty member picker status intact", async () => {
    const html = await renderPopup({
      query: { kind: "member", text: "" },
      locale: "zh-CN",
    });

    expect(html.match(/<p[^>]*>[\s\S]*?<\/p>/g) ?? []).toHaveLength(1);
    expect(html).toContain("未找到可选成员");
  });
});
