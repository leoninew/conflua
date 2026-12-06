import { watch } from "vue";

export type BackHandler = () => boolean;

interface BackHandlerEntry {
  handler: BackHandler;
}

declare global {
  interface Window {
    __confluaHandleBack?: () => boolean;
  }
}

const entries: BackHandlerEntry[] = [];

export function handleMobileBack(): boolean {
  const snapshot = [...entries];
  for (let index = snapshot.length - 1; index >= 0; index -= 1) {
    const entry = snapshot[index];
    if (!entry) {
      continue;
    }
    try {
      if (entry.handler()) {
        return true;
      }
    } catch {
      continue;
    }
  }
  return false;
}

export function installMobileBackBridge(): void {
  if (typeof window === "undefined") {
    return;
  }
  window.__confluaHandleBack = (): boolean => handleMobileBack();
}

export function registerBackHandler(handler: BackHandler): () => void {
  installMobileBackBridge();
  const entry: BackHandlerEntry = { handler };
  entries.push(entry);

  let active = true;
  return () => {
    if (!active) {
      return;
    }
    active = false;
    const index = entries.indexOf(entry);
    if (index !== -1) {
      entries.splice(index, 1);
    }
  };
}

export function useBackHandler(isActive: () => boolean, onBack: () => void): void {
  watch(
    isActive,
    (active, _previous, onCleanup) => {
      if (!active) {
        return;
      }
      onCleanup(
        registerBackHandler(() => {
          if (!isActive()) {
            return false;
          }
          onBack();
          return true;
        }),
      );
    },
    { immediate: true, flush: "sync" },
  );
}

installMobileBackBridge();
