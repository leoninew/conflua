import { describe, expect, it, vi } from "vitest";

import {
  resolveSettingsHash,
  scrollToSettingsSection,
  type FocusableSectionElement,
} from "@/domains/settings/settingsNavigation";

describe("resolveSettingsHash", () => {
  it("maps general and legacy system hashes to general group sections", () => {
    expect(resolveSettingsHash("#settings-system", true)).toEqual({
      group: "general",
      sectionId: "appearance",
      elementId: "settings-general",
    });
    expect(resolveSettingsHash("#settings-appearance", true)).toEqual({
      group: "general",
      sectionId: "appearance",
      elementId: "settings-appearance",
    });
    expect(resolveSettingsHash("#settings-language", false)).toEqual({
      group: "general",
      sectionId: "language",
      elementId: "settings-language",
    });
    expect(resolveSettingsHash("#settings-auto-read", false)).toEqual({
      group: "general",
      sectionId: "auto-read",
      elementId: "settings-auto-read",
    });
    expect(resolveSettingsHash("#settings-user-name", false)).toEqual({
      group: "general",
      sectionId: "user-name",
      elementId: "settings-user-name",
    });
    expect(resolveSettingsHash("#settings-about", true)).toEqual({
      group: "general",
      sectionId: "about",
      elementId: "settings-about",
    });
    expect(resolveSettingsHash("#settings-app-update", true)).toEqual({
      group: "general",
      sectionId: "about",
      elementId: "settings-about",
    });
  });

  it("maps connection hashes in local PC mode and preserves legacy pending/devices/lan/gate links", () => {
    expect(resolveSettingsHash("#settings-remote-gateways", true)).toEqual({
      group: "connection",
      sectionId: "remote-gateways",
      elementId: "settings-remote-gateways",
    });
    expect(resolveSettingsHash("#settings-remote-access", true)).toEqual({
      group: "connection",
      sectionId: "remote-gateways",
      elementId: "settings-remote-gateways",
    });
    expect(resolveSettingsHash("#settings-remote-lan", true)).toEqual({
      group: "connection",
      sectionId: "remote-lan",
      elementId: "settings-remote-lan",
    });
    expect(resolveSettingsHash("#settings-remote-gate", true)).toEqual({
      group: "connection",
      sectionId: "remote-gateways",
      elementId: "settings-remote-gate",
    });
    expect(resolveSettingsHash("#settings-remote-hosts", true)).toEqual({
      group: "connection",
      sectionId: "remote-hosts",
      elementId: "settings-remote-hosts",
    });
    expect(resolveSettingsHash("#settings-remote-auth", true)).toEqual({
      group: "connection",
      sectionId: "remote-auth",
      elementId: "settings-remote-auth",
    });
    expect(resolveSettingsHash("#settings-remote-pending", true)).toEqual({
      group: "connection",
      sectionId: "remote-auth",
      elementId: "settings-remote-auth",
    });
    expect(resolveSettingsHash("#settings-remote-devices", true)).toEqual({
      group: "connection",
      sectionId: "remote-auth",
      elementId: "settings-remote-devices",
    });
  });

  it("maps gateway and fallback hashes cleanly for remote client views", () => {
    expect(resolveSettingsHash("#settings-connection", false)).toEqual({
      group: "connection",
      sectionId: "remote-gateways",
      elementId: "settings-connection",
    });
    expect(resolveSettingsHash("#settings-remote-gateways", false)).toEqual({
      group: "connection",
      sectionId: "remote-gateways",
      elementId: "settings-remote-gateways",
    });
    expect(resolveSettingsHash("#settings-remote-lan", false)).toEqual({
      group: "connection",
      sectionId: "remote-gateways",
      elementId: "settings-remote-gateways",
    });
    expect(resolveSettingsHash("#settings-remote-auth", false)).toEqual({
      group: "connection",
      sectionId: "remote-gateways",
      elementId: "settings-remote-gateways",
    });
  });

  it("maps agent hashes and ignores unknown hashes", () => {
    expect(resolveSettingsHash("#settings-codex", true)).toEqual({
      group: "agents",
      sectionId: "codex",
      elementId: "settings-codex",
    });
    expect(resolveSettingsHash("#settings-claude", false)).toEqual({
      group: "agents",
      sectionId: "claude",
      elementId: "settings-claude",
    });
    expect(resolveSettingsHash("#unknown", true)).toBeNull();
  });
});

describe("scrollToSettingsSection", () => {
  it("scrolls without focusing on pointer navigation", () => {
    const headingFocus = vi.fn();
    const sectionFocus = vi.fn();
    const scrollIntoView = vi.fn();
    const section: FocusableSectionElement = {
      focus: sectionFocus,
      scrollIntoView,
      querySelector: vi.fn(() => ({ focus: headingFocus })),
    };

    scrollToSettingsSection(section, { focus: false });

    expect(headingFocus).not.toHaveBeenCalled();
    expect(sectionFocus).not.toHaveBeenCalled();
    expect(scrollIntoView).toHaveBeenCalledWith({ block: "start" });
  });

  it("focuses the section heading instead of the outer section on keyboard navigation", () => {
    const headingFocus = vi.fn();
    const sectionFocus = vi.fn();
    const scrollIntoView = vi.fn();
    const section: FocusableSectionElement = {
      focus: sectionFocus,
      scrollIntoView,
      querySelector: vi.fn(() => ({ focus: headingFocus })),
    };

    scrollToSettingsSection(section, { focus: true });

    expect(headingFocus).toHaveBeenCalledWith({ preventScroll: true });
    expect(sectionFocus).not.toHaveBeenCalled();
    expect(scrollIntoView).toHaveBeenCalledWith({ block: "start" });
  });

  it("falls back to focusing the target element when no section heading exists", () => {
    const sectionFocus = vi.fn();
    const scrollIntoView = vi.fn();
    const section: FocusableSectionElement = {
      focus: sectionFocus,
      scrollIntoView,
      querySelector: vi.fn(() => null),
    };

    scrollToSettingsSection(section, { focus: true });

    expect(sectionFocus).toHaveBeenCalledWith({ preventScroll: true });
    expect(scrollIntoView).toHaveBeenCalledWith({ block: "start" });
  });
});
