import { computed } from "vue";

import { useOrderedItems } from "@/composables/useStoredOrder";
import type { Channel } from "@/services/channelApi";
import { useUiOrderStore } from "@/stores/uiOrder";

export function useChannelOrder(roomId: () => string | undefined, channels: () => Channel[]) {
  const uiOrderStore = useUiOrderStore();
  const defaultChannel = computed(() => channels().find((channel) => channel.isDefault));
  const { orderedItems: sortableChannels, moveItem: moveChannel } = useOrderedItems(
    () => uiOrderStore.getChannelOrder(roomId()),
    (ids) => uiOrderStore.setChannelOrder(roomId(), ids),
    () => channels().filter((channel) => !channel.isDefault),
  );
  const availableChannels = computed(() => [
    ...(defaultChannel.value ? [defaultChannel.value] : []),
    ...sortableChannels.value,
  ]);

  return { defaultChannel, sortableChannels, availableChannels, moveChannel };
}
