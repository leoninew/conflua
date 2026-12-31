import { describe, expect, it } from "vitest";

import {
  buildAgentModelItems,
  filterAgentModelItems,
  getSelectableAgentModels,
  resolveEffectiveDefaultModel,
  resolveEffectiveReasoningEffort,
  shouldClearDefaultModel,
  toggleAgentModelSelection,
} from "@/domains/settings/agentModels";
import type { SessionModelOption } from "@/services/roomApi";

const CATALOG: SessionModelOption[] = [
  {
    id: "m1",
    model: "gpt-5.4",
    displayName: "GPT-5.4",
    description: "",
    defaultReasoningEffort: "medium",
    supportedReasoningEfforts: ["low", "medium", "high", "xhigh"],
  },
  {
    id: "m2",
    model: "gpt-5.3-codex",
    displayName: "Codex Fast",
    description: "",
    defaultReasoningEffort: "low",
    supportedReasoningEfforts: ["low", "medium"],
  },
  {
    id: "m3",
    model: "o3-mini",
    displayName: "o3-mini",
    description: "",
    defaultReasoningEffort: null,
    supportedReasoningEfforts: [],
  },
];

describe("agent settings allowed models helpers", () => {
  it("builds list items preserving runtime order and appending unavailable saved models", () => {
    const items = buildAgentModelItems(CATALOG, ["gpt-5.3-codex", "legacy-removed"]);

    expect(items).toEqual([
      {
        model: "gpt-5.4",
        displayName: "GPT-5.4",
        selected: false,
        unavailable: false,
        selectable: false,
        isDefault: false,
        supportedReasoningEfforts: ["low", "medium", "high", "xhigh"],
        defaultReasoningEffort: "medium",
        configuredReasoningEffort: null,
        effectiveReasoningEffort: "high",
      },
      {
        model: "gpt-5.3-codex",
        displayName: "Codex Fast",
        selected: true,
        unavailable: false,
        selectable: true,
        isDefault: true,
        supportedReasoningEfforts: ["low", "medium"],
        defaultReasoningEffort: "low",
        configuredReasoningEffort: null,
        effectiveReasoningEffort: "low",
      },
      {
        model: "o3-mini",
        displayName: "o3-mini",
        selected: false,
        unavailable: false,
        selectable: false,
        isDefault: false,
        supportedReasoningEfforts: [],
        defaultReasoningEffort: null,
        configuredReasoningEffort: null,
        effectiveReasoningEffort: "",
      },
      {
        model: "legacy-removed",
        displayName: "legacy-removed",
        selected: true,
        unavailable: true,
        selectable: false,
        isDefault: false,
        supportedReasoningEfforts: [],
        defaultReasoningEffort: null,
        configuredReasoningEffort: null,
        effectiveReasoningEffort: "",
      },
    ]);
  });

  it("filters items case-insensitively by display name and model id", () => {
    const items = buildAgentModelItems(CATALOG, ["legacy-removed"]);

    expect(filterAgentModelItems(items, "")).toHaveLength(4);
    expect(filterAgentModelItems(items, "  fast ")).toEqual([items[1]]);
    expect(filterAgentModelItems(items, "LEGACY")).toEqual([items[3]]);
    expect(filterAgentModelItems(items, "missing")).toEqual([]);
  });

  it("toggles selections in stable catalog order and supports clearing back to empty", () => {
    const afterAddFirst = toggleAgentModelSelection([], CATALOG, "o3-mini", true);
    expect(afterAddFirst).toEqual(["o3-mini"]);

    const afterAddSecond = toggleAgentModelSelection(afterAddFirst, CATALOG, "gpt-5.4", true);
    expect(afterAddSecond).toEqual(["gpt-5.4", "o3-mini"]);

    const afterRemoveUnavailable = toggleAgentModelSelection(
      ["gpt-5.4", "legacy-removed"],
      CATALOG,
      "legacy-removed",
      false,
    );
    expect(afterRemoveUnavailable).toEqual(["gpt-5.4"]);

    const afterClearLast = toggleAgentModelSelection(["gpt-5.4"], CATALOG, "gpt-5.4", false);
    expect(afterClearLast).toEqual([]);
  });

  it("resolves effective default model across empty, single, and multiple selectable sets", () => {
    expect(resolveEffectiveDefaultModel([], "gpt-5.4")).toBe("");
    expect(resolveEffectiveDefaultModel(["gpt-5.4"], "")).toBe("gpt-5.4");
    expect(resolveEffectiveDefaultModel(["gpt-5.4"], "other")).toBe("gpt-5.4");
    expect(resolveEffectiveDefaultModel(["gpt-5.4", "o3-mini"], "")).toBe("");
    expect(resolveEffectiveDefaultModel(["gpt-5.4", "o3-mini"], "missing")).toBe("");
    expect(resolveEffectiveDefaultModel(["gpt-5.4", "o3-mini"], "o3-mini")).toBe("o3-mini");
  });

  it("resolves effective reasoning effort with configured > high > upstream default > first", () => {
    expect(resolveEffectiveReasoningEffort([], "high", "low")).toBe("");
    expect(
      resolveEffectiveReasoningEffort(["low", "medium", "high", "xhigh"], "medium", "xhigh"),
    ).toBe("xhigh");
    expect(resolveEffectiveReasoningEffort(["low", "medium", "high"], "medium", "invalid")).toBe(
      "high",
    );
    expect(resolveEffectiveReasoningEffort(["low", "medium", "high"], "medium", null)).toBe("high");
    expect(resolveEffectiveReasoningEffort(["low", "medium"], "medium", null)).toBe("medium");
    expect(resolveEffectiveReasoningEffort(["minimal", "low"], null, null)).toBe("minimal");
  });

  it("clears defaultModel when whitelist excludes it and ignores live cache staleness", () => {
    expect(shouldClearDefaultModel(["gpt-5.3-codex", "o3-mini"], CATALOG, "gpt-5.4")).toBe(true);
    expect(shouldClearDefaultModel(["gpt-5.4", "o3-mini"], CATALOG, "gpt-5.4")).toBe(false);
    expect(shouldClearDefaultModel([], CATALOG, "gpt-5.4")).toBe(false);
    expect(shouldClearDefaultModel(["o3-mini"], CATALOG, "")).toBe(false);
    expect(shouldClearDefaultModel(["legacy-removed"], CATALOG, "legacy-removed")).toBe(true);

    const staleCatalog: SessionModelOption[] = [
      {
        ...CATALOG[0]!,
        isDefault: true,
        configuredReasoningEffort: "low",
      },
      CATALOG[1]!,
    ];
    const items = buildAgentModelItems(staleCatalog, [], {
      defaultModel: "",
      modelReasoningEfforts: {},
    });
    expect(getSelectableAgentModels(items, false)).toEqual(["gpt-5.4", "gpt-5.3-codex"]);
    expect(items[0]?.isDefault).toBe(false);
    expect(items[0]?.configuredReasoningEffort).toBeNull();
    expect(items[0]?.effectiveReasoningEffort).toBe("high");

    const configured = buildAgentModelItems(staleCatalog, [], {
      defaultModel: "gpt-5.3-codex",
      modelReasoningEfforts: { "gpt-5.4": "xhigh" },
    });
    expect(configured[0]?.isDefault).toBe(false);
    expect(configured[1]?.isDefault).toBe(true);
    expect(configured[0]?.effectiveReasoningEffort).toBe("xhigh");
  });
});
