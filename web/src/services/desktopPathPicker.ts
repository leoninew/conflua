import { getCurrentInstance, getCurrentScope, onMounted, onScopeDispose, readonly, ref } from "vue";
import type { Ref } from "vue";
import {
  getRemoteSessionGeneration,
  isDesktopShell,
  isLocalTarget,
  onRemoteInstanceChange,
} from "@/services/remoteContext";

export type DesktopPathPickStatus = "selected" | "cancelled";

export type DesktopPathPickResult = {
  status: DesktopPathPickStatus;
  path: string | null;
};

export type PyWebViewPathApi = {
  pick_directory?: (initialPath?: string) => Promise<unknown> | unknown;
  pick_file?: (initialPath?: string) => Promise<unknown> | unknown;
};

declare global {
  interface PyWebViewApi {
    pick_directory?: (initialPath?: string) => Promise<unknown> | unknown;
    pick_file?: (initialPath?: string) => Promise<unknown> | unknown;
  }

  interface Window {
    pywebview?: {
      api?: PyWebViewApi;
    };
  }
}

export type DesktopPathPickerCapabilities = {
  canPickDirectory: Readonly<Ref<boolean>>;
  canPickFile: Readonly<Ref<boolean>>;
  refresh: () => void;
  stop: () => void;
};

export type DesktopPathPickerFieldOptions = {
  available: Readonly<Ref<boolean>>;
  disabled?: () => boolean;
  pick: (initialPath?: string) => Promise<string | null>;
  getInitialPath: () => string;
  getContext?: () => unknown;
  isStale?: () => boolean;
  onSelected: (path: string) => Promise<void> | void;
  onError: (error: unknown) => void;
};

function getPyWebViewPathApi(): PyWebViewPathApi | undefined {
  return isDesktopShell() && isLocalTarget() ? window.pywebview?.api : undefined;
}

function parseDesktopPathPickResult(value: unknown): DesktopPathPickResult {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new Error("Invalid desktop path picker response.");
  }
  const record = value as Record<string, unknown>;
  if (record.status === "cancelled") {
    if (record.path !== null) {
      throw new Error("Invalid cancelled desktop path picker response.");
    }
    return { status: "cancelled", path: null };
  }
  if (record.status === "selected") {
    if (typeof record.path !== "string" || !record.path.trim()) {
      throw new Error("Invalid selected desktop path picker response.");
    }
    return { status: "selected", path: record.path };
  }
  throw new Error("Invalid desktop path picker status.");
}

async function pickDesktopPath(
  method: "pick_directory" | "pick_file",
  unavailableMessage: string,
  initialPath?: string,
): Promise<string | null> {
  const api = getPyWebViewPathApi();
  const bridgeMethod = api?.[method];
  if (typeof bridgeMethod !== "function") {
    throw new Error(unavailableMessage);
  }
  const generation = getRemoteSessionGeneration();
  const rawResult = await bridgeMethod.call(
    api,
    typeof initialPath === "string" ? initialPath : "",
  );
  if (generation !== getRemoteSessionGeneration()) {
    return null;
  }
  const parsed = parseDesktopPathPickResult(rawResult);
  return parsed.status === "selected" ? parsed.path : null;
}

export function isDesktopDirectoryPickerAvailable(): boolean {
  return typeof getPyWebViewPathApi()?.pick_directory === "function";
}

export function isDesktopFilePickerAvailable(): boolean {
  return typeof getPyWebViewPathApi()?.pick_file === "function";
}

export function pickDesktopDirectory(initialPath?: string): Promise<string | null> {
  return pickDesktopPath(
    "pick_directory",
    "Desktop directory picker bridge is unavailable.",
    initialPath,
  );
}

export function pickDesktopFile(initialPath?: string): Promise<string | null> {
  return pickDesktopPath("pick_file", "Desktop file picker bridge is unavailable.", initialPath);
}

export function useDesktopPathPickerCapabilities(): DesktopPathPickerCapabilities {
  const canPickDirectory = ref(isDesktopDirectoryPickerAvailable());
  const canPickFile = ref(isDesktopFilePickerAvailable());
  let stopped = false;

  function refresh(): void {
    if (stopped) {
      return;
    }
    canPickDirectory.value = isDesktopDirectoryPickerAvailable();
    canPickFile.value = isDesktopFilePickerAvailable();
  }

  const target =
    typeof window !== "undefined" &&
    typeof window.addEventListener === "function" &&
    typeof window.removeEventListener === "function"
      ? window
      : undefined;

  if (target) {
    target.addEventListener("pywebviewready", refresh);
  }

  const unsubscribe = onRemoteInstanceChange(refresh);
  function stop(): void {
    if (stopped) {
      return;
    }
    stopped = true;
    unsubscribe();
    target?.removeEventListener("pywebviewready", refresh);
  }

  if (getCurrentInstance()) {
    onMounted(refresh);
  }
  if (getCurrentScope()) {
    onScopeDispose(stop);
  }

  return {
    canPickDirectory: readonly(canPickDirectory),
    canPickFile: readonly(canPickFile),
    refresh,
    stop,
  };
}

export function useDesktopPathPickerField(options: DesktopPathPickerFieldOptions) {
  const picking = ref(false);
  let disposed = false;

  if (getCurrentScope()) {
    onScopeDispose(() => {
      disposed = true;
    });
  }

  async function browse(): Promise<boolean> {
    if (picking.value || !options.available.value || options.disabled?.()) {
      return false;
    }
    const startContext = options.getContext?.();
    const isStaleCall = () =>
      disposed || Boolean(options.isStale?.()) || options.getContext?.() !== startContext;

    picking.value = true;
    let selected: string | null = null;
    try {
      selected = await options.pick(options.getInitialPath());
    } catch (caught) {
      if (!isStaleCall()) {
        options.onError(caught);
      }
      return false;
    } finally {
      picking.value = false;
    }

    if (isStaleCall() || selected === null) {
      return false;
    }
    await options.onSelected(selected);
    return true;
  }

  return {
    picking: readonly(picking),
    browse,
  };
}
