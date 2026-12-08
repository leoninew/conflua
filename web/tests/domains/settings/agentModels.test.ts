import { describe, expect, it } from "vitest";

import {
  buildAgentModelItems,
  filterAgentModelItems,
  resolveAgentModelDisplay,
  shouldShowAgentModelSearch,
  toggleAgentModelSelection,
} from "@/domains/settings/agentModels";
import type { SessionModelOption } from "@/services/roomApi";

const CATALOG: SessionModelOption[] = [
  { id: "m1", model: "gpt-5.4", displayName: "GPT-5.4", description: "" },
  { id: "m2", model: "gpt-5.3-codex", displayName: "Codex Fast", description: "" },
  { id: "m3", model: "o3-mini", displayName: "o3-mini", description: "" },
];

describe("agent settings allowed models helpers", () => {
  it("builds list items preserving runtime order and appending unavailable saved models", () => {
    const items = buildAgentModelItems(CATALOG, ["gpt-5.3-codex", "legacy-removed"]);

    expect(items).toEqual([
      { model: "gpt-5.4", displayName: "GPT-5.4", selected: false, unavailable: false },
      { model: "gpt-5.3-codex", displayName: "Codex Fast", selected: true, unavailable: false },
      { model: "o3-mini", displayName: "o3-mini", selected: false, unavailable: false },
      {
        model: "legacy-removed",
        displayName: "legacy-removed",
        selected: true,
        unavailable: true,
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

  it("shows all models when none are enabled, hides unselected behind toggle when some are enabled", () => {
    const noneEnabled = buildAgentModelItems(CATALOG, []);
    expect(
      resolveAgentModelDisplay(noneEnabled, {
        hasSearchQuery: false,
        unselectedExpanded: false,
      }),
    ).toEqual({
      visibleItems: noneEnabled,
      hiddenUnselectedCount: 0,
      canToggleUnselected: false,
    });

    const someEnabled = buildAgentModelItems(CATALOG, ["gpt-5.3-codex"]);
    expect(
      resolveAgentModelDisplay(someEnabled, {
        hasSearchQuery: false,
        unselectedExpanded: false,
      }),
    ).toEqual({
      visibleItems: [someEnabled[1]],
      hiddenUnselectedCount: 2,
      canToggleUnselected: true,
    });

    expect(
      resolveAgentModelDisplay(someEnabled, {
        hasSearchQuery: false,
        unselectedExpanded: true,
      }),
    ).toEqual({
      visibleItems: someEnabled,
      hiddenUnselectedCount: 0,
      canToggleUnselected: true,
    });

    const filteredWhileSearching = filterAgentModelItems(someEnabled, "o3");
    expect(
      resolveAgentModelDisplay(filteredWhileSearching, {
        hasSearchQuery: true,
        unselectedExpanded: false,
      }),
    ).toEqual({
      visibleItems: filteredWhileSearching,
      hiddenUnselectedCount: 0,
      canToggleUnselected: false,
    });

    const allEnabled = buildAgentModelItems(
      CATALOG,
      CATALOG.map((item) => item.model),
    );
    expect(
      resolveAgentModelDisplay(allEnabled, {
        hasSearchQuery: false,
        unselectedExpanded: false,
      }),
    ).toEqual({
      visibleItems: allEnabled,
      hiddenUnselectedCount: 0,
      canToggleUnselected: false,
    });
  });

  it("hides model search while unselected models are collapsed and shows it when expanded", () => {
    const noneEnabled = buildAgentModelItems(CATALOG, []);
    const someEnabled = buildAgentModelItems(CATALOG, ["gpt-5.3-codex"]);
    const allEnabled = buildAgentModelItems(
      CATALOG,
      CATALOG.map((item) => item.model),
    );

    expect(
      shouldShowAgentModelSearch([], { hasSearchQuery: false, unselectedExpanded: false }),
    ).toBe(false);
    expect(
      shouldShowAgentModelSearch(someEnabled, { hasSearchQuery: false, unselectedExpanded: false }),
    ).toBe(false);
    expect(
      shouldShowAgentModelSearch(someEnabled, { hasSearchQuery: false, unselectedExpanded: true }),
    ).toBe(true);
    expect(
      shouldShowAgentModelSearch(someEnabled, { hasSearchQuery: true, unselectedExpanded: false }),
    ).toBe(true);
    expect(
      shouldShowAgentModelSearch(noneEnabled, { hasSearchQuery: false, unselectedExpanded: false }),
    ).toBe(true);
    expect(
      shouldShowAgentModelSearch(allEnabled, { hasSearchQuery: false, unselectedExpanded: false }),
    ).toBe(true);
  });
});
