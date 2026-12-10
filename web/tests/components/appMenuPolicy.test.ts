import { describe, expect, it } from "vitest";

import { resolveAppMenuVisibility } from "@/components/appMenuPolicy";

describe("resolveAppMenuVisibility", () => {
  it("exposes full menu on local PC and restricts remote-controlled mode to appearance + about", () => {
    expect(resolveAppMenuVisibility({ isRemoteControlled: false, sessionReady: true })).toEqual({
      showQuickThemeButton: true,
      showAppearanceItem: true,
      appearanceMobileOnly: true,
      showSettingsItem: true,
      showHelpItem: true,
      showGithubItem: true,
      showAboutItem: true,
    });

    expect(resolveAppMenuVisibility({ isRemoteControlled: true, sessionReady: true })).toEqual({
      showQuickThemeButton: true,
      showAppearanceItem: true,
      appearanceMobileOnly: true,
      showSettingsItem: false,
      showHelpItem: false,
      showGithubItem: false,
      showAboutItem: true,
    });

    expect(resolveAppMenuVisibility({ isRemoteControlled: true, sessionReady: false })).toEqual({
      showQuickThemeButton: false,
      showAppearanceItem: true,
      appearanceMobileOnly: false,
      showSettingsItem: false,
      showHelpItem: false,
      showGithubItem: false,
      showAboutItem: true,
    });
  });
});
