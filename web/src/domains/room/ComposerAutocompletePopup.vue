<template>
  <div v-if="pickerOpen" class="capability-picker" :class="{ 'member-picker': memberPicker }">
    <div class="capability-picker-heading">
      <span>{{ t(memberPicker ? "composer.selectMember" : "composer.selectSkill") }}</span>
      <button
        v-if="!memberPicker"
        type="button"
        class="icon-button"
        :aria-label="t('composer.refreshSkills')"
        :disabled="catalog?.skillsLoading"
        @mousedown.prevent
        @click="emit('refreshCapabilities')"
      >
        <AppIcon name="refresh" />
      </button>
    </div>
    <div
      id="capability-options"
      role="listbox"
      :aria-label="t(memberPicker ? 'composer.availableMembers' : 'composer.availableSkills')"
    >
      <button
        v-for="option in options"
        :id="`capability-${option.index}`"
        :key="option.id"
        type="button"
        role="option"
        tabindex="-1"
        class="capability-option"
        :aria-selected="activeIndex === option.index"
        @mousedown.prevent
        @mouseenter="activeIndex = option.index"
        @click="selectOption(option)"
      >
        <span
          class="capability-option-label"
          :class="{ 'member-option-label': option.type === 'member' }"
          :title="option.type === 'skill' ? `/${option.label}` : undefined"
        >
          <AppIcon v-if="option.type === 'member'" :name="option.icon" class="member-marker" />
          <span v-else aria-hidden="true">/</span>
          <span class="capability-option-name">{{ option.label }}</span>
          <span
            v-if="option.type === 'member' && option.model"
            class="member-option-model"
            :title="option.model"
          >
            {{ option.model }}
          </span>
        </span>
        <span
          v-if="option.type === 'skill' && option.description"
          class="capability-option-description"
          :title="option.description"
        >
          {{ option.description }}
        </span>
      </button>
    </div>
    <div v-if="memberPicker && !options.length" class="capability-picker-status" role="status">
      <p>{{ t("composer.noMembers") }}</p>
    </div>
    <div v-if="!memberPicker && skillStatusMessage" class="capability-picker-status" role="status">
      <p>{{ skillStatusMessage }}</p>
    </div>
  </div>
</template>

