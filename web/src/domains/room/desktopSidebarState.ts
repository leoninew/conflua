import { readonly, ref } from "vue";

const desktopSidebarMounted = ref(false);

export function setDesktopSidebarMounted(mounted: boolean): void {
  desktopSidebarMounted.value = mounted;
}

export function useDesktopSidebarMounted() {
  return readonly(desktopSidebarMounted);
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
