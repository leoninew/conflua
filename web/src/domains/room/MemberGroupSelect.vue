<template>
  <AppSelect
    :id="id"
    v-model="selection"
    :label="label"
    :placeholder="t('sidebar.allMembers')"
    :options="options"
    :disabled="disabled"
    :invalid="invalid"
    :described-by="invalid ? `${id}-error` : undefined"
  >
    <p v-if="invalid" :id="`${id}-error`" class="field-error">{{ t("groups.unavailable") }}</p>
  </AppSelect>
</template>

<script setup lang="ts">
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppSelect, { type AppSelectOption } from "@/components/AppSelect.vue";
  import { memberTreeRows } from "@/domains/room/memberTree";
  import type { MemberGroup } from "@/services/roomApi";

  const props = defineProps<{
    id: string;
    label: string;
    groups: MemberGroup[];
    disabled?: boolean;
  }>();
  const { t } = useI18n();
  const selected = defineModel<string | null>({ required: true });
  const rootValue = "__all__";
  const selection = computed<string>({
    get: () => selected.value ?? rootValue,
    set: (value) => {
      selected.value = value === rootValue ? null : value;
    },
  });
  const rows = computed(() =>
    memberTreeRows(props.groups, []).flatMap((row) => (row.kind === "group" ? [row] : [])),
  );
  const options = computed<AppSelectOption[]>(() => [
    { value: rootValue, label: t("sidebar.allMembers") },
    ...rows.value.map((row) => ({
      value: row.group.id,
      label: row.group.name,
      depth: row.depth + 1,
    })),
  ]);
  const invalid = computed(
    () => selected.value !== null && !props.groups.some((group) => group.id === selected.value),
  );
</script>
