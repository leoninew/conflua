import { describe, expect, it } from "vitest";

import { isLanHostname, parseDeviceAddress } from "@/domains/remote/deviceDirectory";

describe("deviceDirectory", () => {
  it("parses LAN and Gate device addresses and flags bare HTTPS origins as missing_server_device_id", () => {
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
    expect(parseDeviceAddress("https://conflua.preflite.cn/?device=pc-home-01")).toEqual({
      ok: true,
      mode: "gate",
      origin: "https://conflua.preflite.cn",
      serverDeviceId: "pc-home-01",
      url: "https://conflua.preflite.cn/remote/pair?device=pc-home-01",
    });
    expect(parseDeviceAddress("https://conflua.preflite.cn/remote/pair/?device=studio_01")).toEqual(
      {
        ok: true,
        mode: "gate",
        origin: "https://conflua.preflite.cn",
        serverDeviceId: "studio_01",
        url: "https://conflua.preflite.cn/remote/pair?device=studio_01",
      },
    );
    expect(parseDeviceAddress("https://conflua.preflite.cn/static/?device=studio_02")).toEqual({
      ok: true,
      mode: "gate",
      origin: "https://conflua.preflite.cn",
      serverDeviceId: "studio_02",
      url: "https://conflua.preflite.cn/remote/pair?device=studio_02",
    });

    expect(parseDeviceAddress("https://conflua.preflite.cn")).toEqual({
      ok: false,
      reason: "missing_server_device_id",
    });
    expect(parseDeviceAddress("https://conflua.preflite.cn/remote/pair")).toEqual({
      ok: false,
      reason: "missing_server_device_id",
    });
    expect(parseDeviceAddress("")).toEqual({ ok: false, reason: "empty" });
    expect(parseDeviceAddress("http://public.example.com:9082")).toEqual({
      ok: false,
      reason: "invalid",
    });
    expect(parseDeviceAddress("http://conflua.preflite.cn/?device=pc-home-01")).toEqual({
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
      parseDeviceAddress("https://gate.example.com/remote/pair?device=pc-home-01&extra=1"),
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
});
