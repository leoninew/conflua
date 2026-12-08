import { describe, expect, it } from "vitest";

import {
  normalizeHttpsGateOrigin,
  parseClientHostInput,
} from "@/domains/settings/remoteHostValidation";

describe("remoteHostValidation", () => {
  it("normalizes valid HTTPS gate origins and rejects insecure or non-origin inputs", () => {
    expect(normalizeHttpsGateOrigin("https://conflua.preflite.cn/")).toBe(
      "https://conflua.preflite.cn",
    );
    expect(normalizeHttpsGateOrigin("  https://gate.team.example:8443  ")).toBe(
      "https://gate.team.example:8443",
    );
    expect(normalizeHttpsGateOrigin("http://conflua.preflite.cn")).toBeNull();
    expect(normalizeHttpsGateOrigin("https://conflua.preflite.cn/remote/pair")).toBeNull();
    expect(normalizeHttpsGateOrigin("https://conflua.preflite.cn?instance=pc-01")).toBeNull();
    expect(normalizeHttpsGateOrigin("https://user:pass@conflua.preflite.cn")).toBeNull();
    expect(normalizeHttpsGateOrigin("")).toBeNull();
  });

  it("parses LAN URLs, full Gate pairing links, and bare host IDs", () => {
    expect(parseClientHostInput("http://192.168.1.20:9082")).toEqual({
      kind: "lan",
      url: "http://192.168.1.20:9082",
    });
    expect(
      parseClientHostInput("https://conflua.preflite.cn/remote/pair?instance=pc-home-01"),
    ).toEqual({
      kind: "gate-link",
      url: "https://conflua.preflite.cn/remote/pair?instance=pc-home-01",
      origin: "https://conflua.preflite.cn",
      instanceId: "pc-home-01",
    });
    expect(parseClientHostInput("studio-mac-01")).toEqual({
      kind: "instance-id",
      instanceId: "studio-mac-01",
    });
    expect(parseClientHostInput("http://public.example.com:9082")).toBeNull();
    expect(parseClientHostInput("bad")).toBeNull();
  });
});
