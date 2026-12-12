import type { SessionModelOption } from "@/services/roomApi";

export type AgentModelListItem = {
  model: string;
  displayName: string;
  selected: boolean;
  unavailable: boolean;
};

export type AgentModelDisplayState = {
  visibleItems: AgentModelListItem[];
  hiddenUnselectedCount: number;
  canToggleUnselected: boolean;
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

export function initialAgentModelsExpanded(selectedCount: number): boolean {
  return selectedCount === 0;
}

export function shouldShowAgentModelSearch(
  items: readonly AgentModelListItem[],
  options: {
    hasSearchQuery: boolean;
    unselectedExpanded: boolean;
  },
): boolean {
  if (items.length === 0) {
    return false;
  }
  if (options.unselectedExpanded || options.hasSearchQuery) {
    return true;
  }
  const hasEnabled = items.some((item) => item.selected);
  const hasUnselected = items.some((item) => !item.selected);
  return !(hasEnabled && hasUnselected);
}

export function resolveAgentModelDisplay(
  items: readonly AgentModelListItem[],
  options: {
    hasSearchQuery: boolean;
    unselectedExpanded: boolean;
  },
): AgentModelDisplayState {
  const hasEnabled = items.some((item) => item.selected);
  const unselectedCount = items.filter((item) => !item.selected).length;
  const canToggleUnselected = !options.hasSearchQuery && hasEnabled && unselectedCount > 0;
  if (!canToggleUnselected || options.unselectedExpanded) {
    return {
      visibleItems: [...items],
      hiddenUnselectedCount: 0,
      canToggleUnselected,
    };
  }
  return {
    visibleItems: items.filter((item) => item.selected),
    hiddenUnselectedCount: unselectedCount,
    canToggleUnselected: true,
  };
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
