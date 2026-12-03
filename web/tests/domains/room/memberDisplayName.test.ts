import { describe, expect, it } from "vitest";

import {
  MEMBER_NAME_DISPLAY_MAX_LENGTH,
  hasWhitespace,
  memberDisplayName,
  truncateMemberName,
} from "@/domains/room/memberDisplayName";

describe("channel member display names", () => {
  it("uses the member kind for the human label in authors and replies", () => {
    expect(memberDisplayName({ kind: "human", name: "本频道用户" }, "0000000000124", "用户")).toBe(
      "用户",
    );
    expect(memberDisplayName({ kind: "agent", name: "user" }, "0000000000125", "用户")).toBe(
      "user",
    );
    expect(memberDisplayName(undefined, "0000000000126", "用户")).toBe("0000000000126");
  });

  it("displays a configured name only for the human identity", () => {
    const human = { id: "human-id", kind: "human", name: "用户" } as const;
    const agent = { id: "agent-id", kind: "agent", name: "用户" } as const;
    expect(memberDisplayName(human, human.id, "River 🚀")).toBe("River 🚀");
    expect(memberDisplayName(agent, agent.id, "River 🚀")).toBe("用户");
    expect(human).toEqual({ id: "human-id", kind: "human", name: "用户" });
  });

  it("truncates member names strictly over the default 40 or configured Unicode characters without appending IDs", () => {
    expect(MEMBER_NAME_DISPLAY_MAX_LENGTH).toBe(40);

    const exact = "a".repeat(40);
    expect(truncateMemberName(exact)).toBe(exact);

    const over = `${"中".repeat(40)}文`;
    expect(truncateMemberName(over)).toBe(`${"中".repeat(40)}…`);
    expect(truncateMemberName(over)).not.toContain("（");

    const emojiName = "🚀".repeat(41);
    expect(truncateMemberName(emojiName)).toBe(`${"🚀".repeat(40)}…`);
    expect(truncateMemberName("超长自定义配置名称", 5)).toBe("超长自定义…");
    expect(truncateMemberName("hello", 0)).toBe("");
  });

  it("detects ASCII and Unicode whitespace characters", () => {
    expect(hasWhitespace("架构师")).toBe(false);
    expect(hasWhitespace("dev-3_worker")).toBe(false);
    expect(hasWhitespace("dev 3")).toBe(true);
    expect(hasWhitespace("dev\t3")).toBe(true);
    expect(hasWhitespace("dev\n3")).toBe(true);
    expect(hasWhitespace("dev\u30003")).toBe(true);
  });
});
