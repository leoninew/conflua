import type { Channel } from "@/services/channelApi";

export const CHANNEL_NAME_MAX_LENGTH = 40;

export function nextChannelName(
  existingChannels: readonly Pick<Channel, "name">[],
  baseLabel: string,
): string {
  const normalizedBase = baseLabel.trim() || "New channel";
  const taken = new Set(existingChannels.map((channel) => channel.name.trim().toLowerCase()));
  let index = 1;
  while (index < 1000) {
    const candidate = `${normalizedBase} ${index}`;
    if (!taken.has(candidate.toLowerCase())) {
      return candidate;
    }
    index += 1;
  }
  return `${normalizedBase} ${Date.now()}`.slice(0, CHANNEL_NAME_MAX_LENGTH).trim();
}
