import { describe, expect, it } from "vitest";

import { extractGateInstanceId, parseRemotePeerAddress } from "@/domains/remote/desktopPeerAddress";

describe("parseRemotePeerAddress", () => {
  it("parses LAN origins when mode is lan and rejects gate links", () => {
    expect(parseRemotePeerAddress("lan", "http://192.168.1.10:9082")).toEqual({
      mode: "lan",
      baseUrl: "http://192.168.1.10:9082",
    });
    expect(parseRemotePeerAddress("lan", "  http://10.0.0.5:8000/  ")).toEqual({
      mode: "lan",
      baseUrl: "http://10.0.0.5:8000",
    });
    expect(parseRemotePeerAddress("lan", "http://localhost:9082")).toEqual({
      mode: "lan",
      baseUrl: "http://localhost:9082",
    });
    expect(parseRemotePeerAddress("lan", "http://studio.local:9082")).toEqual({
      mode: "lan",
      baseUrl: "http://studio.local:9082",
    });
    expect(parseRemotePeerAddress("lan", "http://[::1]:9082")).toEqual({
      mode: "lan",
      baseUrl: "http://[::1]:9082",
    });
    expect(parseRemotePeerAddress("lan", "https://[::ffff:192.168.1.10]:9082")).toEqual({
      mode: "lan",
      baseUrl: "https://[::ffff:c0a8:10a]:9082",
    });
    expect(
      parseRemotePeerAddress("lan", "https://gate.example.com/remote/pair?instance=pc-home-01"),
    ).toBeNull();
    expect(
      parseRemotePeerAddress("lan", "https://localhost:8443/remote/pair?instance=pc-home-01"),
    ).toBeNull();
  });

  it("parses Gate pairing links when mode is gate and rejects lan origins", () => {
    expect(
      parseRemotePeerAddress("gate", "https://gate.example.com/remote/pair?instance=pc-home-01"),
    ).toEqual({
      mode: "gate",
      baseUrl: "https://gate.example.com",
      instanceId: "pc-home-01",
    });
    expect(parseRemotePeerAddress("gate", "https://gate.example.com/?instance=studio_01")).toEqual({
      mode: "gate",
      baseUrl: "https://gate.example.com",
      instanceId: "studio_01",
    });
    expect(parseRemotePeerAddress("gate", "http://192.168.1.10:9082")).toBeNull();
    expect(parseRemotePeerAddress("gate", "https://192.168.1.10:9082")).toBeNull();
  });

  it("rejects incomplete, insecure, or malformed remote addresses", () => {
    expect(parseRemotePeerAddress("lan", "")).toBeNull();
    expect(parseRemotePeerAddress("gate", "https://gate.example.com")).toBeNull();
    expect(parseRemotePeerAddress("gate", "https://gate.example.com/remote/pair")).toBeNull();
    expect(
      parseRemotePeerAddress("gate", "http://gate.example.com/remote/pair?instance=pc-home-01"),
    ).toBeNull();
    expect(
      parseRemotePeerAddress("gate", "https://gate.example.com/remote/pair?instance=bad"),
    ).toBeNull();
    expect(
      parseRemotePeerAddress(
        "gate",
        "https://gate.example.com/remote/pair?instance=pc-home-01&extra=1",
      ),
    ).toBeNull();
    expect(parseRemotePeerAddress("lan", "http://example.com:9082")).toBeNull();
    expect(parseRemotePeerAddress("lan", "http://192.168.1.10:9082/extra")).toBeNull();
    expect(parseRemotePeerAddress("lan", "http://user:pass@192.168.1.10:9082")).toBeNull();
    expect(parseRemotePeerAddress("lan", "http://192.168.1.10:9082#frag")).toBeNull();
  });
});

describe("extractGateInstanceId", () => {
  it("extracts plain instance IDs and full Gate pairing URLs", () => {
    expect(extractGateInstanceId("pc-home-01")).toBe("pc-home-01");
    expect(extractGateInstanceId("  studio_02  ")).toBe("studio_02");
    expect(extractGateInstanceId("https://gate.example.com/remote/pair?instance=pc-home-01")).toBe(
      "pc-home-01",
    );
    expect(extractGateInstanceId("https://gate.example.com/?instance=mac-mini")).toBe("mac-mini");
    expect(extractGateInstanceId("?instance=work_01")).toBe("work_01");
  });

  it("rejects empty or invalid inputs", () => {
    expect(extractGateInstanceId("")).toBeUndefined();
    expect(extractGateInstanceId("bad")).toBeUndefined();
    expect(extractGateInstanceId("https://gate.example.com/remote/pair")).toBeUndefined();
    expect(extractGateInstanceId("https://gate.example.com/?instance=no")).toBeUndefined();
  });
});
