import { describe, expect, it } from "vitest";

import {
  filterLocalPeersByGateway,
  isLanGatewayOrigin,
  normalizeAndroidGatewayOrigin,
  normalizeHttpsGateOrigin,
  normalizePcGatewayUrl,
  parseClientHostInput,
  shouldStayOnConnectionsAfterGatewaySwitch,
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

  it("normalizes PC gateway URLs for HTTP and HTTPS without credentials or query params", () => {
    expect(normalizePcGatewayUrl("https://conflua.preflite.cn/")).toBe(
      "https://conflua.preflite.cn",
    );
    expect(normalizePcGatewayUrl("http://127.0.0.1:9082///")).toBe("http://127.0.0.1:9082");
    expect(normalizePcGatewayUrl("https://gate.example.com?instance=pc-01")).toBeNull();
    expect(normalizePcGatewayUrl("ftp://gate.example.com")).toBeNull();
    expect(normalizePcGatewayUrl("")).toBeNull();
  });

  it("validates Android pure gateway origins and rejects pairing links or non-URL inputs", () => {
    expect(normalizeAndroidGatewayOrigin("https://conflua.preflite.cn/static/")).toEqual({
      ok: true,
      origin: "https://conflua.preflite.cn",
      isLan: false,
    });
    expect(normalizeAndroidGatewayOrigin("http://192.168.1.20:9082/static/")).toEqual({
      ok: true,
      origin: "http://192.168.1.20:9082",
      isLan: true,
    });
    expect(
      normalizeAndroidGatewayOrigin("https://conflua.preflite.cn/remote/pair?instance=pc-01"),
    ).toEqual({
      ok: false,
      reason: "instance_not_allowed",
    });
    expect(normalizeAndroidGatewayOrigin("pc-home-01")).toEqual({
      ok: false,
      reason: "invalid",
    });
    expect(normalizeAndroidGatewayOrigin("http://public.example.com:9082")).toEqual({
      ok: false,
      reason: "invalid",
    });
    expect(normalizeAndroidGatewayOrigin("")).toEqual({
      ok: false,
      reason: "empty",
    });
  });

  it("parses HTTP/HTTPS LAN URLs and Gate pairing links, and rejects bare device IDs", () => {
    expect(parseClientHostInput("http://192.168.1.20:9082")).toEqual({
      kind: "lan",
      url: "http://192.168.1.20:9082",
    });
    expect(parseClientHostInput("https://192.168.1.20:9082")).toEqual({
      kind: "lan",
      url: "https://192.168.1.20:9082",
    });
    expect(parseClientHostInput("http://192.168.1.20:9082/static/")).toEqual({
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
    expect(parseClientHostInput("studio-mac-01")).toBeNull();
    expect(parseClientHostInput("pc-home-01")).toBeNull();
    expect(parseClientHostInput("http://public.example.com:9082")).toBeNull();
    expect(parseClientHostInput("bad")).toBeNull();
  });

  it("filters PC local gate peers by active gateway origin while always keeping LAN peers", () => {
    const peers = [
      { id: "lan-1", mode: "lan" as const, baseUrl: "http://192.168.1.20:9082" },
      { id: "gate-a", mode: "gate" as const, baseUrl: "https://gate-a.example.com/" },
      { id: "gate-b", mode: "gate" as const, baseUrl: "https://gate-b.example.com" },
    ];

    expect(
      filterLocalPeersByGateway(peers, "https://GATE-A.example.com", true).map((p) => p.id),
    ).toEqual(["lan-1", "gate-a"]);

    expect(
      filterLocalPeersByGateway(peers, "https://gate-b.example.com/", true).map((p) => p.id),
    ).toEqual(["lan-1", "gate-b"]);

    expect(
      filterLocalPeersByGateway(peers, "https://gate-a.example.com", false).map((p) => p.id),
    ).toEqual(["lan-1"]);
  });

  it("stays on /connections for Gate gateways and enters chat directly for LAN gateways", () => {
    expect(isLanGatewayOrigin("http://192.168.1.20:9082")).toBe(true);
    expect(isLanGatewayOrigin("https://conflua.preflite.cn")).toBe(false);

    expect(shouldStayOnConnectionsAfterGatewaySwitch("https://conflua.preflite.cn", true)).toBe(
      true,
    );
    expect(shouldStayOnConnectionsAfterGatewaySwitch("http://192.168.1.20:9082", true)).toBe(false);
    expect(shouldStayOnConnectionsAfterGatewaySwitch("https://conflua.preflite.cn", false)).toBe(
      false,
    );
  });
});
