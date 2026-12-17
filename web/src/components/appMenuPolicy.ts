export type AppMenuSettingsTarget = "preferences" | "client-settings" | null;

export interface AppMenuVisibility {
  directClientSettings: boolean;
  showQuickThemeButton: boolean;
  showAppearanceItem: boolean;
  appearanceMobileOnly: boolean;
  showBackLocalItem: boolean;
  showSettingsItem: boolean;
  settingsTarget: AppMenuSettingsTarget;
  showShortcutsItem: boolean;
  showHelpItem: boolean;
  showAboutItem: boolean;
}

export function resolveAppMenuVisibility(options: {
  isRemoteControlled: boolean;
  isPeerControlled?: boolean;
  sessionReady: boolean;
  isMobileClient?: boolean;
  isDesktopShell?: boolean;
}): AppMenuVisibility {
  const isDesktop = options.isDesktopShell === true;
  const isPeerControlled = options.isPeerControlled === true;
  if (options.isMobileClient && !isDesktop) {
    return {
      directClientSettings: true,
      showQuickThemeButton: false,
      showAppearanceItem: false,
      appearanceMobileOnly: false,
      showBackLocalItem: false,
      showSettingsItem: false,
      settingsTarget: "client-settings",
      showShortcutsItem: false,
      showHelpItem: false,
      showAboutItem: false,
    };
  }
  if (options.isRemoteControlled || isPeerControlled) {
    const canOpenClientSettings = !isDesktop && !isPeerControlled;
    return {
      directClientSettings: false,
      showQuickThemeButton: options.sessionReady,
      showAppearanceItem: true,
      appearanceMobileOnly: options.sessionReady,
      showBackLocalItem: isPeerControlled,
      showSettingsItem: canOpenClientSettings,
      settingsTarget: canOpenClientSettings ? "client-settings" : null,
      showShortcutsItem: true,
      showHelpItem: true,
      showAboutItem: true,
    };
  }
  return {
    directClientSettings: false,
    showQuickThemeButton: options.sessionReady,
    showAppearanceItem: options.sessionReady,
    appearanceMobileOnly: true,
    showBackLocalItem: false,
    showSettingsItem: options.sessionReady,
    settingsTarget: options.sessionReady ? "preferences" : null,
    showShortcutsItem: true,
    showHelpItem: true,
    showAboutItem: true,
  };
}
