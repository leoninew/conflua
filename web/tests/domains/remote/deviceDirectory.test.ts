import { describe, expect, it, vi } from "vitest";

import {
  aggregatePeerDevices,
  isLanHostname,
  parseDeviceAddress,
  probePreferredPeerTarget,
  resolvePreferredChannel,
  type DeviceChannelMode,
} from "@/domains/remote/deviceDirectory";
import type { RemotePeerTargetView } from "@/services/remotePeersApi";

import { desktopPeer } from "../../fixtures/desktopPeer";

describe("deviceDirectory", () => {
  it("parses LAN and Gate device addresses and flags bare HTTPS origins as missing_instance_id", () => {
    expect(parseDeviceAddress("http://192.168.1.20:9082")).toEqual({
      ok: true,
      mode: "lan",
      origin: "http://192.168.1.20:9082",
      url: "http://192.168.1.20:9082",
    });
    expect(parseDeviceAddress("http://192.168.1.20:9082/static/")).toEqual({
      ok: true,
      mode: "lan",
      origin: "http://192.168.1.20:9082",
      url: "http://192.168.1.20:9082",
    });
    expect(parseDeviceAddress("https://studio.local:8443/static")).toEqual({
      ok: true,
      mode: "lan",
      origin: "https://studio.local:8443",
      url: "https://studio.local:8443",
    });
    expect(parseDeviceAddress("https://conflua.preflite.cn/?instance=pc-home-01")).toEqual({
      ok: true,
      mode: "gate",
      origin: "https://conflua.preflite.cn",
      instanceId: "pc-home-01",
      url: "https://conflua.preflite.cn/remote/pair?instance=pc-home-01",
    });
    expect(
      parseDeviceAddress("https://conflua.preflite.cn/remote/pair/?instance=studio_01"),
    ).toEqual({
      ok: true,
      mode: "gate",
      origin: "https://conflua.preflite.cn",
      instanceId: "studio_01",
      url: "https://conflua.preflite.cn/remote/pair?instance=studio_01",
    });
    expect(parseDeviceAddress("https://conflua.preflite.cn/static/?instance=studio_02")).toEqual({
      ok: true,
      mode: "gate",
      origin: "https://conflua.preflite.cn",
      instanceId: "studio_02",
      url: "https://conflua.preflite.cn/remote/pair?instance=studio_02",
    });

    expect(parseDeviceAddress("https://conflua.preflite.cn")).toEqual({
      ok: false,
      reason: "missing_instance_id",
    });
    expect(parseDeviceAddress("https://conflua.preflite.cn/remote/pair")).toEqual({
      ok: false,
      reason: "missing_instance_id",
    });
    expect(parseDeviceAddress("")).toEqual({ ok: false, reason: "empty" });
    expect(parseDeviceAddress("http://public.example.com:9082")).toEqual({
      ok: false,
      reason: "invalid",
    });
    expect(parseDeviceAddress("http://conflua.preflite.cn/?instance=pc-home-01")).toEqual({
      ok: false,
      reason: "invalid",
    });
    expect(parseDeviceAddress("pc-home-01")).toEqual({ ok: false, reason: "invalid" });
    expect(parseDeviceAddress("http://localhost:9082")).toEqual({
      ok: true,
      mode: "lan",
      origin: "http://localhost:9082",
      url: "http://localhost:9082",
    });
    expect(parseDeviceAddress("http://[::1]:9082")).toEqual({
      ok: true,
      mode: "lan",
      origin: "http://[::1]:9082",
      url: "http://[::1]:9082",
    });
    expect(parseDeviceAddress("https://[::ffff:192.168.1.10]:9082")).toEqual({
      ok: true,
      mode: "lan",
      origin: "https://[::ffff:c0a8:10a]:9082",
      url: "https://[::ffff:c0a8:10a]:9082",
    });
    expect(parseDeviceAddress("http://192.168.1.10:9082/extra")).toEqual({
      ok: false,
      reason: "invalid",
    });
    expect(parseDeviceAddress("http://user:pass@192.168.1.10:9082")).toEqual({
      ok: false,
      reason: "invalid",
    });
    expect(parseDeviceAddress("http://192.168.1.10:9082#frag")).toEqual({
      ok: false,
      reason: "invalid",
    });
    expect(
      parseDeviceAddress("https://gate.example.com/remote/pair?instance=pc-home-01&extra=1"),
    ).toEqual({
      ok: false,
      reason: "invalid",
    });
  });

  it("identifies LAN hostnames across IPv4, IPv6, loopback, and mDNS", () => {
    expect(isLanHostname("localhost")).toBe(true);
    expect(isLanHostname("studio.local.")).toBe(true);
    expect(isLanHostname("10.0.0.5")).toBe(true);
    expect(isLanHostname("172.16.0.1")).toBe(true);
    expect(isLanHostname("192.168.1.20")).toBe(true);
    expect(isLanHostname("[::1]")).toBe(true);
    expect(isLanHostname("[fe80::1]")).toBe(true);
    expect(isLanHostname("[fd12::1]")).toBe(true);
    expect(isLanHostname("[::ffff:192.168.1.10]")).toBe(true);
    expect(isLanHostname("example.com")).toBe(false);
    expect(isLanHostname("172.32.0.1")).toBe(false);
    expect(isLanHostname(".local")).toBe(false);
  });

  it("aggregates peer targets by non-empty instanceId while keeping unprobed LAN entries separate", () => {
    const gateEp = desktopPeer({
      targetId: "peer-gate",
      label: "Studio PC",
      mode: "gate",
      baseUrl: "https://conflua.preflite.cn",
      instanceId: "pc-studio-01",
      status: "authorized",
    });
    const lanEp = desktopPeer({
      targetId: "peer-lan",
      label: "Studio PC",
      mode: "lan",
      baseUrl: "http://192.168.1.30:9082",
      instanceId: "pc-studio-01",
      status: "unpaired",
    });
    const offlineLan = desktopPeer({
      targetId: "peer-offline",
      label: "http://192.168.1.99:9082",
      mode: "lan",
      baseUrl: "http://192.168.1.99:9082",
      instanceId: "",
      status: "unpaired",
    });

    const devices = aggregatePeerDevices([gateEp, lanEp, offlineLan], "peer-gate");
    expect(devices).toHaveLength(2);
    expect(devices[0]).toMatchObject({
      id: "instance:pc-studio-01",
      instanceId: "pc-studio-01",
      label: "Studio PC",
      modes: ["lan", "gate"],
      isCurrent: true,
      status: "authorized",
    });
    expect(devices[0].endpoints.map((ep) => ep.targetId)).toEqual(["peer-lan", "peer-gate"]);
    expect(devices[0].activeEndpoint?.targetId).toBe("peer-gate");
    expect(devices[0].primaryTarget.targetId).toBe("peer-gate");

    expect(devices[1]).toMatchObject({
      id: "target:peer-offline",
      instanceId: "",
      modes: ["lan"],
      isCurrent: false,
      status: "unpaired",
    });
  });

  it("resolves preferred channels with strict priority LAN(auth) > Gate(auth) > LAN(online) > Gate(online)", () => {
    const lan: { id: string; mode: DeviceChannelMode } = { id: "lan", mode: "lan" };
    const gate: { id: string; mode: DeviceChannelMode } = { id: "gate", mode: "gate" };

    expect(
      resolvePreferredChannel([
        { endpoint: gate, state: "authorized" },
        { endpoint: lan, state: "authorized" },
      ])?.endpoint.id,
    ).toBe("lan");

    expect(
      resolvePreferredChannel([
        { endpoint: lan, state: "unpaired" },
        { endpoint: gate, state: "authorized" },
      ])?.endpoint.id,
    ).toBe("gate");

    expect(
      resolvePreferredChannel([
        { endpoint: gate, state: "unpaired" },
        { endpoint: lan, state: "revoked" },
      ])?.endpoint.id,
    ).toBe("lan");

    expect(
      resolvePreferredChannel([
        { endpoint: lan, state: "offline" },
        { endpoint: gate, state: "unpaired" },
      ])?.endpoint.id,
    ).toBe("gate");

    expect(
      resolvePreferredChannel([
        { endpoint: lan, state: "offline" },
        { endpoint: gate, state: "error" },
      ]),
    ).toBeNull();
  });

  it("probes endpoints in parallel and falls back to reachable gate when LAN throws", async () => {
    const lanEp = desktopPeer({
      targetId: "peer-lan",
      mode: "lan",
      baseUrl: "http://192.168.1.30:9082",
      instanceId: "pc-01",
    });
    const gateEp = desktopPeer({
      targetId: "peer-gate",
      mode: "gate",
      baseUrl: "https://conflua.preflite.cn",
      instanceId: "pc-01",
    });
    const probe = vi.fn(
      async (
        id: string,
      ): Promise<{ state: "authorized" | "offline"; target: RemotePeerTargetView }> => {
        if (id === "peer-lan") {
          throw new Error("LAN timeout");
        }
        return { state: "authorized", target: gateEp };
      },
    );

    const outcome = await probePreferredPeerTarget([lanEp, gateEp], probe);
    expect(probe).toHaveBeenCalledTimes(2);
    expect(outcome.preferred?.endpoint.targetId).toBe("peer-gate");
    expect(outcome.preferred?.state).toBe("authorized");
  });
});
