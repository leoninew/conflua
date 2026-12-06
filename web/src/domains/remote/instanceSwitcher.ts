import { ref } from "vue";

const open = ref(false);

export function openInstanceSwitcher(): void {
  open.value = true;
}

export function closeInstanceSwitcher(): void {
  open.value = false;
}

export function useRemoteInstanceSwitcher() {
  return {
    open,
    openSwitcher: openInstanceSwitcher,
    closeSwitcher: closeInstanceSwitcher,
  };
}
