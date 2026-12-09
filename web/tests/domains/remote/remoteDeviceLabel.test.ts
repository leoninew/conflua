import { describe, expect, it } from "vitest";

import { resolveGateDeviceLabel, resolveLanDeviceLabel } from "@/domains/remote/remoteDeviceLabel";

describe("remoteDeviceLabel", () => {
  it("resolves LAN label by precedence: custom > gateway > hostname > instanceId > fallback", () => {
    expect(
      resolveLanDeviceLabel({
        lanLabel: "Studio PC",
        gatewayLabel: "Gateway",
        hostname: "192.168.1.10",
        instanceId: "inst-1",
        fallback: "LAN",
      }),
    ).toBe("Studio PC");

    expect(
      resolveLanDeviceLabel({
        gatewayLabel: "Gateway",
        hostname: "192.168.1.10",
        instanceId: "inst-1",
        fallback: "LAN",
      }),
    ).toBe("Gateway");

    expect(
      resolveLanDeviceLabel({
        hostname: "192.168.1.10",
        instanceId: "inst-1",
        fallback: "LAN",
      }),
    ).toBe("192.168.1.10");

    expect(
      resolveLanDeviceLabel({
        instanceId: "inst-1",
        fallback: "LAN",
      }),
    ).toBe("inst-1");

    expect(resolveLanDeviceLabel({ fallback: "LAN" })).toBe("LAN");
  });

  it("resolves Gate device label from known instances, instanceId, or fallback", () => {
    const knownInstances = [{ instanceId: "pc-1", label: "Office PC" }, { instanceId: "pc-2" }];

    expect(
      resolveGateDeviceLabel({
        knownInstances,
        instanceId: "pc-1",
        fallback: "Select",
      }),
    ).toBe("Office PC");

    expect(
      resolveGateDeviceLabel({
        knownInstances,
        instanceId: "pc-2",
        fallback: "Select",
      }),
    ).toBe("pc-2");

    expect(
      resolveGateDeviceLabel({
        knownInstances,
        fallback: "Select",
      }),
    ).toBe("Select");

    expect(resolveGateDeviceLabel({ knownInstances })).toBe("");
  });
});
