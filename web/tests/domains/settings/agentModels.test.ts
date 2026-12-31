import { describe, expect, it } from "vitest";

import {
  buildAgentModelItems,
  filterAgentModelItems,
  getSelectableAgentModels,
  resolveEffectiveDefaultModel,
  resolveEffectiveReasoningEffort,
  resolveNextDefaultModelAfterToggle,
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
    expect(resolveEffectiveDefaultModel(["gpt-5.4", "o3-mini"], "")).toBe("gpt-5.4");
    expect(resolveEffectiveDefaultModel(["gpt-5.4", "o3-mini"], "missing")).toBe("gpt-5.4");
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

  it("ignores stale catalog cache fields when live preferences are supplied", () => {
    const staleCatalog: SessionModelOption[] = [
      {
        ...CATALOG[0]!,
        isDefault: false,
        configuredReasoningEffort: "low",
      },
      {
        ...CATALOG[1]!,
        isDefault: true,
      },
    ];
    const items = buildAgentModelItems(staleCatalog, [], {
      defaultModel: "",
      modelReasoningEfforts: {},
    });
    expect(getSelectableAgentModels(items, false)).toEqual(["gpt-5.4", "gpt-5.3-codex"]);
    expect(items[0]?.isDefault).toBe(true);
    expect(items[1]?.isDefault).toBe(false);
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

  it("pins the first enabled model as default so enabling an earlier catalog model second does not hijack it", () => {
    // No models enabled yet -> enabling gpt-5.3-codex pins it as defaultModel.
    const firstSelected = toggleAgentModelSelection([], CATALOG, "gpt-5.3-codex", true);
    expect(firstSelected).toEqual(["gpt-5.3-codex"]);
    const defaultAfterFirst = resolveNextDefaultModelAfterToggle({
      previousSelectedModels: [],
      nextSelectedModels: firstSelected,
      allModels: CATALOG,
      currentDefaultModel: "",
    });
    expect(defaultAfterFirst).toBe("gpt-5.3-codex");

    // Enabling gpt-5.4 second (earlier in catalog order) preserves gpt-5.3-codex as default.
    const secondSelected = toggleAgentModelSelection(firstSelected, CATALOG, "gpt-5.4", true);
    expect(secondSelected).toEqual(["gpt-5.4", "gpt-5.3-codex"]);
    expect(
      resolveNextDefaultModelAfterToggle({
        previousSelectedModels: firstSelected,
        nextSelectedModels: secondSelected,
        allModels: CATALOG,
        currentDefaultModel: defaultAfterFirst,
      }),
    ).toBeUndefined();

    // Even if an existing single-model config had defaultModel="", enabling an earlier model
    // preserves the previously enabled model as default.
    expect(
      resolveNextDefaultModelAfterToggle({
        previousSelectedModels: ["gpt-5.3-codex"],
        nextSelectedModels: ["gpt-5.4", "gpt-5.3-codex"],
        allModels: CATALOG,
        currentDefaultModel: "",
      }),
    ).toBe("gpt-5.3-codex");

    // Hand-edited out-of-order previousSelectedModels still follows catalog order like buildAgentModelItems.
    expect(
      resolveNextDefaultModelAfterToggle({
        previousSelectedModels: ["o3-mini", "gpt-5.3-codex"],
        nextSelectedModels: ["gpt-5.4", "gpt-5.3-codex", "o3-mini"],
        allModels: CATALOG,
        currentDefaultModel: "",
      }),
    ).toBe("gpt-5.3-codex");

    // Disabling the current default falls back to the remaining enabled model; clearing all clears defaultModel.
    expect(
      resolveNextDefaultModelAfterToggle({
        previousSelectedModels: ["gpt-5.4", "gpt-5.3-codex"],
        nextSelectedModels: ["gpt-5.4"],
        allModels: CATALOG,
        currentDefaultModel: "gpt-5.3-codex",
      }),
    ).toBe("gpt-5.4");
    expect(
      resolveNextDefaultModelAfterToggle({
        previousSelectedModels: ["gpt-5.4"],
        nextSelectedModels: [],
        allModels: CATALOG,
        currentDefaultModel: "gpt-5.4",
      }),
    ).toBe("");
  });
});
