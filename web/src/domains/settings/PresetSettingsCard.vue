<template>
  <SettingsCard :title="t(`${messages}.title`)" :section-id="sectionId">
    <template #actions>
      <AppButton :disabled="loading || busy || !!loadError" @click="openEditor()">
        <template #icon><AppIcon name="plus" /></template>
        {{ t(`${messages}.add`) }}
      </AppButton>
    </template>

    <p v-if="activationError" role="alert" class="field-error">
      {{ translateMessage(activationError) }}
    </p>
    <AppLoading v-if="loading" class="presets-state">{{ t("common.loading") }}</AppLoading>
    <div v-else-if="loadError" class="presets-state">
      <p role="alert" class="field-error">{{ translateMessage(loadError) }}</p>
      <AppButton variant="secondary" @click="load">{{ t("common.retry") }}</AppButton>
    </div>
    <p v-else-if="!presets.length" class="presets-state">{{ t(`${messages}.empty`) }}</p>
    <table
      v-else
      class="presets-table"
      :class="{ 'role-presets-table': section === 'roles' }"
      :aria-label="t(`${messages}.title`)"
    >
      <thead>
        <tr>
          <th scope="col" class="name-column">{{ t(`${messages}.name`) }}</th>
          <th scope="col">{{ t(`${messages}.detail`) }}</th>
          <th scope="col" class="status-column">
            {{ t("settings.status") }}
          </th>
          <th scope="col" class="actions-column">{{ t(`${messages}.actions`) }}</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="preset in presets" :key="preset.id">
          <th scope="row">{{ preset.name }}</th>
          <td>
            <span class="detail-preview">{{ preset.detail }}</span>
          </td>
          <td>
            <AppCheckbox
              :model-value="preset.isActive"
              :disabled="busy"
              :aria-label="t(`${messages}.enableNamed`, { name: preset.name })"
              @update:model-value="toggleActivation(preset)"
            >
              {{ t(preset.isActive ? "settings.enabled" : "settings.disabled") }}
            </AppCheckbox>
          </td>
          <td>
            <div class="preset-actions">
              <AppTooltip v-if="section === 'roles'" :text="t('memberRoles.copyPrompt')">
                <AppButton
                  variant="plain"
                  class="preset-copy-action"
                  :aria-label="t('memberRoles.copyPromptNamed', { name: preset.name })"
                  @click="copyPrompt(preset.detail)"
                >
                  <template #icon><AppIcon name="copy" /></template>
                </AppButton>
              </AppTooltip>
              <AppButton
                variant="plain"
                :disabled="busy"
                :aria-label="t(`${messages}.editNamed`, { name: preset.name })"
                @click="openEditor(preset)"
              >
                {{ t("common.edit") }}
              </AppButton>
              <AppButton
                variant="plain"
                class="preset-delete-action"
                :disabled="busy"
                :aria-label="t(`${messages}.deleteNamed`, { name: preset.name })"
                @click="openDelete(preset)"
              >
                {{ t("common.delete") }}
              </AppButton>
            </div>
          </td>
        </tr>
      </tbody>
    </table>
  </SettingsCard>

  <AppDialog
    :open="dialog?.kind === 'edit'"
    :title="t(`${messages}.${dialog?.kind === 'edit' && dialog.preset ? 'edit' : 'add'}`)"
    :busy="busy"
    :content-class="section === 'roles' ? 'member-role-editor-dialog' : undefined"
    :initial-focus="`#${nameId}`"
    @close="close"
  >
    <form class="setup-form" novalidate @submit.prevent="save">
      <div class="setup-form-content">
        <div class="setup-field">
          <label :for="nameId">
            {{ t(`${messages}.name`) }} <span class="required-mark">*</span>
          </label>
          <AppInput
            :id="nameId"
            v-model="name"
            :clear-label="t('forms.clearName')"
            :disabled="busy"
            :invalid="!!fieldErrors.name"
            :aria-describedby="fieldErrors.name ? `${nameId}-error` : undefined"
            required
            autocomplete="off"
            @update:model-value="delete fieldErrors.name"
          />
          <p v-if="fieldErrors.name" :id="`${nameId}-error`" class="field-error" role="alert">
            {{ translateMessage(fieldErrors.name) }}
          </p>
        </div>
        <div class="setup-field">
          <label :for="detailId">
            {{ t(`${messages}.detail`) }}
            <span v-if="detailRequired" class="required-mark">*</span>
          </label>
          <AppInput
            :id="detailId"
            v-model="detail"
            :clear-label="t(`${messages}.clearDetail`)"
            :disabled="busy"
            :invalid="!!fieldErrors.detail"
            :aria-describedby="fieldErrors.detail ? `${detailId}-error` : undefined"
            multiline
            :rows="section === 'roles' ? '8' : '4'"
            :required="detailRequired"
            @update:model-value="delete fieldErrors.detail"
          />
          <p v-if="fieldErrors.detail" :id="`${detailId}-error`" class="field-error" role="alert">
            {{ translateMessage(fieldErrors.detail) }}
          </p>
        </div>
        <div class="setup-field">
          <label :for="statusId">{{ t("settings.status") }}</label>
          <AppCheckbox
            :id="statusId"
            v-model="isActive"
            class="preset-form-status"
            :disabled="busy"
          >
            {{ t(isActive ? "settings.enabled" : "settings.disabled") }}
          </AppCheckbox>
        </div>
        <p v-if="actionError" class="field-error" role="alert">
          {{ translateMessage(actionError) }}
        </p>
      </div>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="busy" @click="close">{{
          t("common.cancel")
        }}</AppButton>
        <AppButton :loading="busy" :loading-label="t('settings.saving')" @click="save">
          {{ t("settings.save") }}
        </AppButton>
      </footer>
    </form>
  </AppDialog>

  <AppDialog
    :open="dialog?.kind === 'delete'"
    :title="t(`${messages}.delete`)"
    :busy="busy"
    @close="close"
  >
    <div v-if="dialog?.kind === 'delete'" class="setup-form">
      <p class="delete-description">
        {{ t(`${messages}.deleteConfirm`, { name: dialog.preset.name }) }}
      </p>
      <p v-if="actionError" class="field-error" role="alert">
        {{ translateMessage(actionError) }}
      </p>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="busy" @click="close">{{
          t("common.cancel")
        }}</AppButton>
        <AppButton
          class="delete-confirm"
          :loading="busy"
          :loading-label="t('forms.deleting')"
          @click="remove"
        >
          {{ t("forms.confirmDelete") }}
        </AppButton>
      </footer>
    </div>
  </AppDialog>
