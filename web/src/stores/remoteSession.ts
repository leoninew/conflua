import type { Pinia } from "pinia";

import { onRemoteInstanceChange } from "@/services/remoteContext";
import { useAssistantDrawerStore } from "@/stores/assistantDrawer";
import { useChannelsStore } from "@/stores/channels";
import { useDirectChatStore } from "@/stores/directChat";
import { useMemberActivityStore } from "@/stores/memberActivity";
import { useNavigationActivity } from "@/stores/navigationActivity";
import { usePanelPreferencesStore } from "@/stores/panelPreferences";
import { usePreferencesStore } from "@/stores/preferences";
import { useRoomsStore } from "@/stores/rooms";
import { useRuntimeModelsStore } from "@/stores/runtimeModels";
import { useSessionModelsStore } from "@/stores/sessionModels";
import { useUiOrderStore } from "@/stores/uiOrder";

export function resetInstanceStores(pinia?: Pinia): void {
  useNavigationActivity(pinia).reset();
  useAssistantDrawerStore(pinia).reset();
  useMemberActivityStore(pinia).reset();
  useRoomsStore(pinia).reset();
  useChannelsStore(pinia).reset();
  useDirectChatStore(pinia).reset();
  usePanelPreferencesStore(pinia).reset();
  useRuntimeModelsStore(pinia).reset();
  useSessionModelsStore(pinia).reset();
  usePreferencesStore(pinia).reset();
  useUiOrderStore(pinia).reset();
}

export function bindRemoteStoreLifecycle(pinia?: Pinia): () => void {
  return onRemoteInstanceChange(() => {
    resetInstanceStores(pinia);
  });
}
