export interface AppMenuVisibility {
  showQuickThemeButton: boolean;
  showAppearanceItem: boolean;
  appearanceMobileOnly: boolean;
  showSettingsItem: boolean;
  showHelpItem: boolean;
  showGithubItem: boolean;
  showAboutItem: boolean;
}

export function resolveAppMenuVisibility(options: {
  isRemoteControlled: boolean;
  sessionReady: boolean;
}): AppMenuVisibility {
  if (options.isRemoteControlled) {
    return {
      showQuickThemeButton: options.sessionReady,
      showAppearanceItem: true,
      appearanceMobileOnly: options.sessionReady,
      showSettingsItem: false,
      showHelpItem: false,
      showGithubItem: false,
      showAboutItem: true,
    };
  }
  return {
    showQuickThemeButton: options.sessionReady,
    showAppearanceItem: options.sessionReady,
    appearanceMobileOnly: true,
    showSettingsItem: options.sessionReady,
    showHelpItem: true,
    showGithubItem: true,
    showAboutItem: true,
  };
}
