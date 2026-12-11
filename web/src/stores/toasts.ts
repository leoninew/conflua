import { defineStore } from "pinia";
import { ref } from "vue";
import type { MessageDescriptor } from "@/i18n";

export type ToastTone = "success" | "error" | "info";
export type ToastAction = {
  label: MessageDescriptor;
  onClick: () => void;
};
export type ToastOptions = {
  action?: ToastAction;
};
export type ToastMessage = {
  id: number;
  message: MessageDescriptor;
  tone: ToastTone;
  action?: ToastAction;
};

export const useToastsStore = defineStore("toasts", () => {
  const items = ref<ToastMessage[]>([]);
  let nextId = 0;

  function show(
    message: MessageDescriptor,
    tone: ToastTone = "info",
    options?: ToastOptions,
  ): number {
    const id = ++nextId;
    const toast: ToastMessage = {
      id,
      message,
      tone,
      ...(options?.action ? { action: options.action } : {}),
    };
    items.value = [...items.value, toast].slice(-3);
    return id;
  }

  function dismiss(id: number): void {
    items.value = items.value.filter((item) => item.id !== id);
  }

  return {
    items,
    show,
    dismiss,
    success: (message: MessageDescriptor, options?: ToastOptions) =>
      show(message, "success", options),
    error: (message: MessageDescriptor, options?: ToastOptions) => show(message, "error", options),
    info: (message: MessageDescriptor, options?: ToastOptions) => show(message, "info", options),
  };
});
