import { describe, expect, it, vi } from "vitest";

import {
  gatewayPreflightErrorKey,
  probeGatewayReachability,
} from "@/domains/settings/gatewayPreflight";

describe("probeGatewayReachability", () => {
  it("maps preflight failure reasons to i18n keys", () => {
    expect(gatewayPreflightErrorKey("timeout")).toBe("gateways.timeout");
    expect(gatewayPreflightErrorKey("network")).toBe("gateways.unreachable");
    expect(gatewayPreflightErrorKey(undefined)).toBe("gateways.unreachable");
  });
  it("resolves ok when no-cors fetch succeeds", async () => {
    const fetchMock = vi.fn(async () => new Response(null, { status: 200 }));
    const result = await probeGatewayReachability("https://gate.example.com", 1000, fetchMock);
    expect(result).toEqual({ ok: true });
    expect(fetchMock).toHaveBeenCalledWith(
      "https://gate.example.com",
      expect.objectContaining({
        method: "GET",
        mode: "no-cors",
        cache: "no-store",
        credentials: "omit",
        signal: expect.any(AbortSignal),
      }),
    );
  });

  it("reports network failure when fetch rejects immediately", async () => {
    const fetchMock = vi.fn(async () => {
      throw new TypeError("Failed to fetch");
    });
    const result = await probeGatewayReachability("https://dead.example.com", 1000, fetchMock);
    expect(result).toEqual({ ok: false, reason: "network" });
  });

  it("aborts and reports timeout when fetch hangs past deadline", async () => {
    const fetchMock = vi.fn(
      (_input: RequestInfo | URL, init?: RequestInit) =>
        new Promise<Response>((_resolve, reject) => {
          init?.signal?.addEventListener("abort", () => {
            reject(new DOMException("Aborted", "AbortError"));
          });
        }),
    );
    const result = await probeGatewayReachability("https://slow.example.com", 20, fetchMock);
    expect(result).toEqual({ ok: false, reason: "timeout" });
  });
});
