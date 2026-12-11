import { describe, expect, it } from "vitest";

import { resolveAppMenuVisibility } from "@/components/appMenuPolicy";

describe("resolveAppMenuVisibility", () => {
  it("exposes full menu on local PC and routes settings to preferences", () => {
    expect(
      resolveAppMenuVisibility({
        isRemoteControlled: false,
        sessionReady: true,
        isMobileClient: false,
        isDesktopShell: true,
      }),
    ).toEqual({
      directClientSettings: false,
      showQuickThemeButton: true,
      showAppearanceItem: true,
      appearanceMobileOnly: true,
      showSettingsItem: true,
      settingsTarget: "preferences",
      showHelpItem: true,
      showGithubItem: true,
      showAboutItem: true,
    });
  });

  it("restricts desktop remote peer control to appearance + about without PC or client settings", () => {
    expect(
      resolveAppMenuVisibility({
        isRemoteControlled: true,
        sessionReady: true,
        isMobileClient: false,
        isDesktopShell: true,
      }),
    ).toEqual({
      directClientSettings: false,
      showQuickThemeButton: true,
      showAppearanceItem: true,
      appearanceMobileOnly: true,
      showSettingsItem: false,
      settingsTarget: null,
      showHelpItem: false,
      showGithubItem: false,
      showAboutItem: true,
    });
  });

  it("exposes client settings in remote desktop browsers and hides PC settings", () => {
    expect(
      resolveAppMenuVisibility({
        isRemoteControlled: true,
        sessionReady: true,
        isMobileClient: false,
        isDesktopShell: false,
      }),
    ).toEqual({
      directClientSettings: false,
      showQuickThemeButton: true,
      showAppearanceItem: true,
      appearanceMobileOnly: true,
      showSettingsItem: true,
      settingsTarget: "client-settings",
      showHelpItem: false,
      showGithubItem: false,
      showAboutItem: true,
    });

    expect(
      resolveAppMenuVisibility({
        isRemoteControlled: true,
        sessionReady: false,
        isMobileClient: false,
        isDesktopShell: false,
      }),
    ).toEqual({
      directClientSettings: false,
      showQuickThemeButton: false,
      showAppearanceItem: true,
      appearanceMobileOnly: false,
      showSettingsItem: true,
      settingsTarget: "client-settings",
      showHelpItem: false,
      showGithubItem: false,
      showAboutItem: true,
    });
  });

  it("uses a direct client settings button on mobile in both local and remote modes", () => {
    for (const isRemoteControlled of [false, true]) {
      expect(
        resolveAppMenuVisibility({
          isRemoteControlled,
          sessionReady: true,
          isMobileClient: true,
          isDesktopShell: false,
        }),
      ).toEqual({
        directClientSettings: true,
        showQuickThemeButton: false,
        showAppearanceItem: false,
        appearanceMobileOnly: false,
        showSettingsItem: false,
        settingsTarget: "client-settings",
        showHelpItem: false,
        showGithubItem: false,
        showAboutItem: false,
      });
    }
  });
});
