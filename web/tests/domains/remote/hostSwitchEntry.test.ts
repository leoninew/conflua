import { describe, expect, it } from "vitest";

import {
  resolveAppMenuHostSwitchAction,
  resolveInitialStateEscapeAction,
  resolveTopbarHostSwitchAction,
} from "@/domains/remote/hostSwitchEntry";

describe("hostSwitchEntry", () => {
  it("always exposes Android host switcher on non-settings routes regardless of session state", () => {
    for (const routeName of ["room", "channel", "remote-pair", "remote-picker", undefined]) {
      expect(
        resolveTopbarHostSwitchAction({
          isAndroidShell: true,
          accessMode: "lan",
          hasActivePeer: false,
          canRunWorkspaceSession: false,
          routeName,
          mobile: true,
        }),
      ).toBe("android-switch");
    }
    expect(
      resolveTopbarHostSwitchAction({
        isAndroidShell: true,
        accessMode: "lan",
        hasActivePeer: false,
        canRunWorkspaceSession: true,
        routeName: "preferences",
        mobile: true,
      }),
    ).toBeNull();
  });

  it("exposes Gate dialog everywhere except remote-picker and preferences", () => {
    expect(
      resolveTopbarHostSwitchAction({
        isAndroidShell: false,
        accessMode: "gate",
        hasActivePeer: false,
        canRunWorkspaceSession: false,
        routeName: "remote-pair",
      }),
    ).toBe("gate-dialog");
    expect(
      resolveTopbarHostSwitchAction({
        isAndroidShell: false,
        accessMode: "gate",
        hasActivePeer: false,
        canRunWorkspaceSession: false,
        routeName: "remote-picker",
      }),
    ).toBeNull();
    expect(
      resolveAppMenuHostSwitchAction({
        isAndroidShell: false,
        accessMode: "gate",
        hasActivePeer: false,
        canRunWorkspaceSession: true,
        routeName: "room",
      }),
    ).toBe("gate-dialog");
  });

  it("guards unauthorized H5 LAN from redirecting to settings while allowing authorized LAN", () => {
    expect(
      resolveTopbarHostSwitchAction({
        isAndroidShell: false,
        accessMode: "lan",
        hasActivePeer: false,
        canRunWorkspaceSession: false,
        routeName: "remote-pair",
      }),
    ).toBeNull();
    expect(
      resolveTopbarHostSwitchAction({
        isAndroidShell: false,
        accessMode: "lan",
        hasActivePeer: false,
        canRunWorkspaceSession: true,
        routeName: "room",
      }),
    ).toBe("lan-settings");
    expect(
      resolveAppMenuHostSwitchAction({
        isAndroidShell: false,
        accessMode: "lan",
        hasActivePeer: false,
        canRunWorkspaceSession: true,
        routeName: "room",
      }),
    ).toBe("lan-settings");
  });

  it("resolves RoomPage initial-state escape actions for PC remote peer, Android, and remote Web", () => {
    expect(
      resolveInitialStateEscapeAction({
        isAndroidShell: false,
        accessMode: "local",
        hasActivePeer: true,
        canRunWorkspaceSession: true,
      }),
    ).toBe("back-local");
    expect(
      resolveInitialStateEscapeAction({
        isAndroidShell: false,
        accessMode: "local",
        hasActivePeer: false,
        canRunWorkspaceSession: true,
      }),
    ).toBeNull();
    expect(
      resolveInitialStateEscapeAction({
        isAndroidShell: true,
        accessMode: "lan",
        hasActivePeer: false,
        canRunWorkspaceSession: true,
      }),
    ).toBe("android-switch");
    expect(
      resolveInitialStateEscapeAction({
        isAndroidShell: false,
        accessMode: "gate",
        hasActivePeer: false,
        canRunWorkspaceSession: true,
      }),
    ).toBe("gate-dialog");
    expect(
      resolveInitialStateEscapeAction({
        isAndroidShell: false,
        accessMode: "lan",
        hasActivePeer: false,
        canRunWorkspaceSession: true,
      }),
    ).toBe("lan-settings");
  });

  it("exposes back-local on narrow desktop viewport when controlling a remote peer", () => {
    expect(
      resolveTopbarHostSwitchAction({
        isAndroidShell: false,
        accessMode: "local",
        hasActivePeer: true,
        canRunWorkspaceSession: true,
        routeName: "room",
        mobile: true,
      }),
    ).toBe("back-local");
    expect(
      resolveTopbarHostSwitchAction({
        isAndroidShell: false,
        accessMode: "local",
        hasActivePeer: true,
        canRunWorkspaceSession: true,
        routeName: "room",
        mobile: false,
      }),
    ).toBeNull();
  });
});
