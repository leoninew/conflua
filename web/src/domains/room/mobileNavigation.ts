import { readonly, ref } from "vue";

const open = ref(false);
const available = ref(false);
const currentChannelName = ref("");
const hasOtherChannelUnread = ref(false);

export function openMobileNavigation(): void {
  if (available.value) {
    open.value = true;
  }
}

export function closeMobileNavigation(): void {
  open.value = false;
}

export function setMobileNavigationOpen(value: boolean): void {
  open.value = available.value ? value : false;
}

export function setMobileNavigationAvailable(value: boolean): void {
  available.value = value;
  if (!value) {
    open.value = false;
  }
}

export function updateMobileNavigationContext(context: {
  channelName?: string;
  hasOtherChannelUnread?: boolean;
}): void {
  if (context.channelName !== undefined) {
    currentChannelName.value = context.channelName;
  }
  if (context.hasOtherChannelUnread !== undefined) {
    hasOtherChannelUnread.value = context.hasOtherChannelUnread;
  }
}

export function resetMobileNavigationContext(): void {
  open.value = false;
  available.value = false;
  currentChannelName.value = "";
  hasOtherChannelUnread.value = false;
}

export function useMobileNavigation() {
  return {
    open: readonly(open),
    available: readonly(available),
    currentChannelName: readonly(currentChannelName),
    hasOtherChannelUnread: readonly(hasOtherChannelUnread),
    openNavigation: openMobileNavigation,
    closeNavigation: closeMobileNavigation,
    setOpen: setMobileNavigationOpen,
    setAvailable: setMobileNavigationAvailable,
    updateContext: updateMobileNavigationContext,
    reset: resetMobileNavigationContext,
  };
}
