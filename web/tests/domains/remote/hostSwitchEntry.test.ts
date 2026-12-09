import { describe, expect, it } from "vitest";

import {
  resolveAppMenuHostSwitchAction,
  resolveInitialStateEscapeAction,
  resolveInitialStateEscapeActions,
} from "@/domains/remote/hostSwitchEntry";

describe("hostSwitchEntry", () => {
  it("always exposes Android gateway manager in AppMenu regardless of session state", () => {
    for (const routeName of [
      "room",
      "channel",
      "remote-pair",
      "remote-picker",
      "preferences",
      undefined,
    ]) {
      expect(
        resolveAppMenuHostSwitchAction({
          isAndroidShell: true,
          accessMode: "lan",
          hasActivePeer: false,
          canRunWorkspaceSession: false,
          routeName,
          mobile: true,
        }),
      ).toBe("android-gateway");
    }
  });

  it("routes H5 Gate and LAN AppMenu gateway item to gateway settings only when session is authorized", () => {
    expect(
      resolveAppMenuHostSwitchAction({
        isAndroidShell: false,
        accessMode: "gate",
        hasActivePeer: false,
        canRunWorkspaceSession: false,
        routeName: "remote-pair",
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
    ).toBe("web-gateway-settings");
    expect(
      resolveAppMenuHostSwitchAction({
        isAndroidShell: false,
        accessMode: "lan",
        hasActivePeer: false,
        canRunWorkspaceSession: false,
        routeName: "remote-pair",
      }),
    ).toBeNull();
    expect(
      resolveAppMenuHostSwitchAction({
        isAndroidShell: false,
        accessMode: "lan",
        hasActivePeer: false,
        canRunWorkspaceSession: true,
        routeName: "room",
      }),
    ).toBe("web-gateway-settings");
  });

  it("resolves RoomPage initial-state escape actions across PC peer, Android Gate/LAN, and H5", () => {
    expect(
      resolveInitialStateEscapeActions({
        isAndroidShell: false,
        accessMode: "local",
        hasActivePeer: true,
        canRunWorkspaceSession: true,
      }),
    ).toEqual(["back-local"]);
    expect(
      resolveInitialStateEscapeAction({
        isAndroidShell: false,
        accessMode: "local",
        hasActivePeer: false,
        canRunWorkspaceSession: true,
      }),
    ).toBeNull();
    expect(
      resolveInitialStateEscapeActions({
        isAndroidShell: true,
        accessMode: "gate",
        hasActivePeer: false,
        canRunWorkspaceSession: true,
      }),
    ).toEqual(["gate-dialog", "android-gateway"]);
    expect(
      resolveInitialStateEscapeActions({
        isAndroidShell: true,
        accessMode: "lan",
        hasActivePeer: false,
        canRunWorkspaceSession: true,
      }),
    ).toEqual(["android-gateway"]);
    expect(
      resolveInitialStateEscapeActions({
        isAndroidShell: false,
        accessMode: "gate",
        hasActivePeer: false,
        canRunWorkspaceSession: true,
      }),
    ).toEqual(["gate-dialog"]);
    expect(
      resolveInitialStateEscapeActions({
        isAndroidShell: false,
        accessMode: "lan",
        hasActivePeer: false,
        canRunWorkspaceSession: true,
      }),
    ).toEqual(["web-gateway-settings"]);
  });

  it("exposes back-local in AppMenu on narrow desktop viewport when controlling a remote peer", () => {
    expect(
      resolveAppMenuHostSwitchAction({
        isAndroidShell: false,
        accessMode: "local",
        hasActivePeer: true,
        canRunWorkspaceSession: true,
        routeName: "room",
        mobile: true,
      }),
    ).toBe("back-local");
    expect(
      resolveAppMenuHostSwitchAction({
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
