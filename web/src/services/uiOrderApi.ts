import { apiClient } from "@/services/api";

export type UiOrder = {
  version: number;
  rooms: string[];
  collapsedRooms?: string[];
  channels: Record<string, string[]>;
  memberTrees: Record<string, string[]>;
};

export type UiOrderPatch = {
  rooms?: string[];
  collapsedRooms?: string[];
  channels?: Record<string, string[] | null>;
  memberTrees?: Record<string, string[] | null>;
};

export async function fetchUiOrder(): Promise<UiOrder> {
  const { data } = await apiClient.get<UiOrder>("/api/ui-order");
  return data;
}

export async function updateUiOrder(patch: UiOrderPatch): Promise<UiOrder> {
  const { data } = await apiClient.patch<UiOrder>("/api/ui-order", patch);
  return data;
}
