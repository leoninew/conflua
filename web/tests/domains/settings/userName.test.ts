import { describe, expect, it } from "vitest";

import { normalizeUserName, validateUserName } from "@/domains/settings/userName";

describe("user display name validation", () => {
  it("rejects C0 characters before stripping whitespace", () => {
    for (const name of ["\tName", "Name\n", "a\u0000b", "Name\u001f"]) {
      expect(validateUserName(name)?.key).toBe("validation.userNameControlCharacters");
    }
  });

  it("preserves internal spaces and trims Unicode whitespace as the server does", () => {
    expect(normalizeUserName("\u0085Display  Name\u3000")).toBe("Display  Name");
    expect(normalizeUserName("\uFEFFName")).toBe("\uFEFFName");
    expect(normalizeUserName("　 ")).toBe("");
    expect(validateUserName("　 ")).toBeNull();
  });

  it("counts Unicode code points after trimming", () => {
    const maxName = "🚀".repeat(80);
    expect(validateUserName(` ${maxName} `)).toBeNull();
    expect(validateUserName(`${maxName}中`)).toEqual({
      key: "validation.userNameTooLong",
      params: { max: 80 },
    });
  });
});
