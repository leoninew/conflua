<template>
  <template v-if="member">
    <div class="routing-row" @mouseenter="retryRead">
      <span class="routing-label">{{ t("models.label") }}</span>
      <div
        class="routing-options model-options"
        role="group"
        :aria-label="t('models.choices', { name: member.name })"
      >
        <span
          v-if="loading || updating"
          role="status"
          :aria-label="t(loading ? 'models.loading' : 'models.updating')"
        >
          <AppSpinner />
        </span>
        <span
          v-if="catalog && !catalog.currentModel && !modelOptions.length"
          class="routing-choice"
        >
          {{ t("models.empty") }}
        </span>
        <button
          v-if="catalog?.currentModel"
          type="button"
          class="routing-choice model-choice"
          :title="currentModelTitle"
          aria-pressed="true"
          :disabled="disabled || loading || updating"
        >
          {{ catalog.currentModel }}
        </button>
        <PopoverRoot v-if="modelOptions.length > 0" v-model:open="modelMoreOpen" :modal="false">
          <PopoverTrigger as-child>
            <button
              type="button"
              class="routing-choice model-choice model-more"
              :aria-label="t('models.all')"
              :aria-expanded="modelMoreOpen"
              aria-haspopup="dialog"
              :disabled="disabled || loading || updating"
              @pointerenter="openModelMore"
              @pointerleave="scheduleModelClose"
              @focus="openModelMore"
              @blur="scheduleModelClose"
              @click.stop.prevent="toggleModelMore"
            >
              ...
            </button>
          </PopoverTrigger>
          <PopoverPortal>
            <PopoverContent
              class="model-popover"
              role="dialog"
              :aria-label="t('models.choices', { name: member.name })"
              side="top"
              align="start"
              :side-offset="6"
              :collision-padding="12"
              @pointerenter="cancelModelClose"
              @pointerleave="scheduleModelClose"
              @focusin="cancelModelClose"
              @focusout="scheduleModelClose"
              @open-auto-focus.prevent
              @close-auto-focus.prevent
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
            </PopoverContent>
          </PopoverPortal>
        </PopoverRoot>
      </div>
    </div>
    <div
      v-if="reasoningEfforts.length || catalog?.currentReasoningEffort"
      class="routing-row"
      @mouseenter="retryRead"
    >
      <span class="routing-label">{{ t("models.reasoningEffort") }}</span>
      <div
        class="routing-options model-options"
        role="group"
        :aria-label="t('models.effortChoices', { name: member.name })"
      >
        <button
          v-if="catalog?.currentReasoningEffort"
          type="button"
          class="routing-choice model-choice"
          :title="catalog.currentReasoningEffort"
          aria-pressed="true"
          :disabled="disabled || loading || updating"
        >
          {{ reasoningEffortLabel(catalog.currentReasoningEffort) }}
        </button>
        <PopoverRoot
          v-if="reasoningEfforts.length > 0"
          v-model:open="effortMoreOpen"
          :modal="false"
        >
          <PopoverTrigger as-child>
            <button
              type="button"
              class="routing-choice model-choice model-more"
              :aria-label="t('models.allEfforts')"
              :aria-expanded="effortMoreOpen"
              aria-haspopup="dialog"
              :disabled="disabled || loading || updating"
              @pointerenter="openEffortMore"
              @pointerleave="scheduleEffortClose"
              @focus="openEffortMore"
              @blur="scheduleEffortClose"
              @click.stop.prevent="toggleEffortMore"
            >
              ...
            </button>
          </PopoverTrigger>
          <PopoverPortal>
            <PopoverContent
              class="model-popover"
              role="dialog"
              :aria-label="t('models.effortChoices', { name: member.name })"
              side="top"
              align="start"
              :side-offset="6"
              :collision-padding="12"
              @pointerenter="cancelEffortClose"
              @pointerleave="scheduleEffortClose"
              @focusin="cancelEffortClose"
              @focusout="scheduleEffortClose"
              @open-auto-focus.prevent
              @close-auto-focus.prevent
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
            </PopoverContent>
          </PopoverPortal>
        </PopoverRoot>
      </div>
    </div>
  </template>
</template>

<script setup lang="ts">
  import { computed, onUnmounted, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { PopoverContent, PopoverPortal, PopoverRoot, PopoverTrigger } from "reka-ui";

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

  const modelMoreOpen = ref(false);
  const effortMoreOpen = ref(false);
  let modelCloseTimer: ReturnType<typeof setTimeout> | undefined;
  let effortCloseTimer: ReturnType<typeof setTimeout> | undefined;

  const currentModelTitle = computed(
    () => catalog.value?.currentModelDisplayName || catalog.value?.currentModel || "",
  );
  const modelOptions = computed(() => catalog.value?.models ?? []);
  const reasoningEfforts = computed(() => currentModelEfforts(catalog.value));

  function reasoningEffortLabel(effort: string): string {
    const key = `models.efforts.${effort}`;
    return te(key) ? t(key) : effort;
  }

  function cancelModelClose(): void {
    if (modelCloseTimer !== undefined) {
      clearTimeout(modelCloseTimer);
    }
    modelCloseTimer = undefined;
  }

  function cancelEffortClose(): void {
    if (effortCloseTimer !== undefined) {
      clearTimeout(effortCloseTimer);
    }
    effortCloseTimer = undefined;
  }

  function closeModelMore(): void {
    cancelModelClose();
    modelMoreOpen.value = false;
  }

  function closeEffortMore(): void {
    cancelEffortClose();
    effortMoreOpen.value = false;
  }

  function closeAllPopovers(): void {
    closeModelMore();
    closeEffortMore();
  }

  watch(
    [
      () => props.roomId,
      () => props.channelId,
      () => props.member?.id,
      () => props.member?.sessionId,
      () => props.disabled,
    ],
    closeAllPopovers,
  );

  function retryRead(): void {
    if (!props.disabled && !catalog.value && !loading.value && !updating.value) {
      void refresh();
    }
  }

  function openModelMore(): void {
    closeEffortMore();
    cancelModelClose();
    modelMoreOpen.value = true;
  }

  function scheduleModelClose(): void {
    cancelModelClose();
    modelCloseTimer = setTimeout(() => {
      modelMoreOpen.value = false;
      modelCloseTimer = undefined;
    }, 160);
  }

  function toggleModelMore(): void {
    if (modelMoreOpen.value) {
      closeModelMore();
    } else {
      openModelMore();
    }
  }

  function chooseModel(model: string): void {
    closeModelMore();
    void select(model);
  }

  function openEffortMore(): void {
    closeModelMore();
    cancelEffortClose();
    effortMoreOpen.value = true;
  }

  function scheduleEffortClose(): void {
    cancelEffortClose();
    effortCloseTimer = setTimeout(() => {
      effortMoreOpen.value = false;
      effortCloseTimer = undefined;
    }, 160);
  }

  function toggleEffortMore(): void {
    if (effortMoreOpen.value) {
      closeEffortMore();
    } else {
      openEffortMore();
    }
  }

  function chooseEffort(effort: string): void {
    closeEffortMore();
    void selectReasoningEffort(effort);
  }

  onUnmounted(() => {
    cancelModelClose();
    cancelEffortClose();
  });
</script>
