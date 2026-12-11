import { describe, expect, it } from "vitest";

import { normalizePcGatewayUrl } from "@/domains/settings/relayOrigin";

describe("normalizePcGatewayUrl", () => {
  it("normalizes HTTP and HTTPS relay URLs without credentials, queries, or hashes", () => {
    expect(normalizePcGatewayUrl("https://conflua.preflite.cn/")).toBe(
      "https://conflua.preflite.cn",
    );
    expect(normalizePcGatewayUrl("http://127.0.0.1:9082///")).toBe("http://127.0.0.1:9082");
    expect(normalizePcGatewayUrl("https://gate.example.com:8443/prefix/")).toBe(
      "https://gate.example.com:8443/prefix",
    );
    expect(normalizePcGatewayUrl("https://gate.example.com?instance=pc-01")).toBeNull();
    expect(normalizePcGatewayUrl("https://user:pass@gate.example.com")).toBeNull();
    expect(normalizePcGatewayUrl("https://gate.example.com#frag")).toBeNull();
    expect(normalizePcGatewayUrl("ftp://gate.example.com")).toBeNull();
    expect(normalizePcGatewayUrl("")).toBeNull();
  });
});