</template>

<script setup lang="ts">
  import { onMounted, useId } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppCheckbox from "@/components/AppCheckbox.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppLoading from "@/components/AppLoading.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { usePresetSettings, type PresetSection } from "@/domains/settings/usePresetSettings";
  import { translateMessage } from "@/i18n";
  import { useToastsStore } from "@/stores/toasts";

  const { t } = useI18n();
  const toasts = useToastsStore();
  const props = defineProps<{ section: PresetSection; sectionId: string }>();
  const id = useId();
  const nameId = `${id}-name`;
  const detailId = `${id}-detail`;
  const statusId = `${id}-status`;
  const {
    messages,
    detailRequired,
    presets,
    loading,
    loadError,
    dialog,
    busy,
    actionError,
    activationError,
    name,
    detail,
    isActive,
    fieldErrors,
    load,
    openEditor,
    openDelete,
    close,
    save,
    remove,
    toggleActivation,
  } = usePresetSettings(props.section);

  async function copyPrompt(prompt: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(prompt);
      toasts.success({ key: "memberRoles.promptCopied" });
    } catch {
      toasts.error({ key: "memberRoles.copyPromptFailed" });
    }
  }

  onMounted(load);
</script>

<style scoped>
  .presets-state {
    color: hsl(var(--muted-foreground));
  }
  .presets-state button {
    margin-top: 8px;
  }
  .presets-table {
    width: 100%;
    table-layout: fixed;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }
  .presets-table th,
  .presets-table td {
    padding: 6px 8px;
    text-align: start;
    overflow-wrap: anywhere;
  }
  .presets-table tbody tr {
    border-top: 1px solid hsl(var(--border));
  }
  .presets-table :is(th, td):first-child {
    padding-inline-start: 0;
  }
  .presets-table :is(th, td):last-child {
    padding-inline-end: 0;
    text-align: end;
  }
  .presets-table th {
    font-weight: 500;
  }
  .presets-table thead th {
    color: hsl(var(--muted-foreground));
  }
  .name-column {
    width: 30%;
  }
  .status-column {
    width: 7rem;
  }
  .app-checkbox:focus-visible {
    outline: 1px dashed hsl(var(--muted-foreground) / 0.7);
    outline-offset: 2px;
  }
  .preset-form-status {
    align-self: start;
  }
  .actions-column {
    width: 116px;
  }
  .role-presets-table .actions-column {
    width: 148px;
  }
  .preset-actions {
    display: flex;
    justify-content: end;
    flex-wrap: wrap;
    gap: 4px;
  }
  .preset-actions button {
    min-height: 32px;
    padding-inline: 6px;
    border-radius: 4px;
  }
  .preset-actions button:hover {
    background: hsl(var(--muted));
  }
  .preset-delete-action {
    color: hsl(var(--destructive));
  }
  .preset-copy-action {
    width: 32px;
    justify-content: center;
  }
  .detail-preview {
    display: -webkit-box;
    overflow: hidden;
    white-space: pre-line;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
  }
  .delete-description {
    overflow-wrap: anywhere;
  }
  @media (max-width: 480px) {
    .presets-table th,
    .presets-table td {
      padding-inline: 4px;
    }
    .presets-table .name-column {
      width: 24%;
    }
    .presets-table .status-column {
      width: 5rem;
    }
    .presets-table .actions-column {
      width: 6rem;
    }
  }
</style>

<style>
  .app-dialog.member-role-editor-dialog {
    width: min(800px, calc(100vw - 32px));
  }
  .app-dialog.member-role-editor-dialog .app-input.is-multiline .app-input-control {
    max-height: min(640px, 55dvh);
  }
</style>
