export type AppMenuSettingsTarget = "preferences" | "client-settings" | null;

export interface AppMenuVisibility {
  directClientSettings: boolean;
  showQuickThemeButton: boolean;
  showAppearanceItem: boolean;
  appearanceMobileOnly: boolean;
  showSettingsItem: boolean;
  settingsTarget: AppMenuSettingsTarget;
  showHelpItem: boolean;
  showGithubItem: boolean;
  showAboutItem: boolean;
}

export function resolveAppMenuVisibility(options: {
  isRemoteControlled: boolean;
  sessionReady: boolean;
  isMobileClient?: boolean;
  isDesktopShell?: boolean;
}): AppMenuVisibility {
  const isDesktop = options.isDesktopShell === true;
  if (options.isMobileClient && !isDesktop) {
    return {
      directClientSettings: true,
      showQuickThemeButton: false,
      showAppearanceItem: false,
      appearanceMobileOnly: false,
      showSettingsItem: false,
      settingsTarget: "client-settings",
      showHelpItem: false,
      showGithubItem: false,
      showAboutItem: false,
    };
  }
  if (options.isRemoteControlled) {
    const canOpenClientSettings = !isDesktop && options.sessionReady;
    return {
      directClientSettings: false,
      showQuickThemeButton: options.sessionReady,
      showAppearanceItem: true,
      appearanceMobileOnly: options.sessionReady,
      showSettingsItem: canOpenClientSettings,
      settingsTarget: canOpenClientSettings ? "client-settings" : null,
      showHelpItem: false,
      showGithubItem: false,
      showAboutItem: true,
    };
  }
  return {
    directClientSettings: false,
    showQuickThemeButton: options.sessionReady,
    showAppearanceItem: options.sessionReady,
    appearanceMobileOnly: true,
    showSettingsItem: options.sessionReady,
    settingsTarget: options.sessionReady ? "preferences" : null,
    showHelpItem: true,
    showGithubItem: true,
    showAboutItem: true,
  };
}
