import type { SessionModelOption } from "@/services/roomApi";

export type AgentModelListItem = {
  model: string;
  displayName: string;
  selected: boolean;
  unavailable: boolean;
  selectable: boolean;
  isDefault: boolean;
  supportedReasoningEfforts: string[];
  defaultReasoningEffort: string | null;
  configuredReasoningEffort: string | null;
  effectiveReasoningEffort: string;
};

export type BuildAgentModelItemsOptions = {
  defaultModel?: string | null;
  modelReasoningEfforts?: Readonly<Record<string, string>>;
};

export type AgentModelDisplayState = {
  visibleItems: AgentModelListItem[];
  hiddenUnselectedCount: number;
  canToggleUnselected: boolean;
};

export function resolveEffectiveDefaultModel(
  selectableModels: readonly string[],
  configuredDefault?: string | null,
): string {
  if (selectableModels.length === 0) {
    return "";
  }
  const trimmed = configuredDefault?.trim() ?? "";
  if (trimmed && selectableModels.includes(trimmed)) {
    return trimmed;
  }
  return selectableModels[0] ?? "";
}

export function resolveEffectiveReasoningEffort(
  supportedEfforts: readonly string[] | undefined,
  upstreamDefault?: string | null,
  configuredEffort?: string | null,
): string {
  const supported = supportedEfforts ?? [];
  if (!supported.length) {
    return "";
  }
  if (configuredEffort && supported.includes(configuredEffort)) {
    return configuredEffort;
  }
  if (supported.includes("high")) {
    return "high";
  }
  if (upstreamDefault && supported.includes(upstreamDefault)) {
    return upstreamDefault;
  }
  return supported[0] ?? "";
}

export function resolveNextDefaultModelAfterToggle(options: {
  previousSelectedModels: readonly string[];
  nextSelectedModels: readonly string[];
  allModels: readonly SessionModelOption[];
  currentDefaultModel?: string | null;
}): string | undefined {
  const availableSet = new Set(options.allModels.map((option) => option.model));
  const currentDefault = options.currentDefaultModel?.trim() ?? "";

  if (options.nextSelectedModels.length === 0) {
    return currentDefault ? "" : undefined;
  }

  const nextSelectable = options.nextSelectedModels.filter((modelId) => availableSet.has(modelId));
  if (nextSelectable.length === 0) {
    return currentDefault ? "" : undefined;
  }

  if (currentDefault && nextSelectable.includes(currentDefault)) {
    return undefined;
  }

  if (options.previousSelectedModels.length > 0) {
    const prevSelectedSet = new Set(options.previousSelectedModels);
    const prevImplicitDefault =
      options.allModels.find((option) => prevSelectedSet.has(option.model))?.model ?? "";
    if (prevImplicitDefault && nextSelectable.includes(prevImplicitDefault)) {
      return prevImplicitDefault;
    }
  }

  return nextSelectable[0] ?? "";
}

export function getSelectableAgentModels(
  items: readonly Pick<AgentModelListItem, "model" | "selected" | "unavailable">[],
  hasSelectedFilter: boolean,
): string[] {
  return items
    .filter((item) => !item.unavailable && (hasSelectedFilter ? item.selected : true))
    .map((item) => item.model);
}

export function buildAgentModelItems(
  allModels: readonly SessionModelOption[],
  selectedModels: readonly string[],
  options?: BuildAgentModelItemsOptions,
): AgentModelListItem[] {
  const selectedSet = new Set(selectedModels);
  const hasSelectedFilter = selectedModels.length > 0;
  const knownSet = new Set<string>();
  const draft: Omit<AgentModelListItem, "isDefault">[] = [];
  for (const option of allModels) {
    knownSet.add(option.model);
    const selected = selectedSet.has(option.model);
    const supportedReasoningEfforts = [...(option.supportedReasoningEfforts ?? [])];
    const defaultReasoningEffort = option.defaultReasoningEffort ?? null;
    const configuredReasoningEffort =
      options?.modelReasoningEfforts !== undefined
        ? (options.modelReasoningEfforts[option.model] ?? null)
        : (option.configuredReasoningEffort ?? null);
    const effectiveReasoningEffort = resolveEffectiveReasoningEffort(
      supportedReasoningEfforts,
      defaultReasoningEffort,
      configuredReasoningEffort,
    );
    draft.push({
      model: option.model,
      displayName: option.displayName || option.model,
      selected,
      unavailable: false,
      selectable: hasSelectedFilter ? selected : true,
      supportedReasoningEfforts,
      defaultReasoningEffort,
      configuredReasoningEffort,
      effectiveReasoningEffort,
    });
  }
  for (const modelId of selectedModels) {
    if (!knownSet.has(modelId)) {
      knownSet.add(modelId);
      draft.push({
        model: modelId,
        displayName: modelId,
        selected: true,
        unavailable: true,
        selectable: false,
        supportedReasoningEfforts: [],
        defaultReasoningEffort: null,
        configuredReasoningEffort: null,
        effectiveReasoningEffort: "",
      });
    }
  }
  const selectableModels = getSelectableAgentModels(draft, hasSelectedFilter);
  const configuredDefault =
    options?.defaultModel !== undefined
      ? options.defaultModel
      : (allModels.find((option) => option.isDefault)?.model ?? "");
  const effectiveDefaultModel = resolveEffectiveDefaultModel(selectableModels, configuredDefault);
  return draft.map((item) => ({
    ...item,
    isDefault: item.selectable && item.model === effectiveDefaultModel,
  }));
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
