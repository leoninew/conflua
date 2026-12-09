import { describe, expect, it } from "vitest";

import {
  setDesktopSidebarMounted,
  shouldShowHeaderDeviceSwitcher,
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

  it("shows header device switcher on mobile across workspace, error, and pairing routes", () => {
    expect(
      shouldShowHeaderDeviceSwitcher({
        mobile: true,
        desktopSidebarMounted: false,
        isSettingsRoute: false,
        routeName: "channel",
        hasDeviceSwitcher: true,
      }),
    ).toBe(true);
    expect(
      shouldShowHeaderDeviceSwitcher({
        mobile: true,
        desktopSidebarMounted: true,
        isSettingsRoute: false,
        routeName: "remote-pair",
        hasDeviceSwitcher: true,
      }),
    ).toBe(true);
  });

  it("hides header device switcher on settings, remote picker, or when no switcher is available", () => {
    expect(
      shouldShowHeaderDeviceSwitcher({
        mobile: true,
        desktopSidebarMounted: false,
        isSettingsRoute: true,
        routeName: "preferences",
        hasDeviceSwitcher: true,
      }),
    ).toBe(false);
    expect(
      shouldShowHeaderDeviceSwitcher({
        mobile: true,
        desktopSidebarMounted: false,
        isSettingsRoute: false,
        routeName: "remote-picker",
        hasDeviceSwitcher: true,
      }),
    ).toBe(false);
    expect(
      shouldShowHeaderDeviceSwitcher({
        mobile: true,
        desktopSidebarMounted: false,
        isSettingsRoute: false,
        routeName: "connections",
        hasDeviceSwitcher: true,
      }),
    ).toBe(false);
    expect(
      shouldShowHeaderDeviceSwitcher({
        mobile: true,
        desktopSidebarMounted: false,
        isSettingsRoute: false,
        routeName: "channel",
        hasDeviceSwitcher: false,
      }),
    ).toBe(false);
  });

  it("shows desktop header device switcher only as fallback when workbench sidebar is not mounted", () => {
    expect(
      shouldShowHeaderDeviceSwitcher({
        mobile: false,
        desktopSidebarMounted: true,
        isSettingsRoute: false,
        routeName: "channel",
        hasDeviceSwitcher: true,
      }),
    ).toBe(false);
    expect(
      shouldShowHeaderDeviceSwitcher({
        mobile: false,
        desktopSidebarMounted: false,
        isSettingsRoute: false,
        routeName: "channel",
        hasDeviceSwitcher: true,
      }),
    ).toBe(true);
  });
});
