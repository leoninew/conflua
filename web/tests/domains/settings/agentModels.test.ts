import { describe, expect, it } from "vitest";

import {
  buildAgentModelItems,
  filterAgentModelItems,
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
});
