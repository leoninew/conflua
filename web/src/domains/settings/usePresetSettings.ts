import { ref } from "vue";

import { inlineSkills } from "@/domains/room/inlineSkills";
import type { MessageDescriptor } from "@/i18n";
import { ApiClientError, describeApiError } from "@/services/api";
import {
  createMemberRole,
  deleteMemberRole,
  listMemberRoles,
  setMemberRoleActivation,
  updateMemberRole,
  type MemberRole,
} from "@/services/memberRoleApi";
import {
  createTopicTemplate,
  deleteTopicTemplate,
  listTopicTemplates,
  setTopicTemplateActivation,
  updateTopicTemplate,
  type TopicTemplate,
} from "@/services/topicTemplateApi";

type PresetDraft = { name: string; detail: string; isActive: boolean };
type Preset = PresetDraft & { id: string };
type FieldErrors = Partial<Record<"name" | "detail", MessageDescriptor>>;
type PresetDialog = { kind: "edit"; preset?: Preset } | { kind: "delete"; preset: Preset };
export type PresetSection = "roles" | "topics";

function rolePreset({ id, name, prompt, isActive }: MemberRole): Preset {
  return { id, name, detail: prompt, isActive };
}

function topicPreset({ id, name, description, isActive }: TopicTemplate): Preset {
  return { id, name, detail: description, isActive };
}

const sections = {
  roles: {
    messages: "memberRoles",
    nameLimit: 80,
    detailLimit: 6000,
    detailRequired: true,
    conflict: "member_role_name_conflict",
    list: async () => (await listMemberRoles()).map(rolePreset),
    save: async ({ name, detail, isActive }: PresetDraft, id?: string) =>
      rolePreset(
        id
          ? await updateMemberRole(id, { name, prompt: detail, isActive })
          : await createMemberRole({ name, prompt: detail, isActive }),
      ),
    setActivation: async (id: string, active: boolean) =>
      rolePreset(await setMemberRoleActivation(id, active)),
    remove: deleteMemberRole,
  },
  topics: {
    messages: "topicTemplates",
    nameLimit: 40,
    detailLimit: 300,
    detailRequired: false,
    conflict: "topic_template_name_conflict",
    list: async () => (await listTopicTemplates()).map(topicPreset),
    save: async ({ name, detail, isActive }: PresetDraft, id?: string) =>
      topicPreset(
        id
          ? await updateTopicTemplate(id, { name, description: detail, isActive })
          : await createTopicTemplate({ name, description: detail, isActive }),
      ),
    setActivation: async (id: string, active: boolean) =>
      topicPreset(await setTopicTemplateActivation(id, active)),
    remove: deleteTopicTemplate,
  },
} as const;

export function usePresetSettings(section: PresetSection) {
  const config = sections[section];
  const presets = ref<Preset[]>([]);
  const loading = ref(false);
  const loadError = ref<MessageDescriptor | null>(null);
  const dialog = ref<PresetDialog>();
  const busy = ref(false);
  const actionError = ref<MessageDescriptor | null>(null);
  const activationError = ref<MessageDescriptor | null>(null);
  const name = ref("");
  const detail = ref("");
  const isActive = ref(true);
  const fieldErrors = ref<FieldErrors>({});

  async function load(): Promise<void> {
    if (loading.value || busy.value) {
      return;
    }
    loading.value = true;
    loadError.value = null;
    activationError.value = null;
    try {
      presets.value = await config.list();
    } catch (caught) {
      loadError.value = describeApiError(caught, `${config.messages}.loadFailed`);
    } finally {
      loading.value = false;
    }
  }

  function openEditor(preset?: Preset): void {
    name.value = preset?.name ?? "";
    detail.value = preset?.detail ?? "";
    isActive.value = preset?.isActive ?? true;
    fieldErrors.value = {};
    actionError.value = null;
    dialog.value = { kind: "edit", preset };
  }

  function openDelete(preset: Preset): void {
    actionError.value = null;
    dialog.value = { kind: "delete", preset };
  }

  function close(): void {
    if (!busy.value) {
      dialog.value = undefined;
      fieldErrors.value = {};
      actionError.value = null;
    }
  }

  function checkInput(request: PresetDraft): FieldErrors {
    const errors: FieldErrors = {};
    if (!request.name || [...request.name].length > config.nameLimit) {
      errors.name = { key: `${config.messages}.invalidName` };
    }
    if (
      (config.detailRequired && !request.detail) ||
      [...request.detail].length > config.detailLimit
    ) {
      errors.detail = { key: `${config.messages}.invalidDetail` };
    } else if (section === "roles" && inlineSkills(request.detail).length) {
      errors.detail = { key: "memberRoles.noSkillLinks" };
    }
    return errors;
  }

  async function save(): Promise<void> {
    const target = dialog.value;
    if (target?.kind !== "edit" || busy.value) {
      return;
    }
    const request = {
      name: name.value.trim(),
      detail: detail.value.trim(),
      isActive: isActive.value,
    };
    fieldErrors.value = checkInput(request);
    actionError.value = null;
    if (fieldErrors.value.name || fieldErrors.value.detail) {
      return;
    }
    busy.value = true;
    try {
      const preset = await config.save(request, target.preset?.id);
      if (target.preset) {
        presets.value = presets.value.map((item) => (item.id === preset.id ? preset : item));
      } else {
        presets.value = [...presets.value, preset];
      }
      dialog.value = undefined;
    } catch (caught) {
      const message = describeApiError(caught, "errors.save");
      if (caught instanceof ApiClientError && caught.code === config.conflict) {
        fieldErrors.value.name = message;
      } else {
        actionError.value = message;
      }
    } finally {
      busy.value = false;
    }
  }

  async function remove(): Promise<void> {
    const target = dialog.value;
    if (target?.kind !== "delete" || busy.value) {
      return;
    }
    actionError.value = null;
    busy.value = true;
    try {
      await config.remove(target.preset.id);
      presets.value = presets.value.filter((item) => item.id !== target.preset.id);
      dialog.value = undefined;
    } catch (caught) {
      actionError.value = describeApiError(caught, "errors.remove");
    } finally {
      busy.value = false;
    }
  }

  async function toggleActivation(preset: Preset): Promise<void> {
    if (busy.value) {
      return;
    }
    busy.value = true;
    activationError.value = null;
    try {
      const updated = await config.setActivation(preset.id, !preset.isActive);
      presets.value = presets.value.map((item) => (item.id === updated.id ? updated : item));
    } catch (caught) {
      activationError.value = describeApiError(caught, "errors.save");
    } finally {
      busy.value = false;
    }
  }

  return {
    messages: config.messages,
    detailRequired: config.detailRequired,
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
  };
}
