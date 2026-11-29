import type { SessionModelOption } from "@/services/roomApi";

export type AgentModelListItem = {
  model: string;
  displayName: string;
  selected: boolean;
  unavailable: boolean;
};

export function buildAgentModelItems(
  allModels: readonly SessionModelOption[],
  selectedModels: readonly string[],
): AgentModelListItem[] {
  const selectedSet = new Set(selectedModels);
  const knownSet = new Set<string>();
  const items: AgentModelListItem[] = [];
  for (const option of allModels) {
    knownSet.add(option.model);
    items.push({
      model: option.model,
      displayName: option.displayName || option.model,
      selected: selectedSet.has(option.model),
      unavailable: false,
    });
  }
  for (const modelId of selectedModels) {
    if (!knownSet.has(modelId)) {
      knownSet.add(modelId);
      items.push({
        model: modelId,
        displayName: modelId,
        selected: true,
        unavailable: true,
      });
    }
  }
  return items;
}

export function filterAgentModelItems(
  items: readonly AgentModelListItem[],
  query: string,
): AgentModelListItem[] {
  const normalized = query.trim().toLowerCase();
  if (!normalized) {
    return [...items];
  }
  return items.filter(
    (item) =>
      item.model.toLowerCase().includes(normalized) ||
      item.displayName.toLowerCase().includes(normalized),
  );
}

export function toggleAgentModelSelection(
  selectedModels: readonly string[],
  allModels: readonly SessionModelOption[],
  modelId: string,
  checked: boolean,
): string[] {
  const nextSet = new Set(selectedModels);
  if (checked) {
    nextSet.add(modelId);
  } else {
    nextSet.delete(modelId);
  }
  const ordered: string[] = [];
  for (const option of allModels) {
    if (nextSet.has(option.model)) {
      ordered.push(option.model);
      nextSet.delete(option.model);
    }
  }
  for (const remaining of selectedModels) {
    if (nextSet.has(remaining)) {
      ordered.push(remaining);
      nextSet.delete(remaining);
    }
  }
  if (nextSet.has(modelId)) {
    ordered.push(modelId);
  }
  return ordered;
}
