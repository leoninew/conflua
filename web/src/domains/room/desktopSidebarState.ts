import { readonly, ref } from "vue";

const desktopSidebarMounted = ref(false);
const desktopNavigationInset = ref(0);

export function setDesktopSidebarMounted(mounted: boolean): void {
  desktopSidebarMounted.value = mounted;
}

export function useDesktopSidebarMounted() {
  return readonly(desktopSidebarMounted);
}

export function setDesktopNavigationInset(inset: number): void {
  const normalized = Number.isFinite(inset) ? Math.max(0, Math.round(inset)) : 0;
  if (desktopNavigationInset.value !== normalized) {
    desktopNavigationInset.value = normalized;
  }
}

export function useDesktopNavigationInset() {
  return readonly(desktopNavigationInset);
}

export interface HeaderDeviceSwitcherContext {
  isSettingsRoute: boolean;
  routeName?: string | symbol | null;
  mobile: boolean;
  desktopSidebarMounted: boolean;
  hasDeviceSwitcher: boolean;
}

export function shouldShowHeaderDeviceSwitcher(ctx: HeaderDeviceSwitcherContext): boolean {
  if (
    !ctx.mobile ||
    ctx.isSettingsRoute ||
    ctx.routeName === "connections" ||
    ctx.routeName === "client-settings" ||
    ctx.routeName === "remote-picker" ||
    !ctx.hasDeviceSwitcher
  ) {
    return false;
  }
  return true;
}
