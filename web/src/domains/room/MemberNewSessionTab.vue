<template>
  <TabsContent value="new" class="setup-field">
    <div class="setup-field-heading">
      <span id="setup-model-label">
        {{ t("models.label") }} <span class="required-mark" aria-hidden="true">*</span>
      </span>
      <AppButton
        v-if="!modelsLoading"
        variant="plain"
        class="session-reload"
        :disabled="saving"
        @click="$emit('refreshModels')"
      >
        {{ t("setup.refreshModels") }}
      </AppButton>
    </div>
    <AppLoading v-if="modelsLoading" class="session-state">{{ t("models.loading") }}</AppLoading>
    <p v-else-if="modelsError" class="field-error" role="alert">
      {{ translateMessage(modelsError) }}
    </p>
    <p v-else-if="!models.length" class="session-state">
      {{ t(hasAllowedModelFilter ? "setup.noAllowedModels" : "setup.noModels") }}
    </p>
    <template v-else>
      <AppInput
        v-if="showModelFilter"
        id="setup-model-filter"
        :model-value="modelQuery"
        :maxlength="120"
        :disabled="saving || newSessionCreated"
        :placeholder="t('setup.filterModelsPlaceholder')"
        :aria-label="t('setup.filterModels')"
        :clear-label="t('setup.clearModelFilter')"
        autocomplete="off"
        @update:model-value="$emit('update:modelQuery', $event)"
        @keydown.enter.prevent
      />
      <RadioGroupRoot
        :model-value="model"
        class="session-candidate-list model-candidate-list"
        :disabled="saving || newSessionCreated"
        aria-labelledby="setup-model-label"
        aria-required="true"
        :aria-invalid="!!modelError"
        :aria-describedby="modelError ? 'setup-model-error' : undefined"
        @update:model-value="$emit('update:model', String($event))"
      >
        <RadioGroupItem
          v-for="option in filteredModels"
          :key="option.id"
          :value="option.model"
          class="session-candidate session-candidate-choice"
        >
          <span class="session-candidate-heading">
            <span class="session-candidate-name" :title="option.displayName">
              {{ option.displayName }}
            </span>
            <span
              class="session-candidate-meta session-candidate-text model-candidate-code"
              :title="option.model"
            >
              {{ option.model }}
            </span>
          </span>
        </RadioGroupItem>
        <p v-if="!filteredModels.length" class="session-candidate session-candidate-meta">
          {{ t("setup.noMatchingModels") }}
        </p>
      </RadioGroupRoot>
      <div v-if="reasoningEfforts.length" class="setup-field">
        <span id="setup-reasoning-effort-label">
          {{ t("models.reasoningEffort") }}
          <span class="required-mark" aria-hidden="true">*</span>
        </span>
        <RadioGroupRoot
          :model-value="reasoningEffort"
          class="member-runtime-options reasoning-effort-options"
          orientation="horizontal"
          aria-labelledby="setup-reasoning-effort-label"
          aria-required="true"
          :aria-invalid="!!reasoningEffortError"
          :aria-describedby="reasoningEffortError ? 'setup-reasoning-effort-error' : undefined"
          :disabled="saving || newSessionCreated"
          @update:model-value="$emit('update:reasoningEffort', String($event))"
        >
          <RadioGroupItem
            v-for="effort in reasoningEfforts"
            :key="effort"
            :value="effort"
            class="member-runtime-option"
          >
            {{ reasoningEffortLabel(effort) }}
          </RadioGroupItem>
        </RadioGroupRoot>
        <p v-if="reasoningEffortError" id="setup-reasoning-effort-error" class="field-error">
          {{ translateMessage(reasoningEffortError) }}
        </p>
      </div>
    </template>
    <p v-if="modelError" id="setup-model-error" class="field-error">
      {{ translateMessage(modelError) }}
    </p>
  </TabsContent>
</template>

<script setup lang="ts">
  import { RadioGroupItem, RadioGroupRoot, TabsContent } from "reka-ui";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppLoading from "@/components/AppLoading.vue";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import type { SessionModelOption } from "@/services/roomApi";

  defineProps<{
    saving: boolean;
    newSessionCreated?: boolean;
    models: SessionModelOption[];
    filteredModels: SessionModelOption[];
    showModelFilter: boolean;
    hasAllowedModelFilter: boolean;
    modelsLoading: boolean;
    modelsError: MessageDescriptor | null;
    modelQuery: string;
    model: string;
    reasoningEfforts: string[];
    reasoningEffort: string;
    modelError?: MessageDescriptor;
    reasoningEffortError?: MessageDescriptor;
  }>();

  defineEmits<{
    refreshModels: [];
    "update:modelQuery": [value: string];
    "update:model": [value: string];
    "update:reasoningEffort": [value: string];
  }>();

  const { t, te } = useI18n();

  function reasoningEffortLabel(effort: string): string {
    const key = `models.efforts.${effort}`;
    return te(key) ? t(key) : effort;
  }
</script>
