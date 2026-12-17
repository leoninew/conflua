import { computed, onScopeDispose, ref, watch } from "vue";

import type { MessageDescriptor } from "@/i18n";
import { ApiClientError, describeApiError } from "@/services/api";
import type { AgentRuntime, SessionModelOption } from "@/services/roomApi";
import { usePreferencesStore } from "@/stores/preferences";
import { useRuntimeModelsStore } from "@/stores/runtimeModels";

export function useAgentRuntimeModels(options: {
  runtime: () => AgentRuntime;
  local?: () => boolean;
  active?: () => boolean;
  enabled?: () => boolean;
}) {
  const preferences = usePreferencesStore();
  const runtimeModels = useRuntimeModelsStore();

  const allModels = ref<SessionModelOption[]>([]);
  const loading = ref(false);
  const loaded = ref(false);
  const error = ref<MessageDescriptor | null>(null);
  let requestSeq = 0;
  let disposed = false;

  const isLocal = computed(() => Boolean(options.local?.()));
  const isActive = computed(() => options.active?.() ?? true);
  const isEnabled = computed(() => options.enabled?.() ?? true);
  const currentConfig = computed(() => preferences.agents[options.runtime()]);
  const loadFailed = computed(() => preferences.error?.key === "settings.loadFailed");
  const effectiveModelProxy = computed(() =>
    options.runtime() === "codex" ? "" : (currentConfig.value.HTTPS_PROXY ?? ""),
  );

  async function reload(force = false): Promise<void> {
    const targetRuntime = options.runtime();
    const local = isLocal.value;
    const requestId = ++requestSeq;
    loadedRuntime = targetRuntime;
    loadedConfigKey = `${currentConfig.value.path}\0${effectiveModelProxy.value}`;
    error.value = null;
    if (!force) {
      const cached = runtimeModels.getCached(targetRuntime, { local });
      if (cached !== undefined) {
        allModels.value = cached;
        loaded.value = true;
        loading.value = false;
        return;
      }
    }
    loading.value = true;
    try {
      const result = await runtimeModels.load(targetRuntime, { local, force });
      if (disposed || requestId !== requestSeq) {
        return;
      }
      allModels.value = result;
      loaded.value = true;
    } catch (caught) {
      if (
        disposed ||
        requestId !== requestSeq ||
        (caught instanceof ApiClientError && caught.kind === "canceled")
      ) {
        return;
      }
      error.value = describeApiError(caught, "settings.agentModelsLoadFailed");
    } finally {
      if (!disposed && requestId === requestSeq) {
        loading.value = false;
      }
    }
  }

  let loadedRuntime: AgentRuntime | null = null;
  let loadedConfigKey: string | null = null;

  watch(
    [
      isActive,
      isEnabled,
      options.runtime,
      () => currentConfig.value.path,
      effectiveModelProxy,
      () => preferences.loading,
      loadFailed,
    ],
    ([active, enabled, runtime, path, proxy, prefsLoading, prefsLoadFailed]) => {
      if (!enabled) {
        requestSeq += 1;
        loading.value = false;
        error.value = null;
        loadedRuntime = null;
        loadedConfigKey = null;
        return;
      }
      if (!active || prefsLoading || prefsLoadFailed) {
        return;
      }
      const configKey = `${path}\0${proxy}`;
      if (loadedRuntime === runtime && loadedConfigKey === configKey) {
        return;
      }
      const configChanged =
        loadedRuntime === runtime && loadedConfigKey !== null && loadedConfigKey !== configKey;
      if (loadedRuntime !== runtime) {
        loaded.value = false;
      }
      loadedRuntime = runtime;
      loadedConfigKey = configKey;
      void reload(configChanged);
    },
    { immediate: true },
  );

  onScopeDispose(() => {
    disposed = true;
  });

  return {
    allModels,
    loading,
    loaded,
    error,
    reload,
  };
}
