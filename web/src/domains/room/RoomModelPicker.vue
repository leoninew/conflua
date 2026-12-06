<template>
  <div v-if="member" class="composer-model-picker" @mouseenter="retryRead">
    <PopoverRoot v-if="hasChoices" v-model:open="popoverOpen" :modal="false">
      <PopoverTrigger as-child>
        <button
          type="button"
          class="model-picker-trigger"
          :aria-label="triggerAriaLabel"
          :title="triggerTitle"
          :aria-expanded="popoverOpen"
          aria-haspopup="dialog"
          :disabled="disabled || loading || updating"
          @mousedown.prevent
        >
          <span
            v-if="loading || updating"
            class="model-picker-spinner"
            role="status"
            :aria-label="t(loading ? 'models.loading' : 'models.updating')"
          >
            <AppSpinner />
          </span>
          <span class="model-picker-name">{{ currentModelLabel }}</span>
          <span v-if="currentEffortLabel" class="model-picker-effort">
            · {{ currentEffortLabel }}
          </span>
          <AppIcon name="chevron-down" class="model-picker-chevron" />
        </button>
      </PopoverTrigger>
      <PopoverPortal>
        <PopoverContent
          class="model-popover"
          role="dialog"
          :aria-label="t('models.choices', { name: member.name })"
          side="top"
          align="start"
          :side-offset="8"
          :collision-padding="12"
          @open-auto-focus.prevent
          @close-auto-focus.prevent
        >
          <div v-if="modelOptions.length > 0" class="model-popover-section">
            <div class="model-popover-heading">{{ t("models.label") }}</div>
            <div
              class="model-popover-options"
              role="group"
              :aria-label="t('models.choices', { name: member.name })"
            >
              <button
                v-for="option in modelOptions"
                :key="option.id"
                type="button"
                class="routing-choice model-choice"
                :title="option.displayName"
                :aria-pressed="option.model === catalog?.currentModel"
                :disabled="disabled || loading || updating"
                @click="chooseModel(option.model)"
              >
                {{ option.model }}
              </button>
            </div>
          </div>
          <div v-if="reasoningEfforts.length > 0" class="model-popover-section">
            <div class="model-popover-heading">{{ t("models.reasoningEffort") }}</div>
            <div
              class="model-popover-options"
              role="group"
              :aria-label="t('models.effortChoices', { name: member.name })"
            >
              <button
                v-for="effort in reasoningEfforts"
                :key="effort"
                type="button"
                class="routing-choice model-choice"
                :title="effort"
                :aria-pressed="effort === catalog?.currentReasoningEffort"
                :disabled="disabled || loading || updating"
                @click="chooseEffort(effort)"
              >
                {{ reasoningEffortLabel(effort) }}
              </button>
            </div>
          </div>
        </PopoverContent>
      </PopoverPortal>
    </PopoverRoot>
    <span
      v-else-if="loading || updating"
      class="model-picker-status"
      role="status"
      :aria-label="t(loading ? 'models.loading' : 'models.updating')"
    >
      <AppSpinner />
    </span>
    <span v-else-if="catalog?.currentModel" class="model-picker-readonly" :title="triggerTitle">
      <span class="model-picker-name">{{ catalog.currentModel }}</span>
      <span v-if="currentEffortLabel" class="model-picker-effort">· {{ currentEffortLabel }}</span>
    </span>
    <span v-else-if="catalog" class="model-picker-readonly">
      {{ t("models.empty") }}
    </span>
  </div>
</template>

<script setup lang="ts">
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { PopoverContent, PopoverPortal, PopoverRoot, PopoverTrigger } from "reka-ui";

  import AppIcon from "@/components/AppIcon.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import { currentModelEfforts, useSessionModels } from "@/domains/room/useSessionModels";
  import type { Member } from "@/services/roomApi";

  const props = defineProps<{
    roomId: string;
    channelId: string;
    member: Member | undefined;
    disabled: boolean;
  }>();
  const { t, te } = useI18n();
  const { catalog, loading, updating, refresh, select, selectReasoningEffort } = useSessionModels(
    () => props.roomId,
    () => props.channelId,
    () => props.member,
  );

  const popoverOpen = ref(false);

  const modelOptions = computed(() => catalog.value?.models ?? []);
  const reasoningEfforts = computed(() => currentModelEfforts(catalog.value));
  const hasChoices = computed(
    () => modelOptions.value.length > 0 || reasoningEfforts.value.length > 0,
  );
  const currentModelLabel = computed(() => catalog.value?.currentModel || t("models.label"));
  const currentEffortLabel = computed(() =>
    catalog.value?.currentReasoningEffort
      ? reasoningEffortLabel(catalog.value.currentReasoningEffort)
      : "",
  );
  const triggerTitle = computed(() => {
    const model = catalog.value?.currentModelDisplayName || catalog.value?.currentModel || "";
    if (!model) {
      return t("models.label");
    }
    return currentEffortLabel.value ? `${model} · ${currentEffortLabel.value}` : model;
  });
  const triggerAriaLabel = computed(() =>
    props.member
      ? `${t("models.choices", { name: props.member.name })}: ${triggerTitle.value}`
      : triggerTitle.value,
  );

  function reasoningEffortLabel(effort: string): string {
    const key = `models.efforts.${effort}`;
    return te(key) ? t(key) : effort;
  }

  function closePopover(): void {
    popoverOpen.value = false;
  }

  watch(
    [
      () => props.roomId,
      () => props.channelId,
      () => props.member?.id,
      () => props.member?.sessionId,
      () => props.disabled,
    ],
    closePopover,
  );

  function retryRead(): void {
    if (!props.disabled && !catalog.value && !loading.value && !updating.value) {
      void refresh();
    }
  }

  async function chooseModel(model: string): Promise<void> {
    await select(model);
    if (!reasoningEfforts.value.length) {
      closePopover();
    }
  }

  function chooseEffort(effort: string): void {
    closePopover();
    void selectReasoningEffort(effort);
  }
</script>
