import { describe, expect, it } from "vitest";

import { createAppI18n } from "@/i18n";
import { AGENT_RUNTIMES, isAgentRuntime } from "@/services/runtimeRegistry";

describe("runtime registry", () => {
  it("preserves runtime and permission order in the member picker and settings", () => {
    expect(AGENT_RUNTIMES.map(({ id }) => id)).toEqual(["codex", "antigravity", "grok", "claude"]);
    expect(AGENT_RUNTIMES.map(({ permissions }) => permissions.map(({ value }) => value))).toEqual([
      ["full-access", "workspace-write", "read-only"],
      ["full-access", "sandbox-auto", "accept-edits", "plan"],
      ["full-access", "default"],
      ["full-access", "accept-edits", "default"],
    ]);
  });

  it.each(["en", "zh-CN"] as const)(
    "provides existing picker and settings labels in %s",
    (locale) => {
      const { global } = createAppI18n(locale);
      for (const runtime of AGENT_RUNTIMES) {
        expect(global.te(runtime.labelKey)).toBe(true);
        expect(global.te(runtime.settingsSectionKey)).toBe(true);
        for (const { labelKey } of runtime.permissions) {
          expect(global.te(labelKey)).toBe(true);
        }
      }
    },
  );

  it("recognizes only registered runtime IDs", () => {
    expect(AGENT_RUNTIMES.every(({ id }) => isAgentRuntime(id))).toBe(true);
    expect(isAgentRuntime("unknown")).toBe(false);
    expect(isAgentRuntime("constructor")).toBe(false);
    expect(isAgentRuntime(undefined)).toBe(false);
  });
});
