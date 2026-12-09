import { describe, expect, it } from "vitest";

import {
  setDesktopSidebarMounted,
  shouldShowAppDeviceFooter,
  useDesktopSidebarMounted,
} from "@/domains/room/desktopSidebarState";

describe("desktopSidebarState", () => {
  it("tracks whether the desktop workbench sidebar is currently mounted", () => {
    const mounted = useDesktopSidebarMounted();
    setDesktopSidebarMounted(true);
    expect(mounted.value).toBe(true);
    setDesktopSidebarMounted(false);
    expect(mounted.value).toBe(false);
  });

  it("shows app device footer on mobile across workspace, error, and pairing routes", () => {
    expect(
      shouldShowAppDeviceFooter({
        mobile: true,
        desktopSidebarMounted: false,
        isSettingsRoute: false,
        routeName: "channel",
        hasDeviceSwitcher: true,
      }),
    ).toBe(true);
    expect(
      shouldShowAppDeviceFooter({
        mobile: true,
        desktopSidebarMounted: true,
        isSettingsRoute: false,
        routeName: "remote-pair",
        hasDeviceSwitcher: true,
      }),
    ).toBe(true);
  });

  it("hides app device footer on settings, remote picker, or when no switcher is available", () => {
    expect(
      shouldShowAppDeviceFooter({
        mobile: true,
        desktopSidebarMounted: false,
        isSettingsRoute: true,
        routeName: "preferences",
        hasDeviceSwitcher: true,
      }),
    ).toBe(false);
    expect(
      shouldShowAppDeviceFooter({
        mobile: true,
        desktopSidebarMounted: false,
        isSettingsRoute: false,
        routeName: "remote-picker",
        hasDeviceSwitcher: true,
      }),
    ).toBe(false);
    expect(
      shouldShowAppDeviceFooter({
        mobile: true,
        desktopSidebarMounted: false,
        isSettingsRoute: false,
        routeName: "channel",
        hasDeviceSwitcher: false,
      }),
    ).toBe(false);
  });

  it("shows desktop app device footer only as fallback when workbench sidebar is not mounted", () => {
    expect(
      shouldShowAppDeviceFooter({
        mobile: false,
        desktopSidebarMounted: true,
        isSettingsRoute: false,
        routeName: "channel",
        hasDeviceSwitcher: true,
      }),
    ).toBe(false);
    expect(
      shouldShowAppDeviceFooter({
        mobile: false,
        desktopSidebarMounted: false,
        isSettingsRoute: false,
        routeName: "channel",
        hasDeviceSwitcher: true,
      }),
    ).toBe(true);
  });
});
