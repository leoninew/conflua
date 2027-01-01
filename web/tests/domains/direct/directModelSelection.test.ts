import { describe, expect, it } from "vitest";

import {
  formatDirectSwitchNotice,
  resolveAvailableRuntimeModels,
  resolveDefaultSelectionForRuntime,
  resolvePreferredRuntime,
  runtimeDisplayName,
  runtimeIconName,
  stepIconName,
  stepStatusTone,
} from "@/domains/direct/directModelSelection";
import { createAppI18n } from "@/i18n";
import type { SessionModelOption } from "@/services/roomApi";

const models: SessionModelOption[] = [
  {
    id: "m1",
    model: "claude-sonnet-4-6",
    displayName: "Claude Sonnet 4.6",
    description: "",
    defaultReasoningEffort: "medium",
    supportedReasoningEfforts: ["low", "medium", "high"],
  },
  {
    id: "m2",
    model: "claude-opus-4-6",
    displayName: "Claude Opus 4.6",
    description: "",
    defaultReasoningEffort: "high",
    supportedReasoningEfforts: ["medium", "high"],
  },
];

describe("directModelSelection", () => {
  it("resolves allowed runtime models, defaults, and preferred available runtime", () => {
    const filtered = resolveAvailableRuntimeModels(models, { models: ["claude-opus-4-6"] });
    expect(filtered.map((m) => m.model)).toEqual(["claude-opus-4-6"]);

    const defaults = resolveDefaultSelectionForRuntime("claude", models, {
      path: "",
      permission: "full-access",
      models: [],
      defaultModel: "claude-opus-4-6",
      modelReasoningEfforts: { "claude-opus-4-6": "medium" },
    });
    expect(defaults).toEqual({
      runtime: "claude",
      model: "claude-opus-4-6",
      reasoningEffort: "medium",
    });

    expect(
      resolvePreferredRuntime({
        codex: "unavailable",
        antigravity: "unavailable",
        grok: "available",
        claude: "available",
      }),
    ).toBe("grok");
    expect(
      resolvePreferredRuntime({
        codex: "unavailable",
        antigravity: "unavailable",
        grok: "unavailable",
        claude: "unavailable",
      }),
    ).toBeUndefined();
  });

  it("formats agent_switched system_notice strictly from directMeta (ignoring senderName)", () => {
    const zh = createAppI18n("zh-CN");
    const en = createAppI18n("en");

    expect(
      formatDirectSwitchNotice(
        {
          noticeKind: "agent_switched",
          runtime: "claude",
          model: "claude-sonnet-4-6",
          previousRuntime: "codex",
          previousModel: "gpt-5.4",
        },
        "fallback text",
        zh.global.t,
      ),
    ).toBe("已切换至 Claude Code（claude-sonnet-4-6）· 将以新上下文继续对话");

    expect(
      formatDirectSwitchNotice(
        { noticeKind: "agent_switched", runtime: "grok", model: null },
        "fallback text",
        en.global.t,
      ),
    ).toBe("Switched to Grok Build · Continuing with a fresh context");

    expect(formatDirectSwitchNotice(null, "custom notice", en.global.t)).toBe("custom notice");
  });

  it("maps step kinds, statuses, and runtime metadata", () => {
    const en = createAppI18n("en");
    expect(stepIconName("reasoning")).toBe("brain");
    expect(stepIconName("command")).toBe("terminal");
    expect(stepIconName("file_change")).toBe("file-diff");
    expect(stepIconName("mcp")).toBe("plug");
    expect(stepIconName("web_search")).toBe("globe");
    expect(stepIconName("plan")).toBe("list-checks");
    expect(stepIconName("tool")).toBe("wrench");

    expect(stepStatusTone("running")).toBe("muted");
    expect(stepStatusTone("completed")).toBe("success");
    expect(stepStatusTone("failed")).toBe("danger");

    expect(runtimeIconName("claude")).toBe("claude");
    expect(runtimeIconName("unknown")).toBe("bot");
    expect(runtimeDisplayName("codex", en.global.t)).toBe("Codex");
  });
});