<script setup lang="ts">
  import { computed, nextTick, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import {
    composerPickerKeyAction,
    shouldOpenComposerPicker,
    type ComposerQuery,
  } from "@/domains/room/composerQuery";
  import {
    memberMarkerIcon,
    memberSessionModel,
    memberSessionRuntime,
  } from "@/domains/room/memberSessionName";
  import type { ComposerCatalog } from "@/domains/room/useRoomCapabilities";
  import { translateMessage } from "@/i18n";
  import type { Member, Session, SkillReference } from "@/services/roomApi";

  const props = defineProps<{
    query?: ComposerQuery;
    ready: boolean;
    sending: boolean;
    agentMembers: Member[];
    members: Member[];
    sessions: Session[];
    catalog?: ComposerCatalog;
  }>();

  const emit = defineEmits<{
    selectMember: [member: Member];
    selectSkill: [skill: SkillReference];
    dismiss: [];
    ensureCapabilities: [];
    refreshCapabilities: [];
  }>();

  const { t } = useI18n();
  const activeIndex = ref(0);
  const memberPicker = computed(() => props.query?.kind === "member");
  const options = computed(() => {
    const search = props.query?.text.toLocaleLowerCase() ?? "";
    if (memberPicker.value) {
      return props.agentMembers
        .filter((member) => member.name.toLocaleLowerCase().includes(search))
        .map((member, index) => ({
          type: "member" as const,
          id: member.id,
          label: member.name,
          icon: memberMarkerIcon(
            member,
            memberSessionRuntime(member, props.members, props.sessions),
          ),
          model: memberSessionModel(member, props.members, props.sessions),
          index,
        }));
    }
    return (props.catalog?.skills ?? [])
      .filter((skill) => skill.enabled)
      .map((skill) => ({
        type: skill.type,
        id: skill.id,
        name: skill.name,
        label: skill.displayName,
        description: `${skill.source}${skill.pluginId ? ` · ${skill.pluginId}` : ""} · ${skill.description}`,
      }))
      .filter((option) =>
        `${option.name} ${option.label} ${option.description}`.toLocaleLowerCase().includes(search),
      )
      .map((option, index) => ({ ...option, index }));
  });

  const skillStatusMessage = computed(() => {
    if (memberPicker.value) {
      return "";
    }
    if (props.catalog?.skillsLoading) {
      return t("composer.loadingSkills");
    }
    const issues = Array.from(
      new Set(
        (props.catalog?.issues ?? [])
          .map((issue) => translateMessage(issue).trim())
          .filter(Boolean),
      ),
    );
    if (issues.length > 0) {
      return issues.join(" ");
    }
    return options.value.length ? "" : t("composer.noSkills");
  });

  const pickerOpen = computed(() =>
    shouldOpenComposerPicker({
      query: props.query,
      ready: props.ready,
      sending: props.sending,
      optionCount: options.value.length,
      skillsLoading: props.catalog?.skillsLoading,
      hasSkillIssues: Boolean(props.catalog?.issues.length),
    }),
  );

  const activeDescendant = computed(() =>
    pickerOpen.value && options.value[activeIndex.value]
      ? `capability-${activeIndex.value}`
      : undefined,
  );

  const skillQueryActive = computed(
    () =>
      (pickerOpen.value && !memberPicker.value) ||
      Boolean(props.ready && !props.sending && props.query?.kind === "skill"),
  );

  watch(
    skillQueryActive,
    (active) => {
      if (active) {
        emit("ensureCapabilities");
      }
    },
    { immediate: true },
  );

  watch(options, () => {
    activeIndex.value = 0;
  });

  function selectOption(option: (typeof options.value)[number]): void {
    if (!pickerOpen.value) {
      return;
    }
    if (option.type === "member") {
      const member = props.agentMembers.find((candidate) => candidate.id === option.id);
      if (member) {
        emit("selectMember", member);
      }
      return;
    }
    emit("selectSkill", { type: "skill", id: option.id, name: option.name });
  }

  function handleKeydown(event: KeyboardEvent): boolean {
    const pickerAction = composerPickerKeyAction({
      pickerOpen: pickerOpen.value,
      kind: props.query?.kind,
      optionCount: options.value.length,
      key: event.key,
    });
    if (!pickerAction) {
      return false;
    }
    event.preventDefault();
    if (pickerAction === "dismiss") {
      emit("dismiss");
    } else if (pickerAction === "move") {
      activeIndex.value =
        (activeIndex.value + (event.key === "ArrowDown" ? 1 : -1) + options.value.length) %
        options.value.length;
      void nextTick(() =>
        document
          .getElementById(`capability-${activeIndex.value}`)
          ?.scrollIntoView?.({ block: "nearest" }),
      );
    } else if (pickerAction === "select") {
      const option = options.value[activeIndex.value];
      if (option) {
        selectOption(option);
      }
    }
    return true;
  }

  defineExpose({
    pickerOpen,
    activeDescendant,
    handleKeydown,
  });
</script>

<style scoped>
  .capability-picker {
    position: absolute;
    z-index: 20;
    bottom: calc(100% + 10px);
    left: 0;
    width: 100%;
    min-width: min(260px, calc(100cqw - 64px));
    max-height: 320px;
    overflow-y: auto;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--popover));
    color: hsl(var(--popover-foreground));
    box-shadow: var(--shadow-md);
  }
  .capability-picker.member-picker {
    width: min(100%, 240px);
    min-width: 0;
  }
  #capability-options {
    padding-bottom: 4px;
  }
  #capability-options:empty {
    padding-bottom: 0;
  }
  .capability-picker-heading {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 4px 10px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .capability-picker-heading .icon-button {
    width: 24px;
    height: 24px;
  }
  .capability-picker-heading .icon-button svg {
    width: 14px;
    height: 14px;
  }
  .capability-picker-status {
    padding: 4px 10px 8px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .capability-picker-status:empty {
    display: none;
  }
  .capability-option {
    display: grid;
    grid-template-columns: minmax(180px, 40%) minmax(0, 1fr);
    align-items: center;
    column-gap: 12px;
    width: 100%;
    padding: 5px 10px;
    text-align: left;
  }
  .member-picker .capability-option {
    display: block;
    padding: 6px 10px;
  }
  .capability-option[aria-selected="true"] {
    background: hsl(var(--accent));
    color: hsl(var(--accent-foreground));
  }
  .capability-option[aria-selected="true"] :deep(.member-marker) {
    color: currentColor;
  }
  .capability-option[aria-selected="true"] .member-option-model {
    color: currentColor;
    opacity: 0.78;
  }
  .capability-option-label {
    display: flex;
    min-width: 0;
    align-items: baseline;
    font-size: var(--font-size-body);
    line-height: 1.4;
    white-space: nowrap;
  }
  .capability-option-label:only-child {
    grid-column: 1 / -1;
  }
  .member-option-label {
    display: flex;
    min-width: 0;
    align-items: center;
    gap: 6px;
    overflow: hidden;
    white-space: nowrap;
  }
  .capability-option-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: inherit;
  }
  .member-option-label .capability-option-name {
    flex: 0 0 auto;
    max-width: 55%;
  }
  .member-option-model {
    flex: 1 1 0;
    min-width: 0;
    margin-inline-start: auto;
    overflow: hidden;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    text-align: right;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .member-option-label :deep(.member-marker) {
    flex-shrink: 0;
  }
  .capability-option-description {
    display: block;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  @container conversation (max-width: 600px) {
    .capability-picker {
      max-height: min(320px, 50dvh);
    }
    .capability-picker:not(.member-picker) .capability-option {
      display: flex;
      flex-direction: column;
      align-items: stretch;
      gap: 1px;
    }
    .capability-picker:not(.member-picker) .capability-option-label {
      display: block;
      white-space: normal;
      overflow-wrap: anywhere;
    }
  }

  @media (hover: none), (pointer: coarse) {
    .capability-option {
      min-height: 40px;
      padding: 7px 10px;
    }
  }
</style>
