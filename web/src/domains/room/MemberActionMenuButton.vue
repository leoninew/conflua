<template>
  <DropdownMenuRoot
    v-if="interactiveMember && menuMounted"
    :modal="false"
    :open="menuOpen"
    @update:open="handleOpenChange"
  >
    <DropdownMenuTrigger as-child>
      <button
        type="button"
        class="message-heading-action"
        :data-member-action-id="interactiveMember?.id"
        :aria-label="
          t('sidebar.manageMember', {
            name: displayMemberName(interactiveMember, interactiveMember.id),
          })
        "
        v-bind="$attrs"
        @click.stop
      >
        <MemberIdentity
          :member="interactiveMember"
          :session-name="sessionName"
          :runtime="runtime"
          :appearance="appearance"
          :show-session-tooltip="!menuOpen"
          :show-external-badge="showExternalBadge"
          tabindex="-1"
        />
      </button>
    </DropdownMenuTrigger>
    <DropdownMenuPortal>
      <DropdownMenuContent
        class="room-switcher-menu"
        :aria-label="
          t('sidebar.manageMember', {
            name: displayMemberName(interactiveMember, interactiveMember.id),
          })
        "
        side="bottom"
        align="start"
        :side-offset="4"
        :collision-padding="12"
        @close-auto-focus="handleMenuCloseAutoFocus"
      >
        <DropdownMenuItem
          v-if="!directMode"
          class="room-menu-action"
          @select="handleViewMemberDetails(interactiveMember)"
        >
          <AppIcon name="info" />{{ t("timeline.view") }}
        </DropdownMenuItem>
        <DropdownMenuItem
          v-if="!directMode"
          class="room-menu-action"
          @select="handleMessageMember(interactiveMember)"
        >
          <AppIcon name="chat" />{{ t("sidebar.sendMessage") }}
        </DropdownMenuItem>
        <DropdownMenuItem
          v-for="action in primaryRowActions"
          :key="action.key"
          class="room-menu-action"
          :class="{ 'room-menu-danger': action.tone === 'destructive' }"
          :disabled="action.disabled"
          @select="action.onClick"
        >
          <AppSpinner v-if="action.loading" />
          <AppIcon v-else :name="action.icon" />
          <span>{{ action.label }}</span>
        </DropdownMenuItem>
        <DropdownMenuItem
          v-if="showFilterMessages"
          class="room-menu-action"
          @select="handleFilterMemberMessages(interactiveMember)"
        >
          <AppIcon name="search" />{{ t("sidebar.filterMessages") }}
        </DropdownMenuItem>
        <template v-if="!directMode">
          <DropdownMenuItem
            v-for="action in secondaryRowActions"
            :key="action.key"
            class="room-menu-action"
            :class="{ 'room-menu-danger': action.tone === 'destructive' }"
            :disabled="action.disabled"
            @select="action.onClick"
          >
            <AppSpinner v-if="action.loading" />
            <AppIcon v-else :name="action.icon" />
            <span>{{ action.label }}</span>
          </DropdownMenuItem>
        </template>
      </DropdownMenuContent>
    </DropdownMenuPortal>
  </DropdownMenuRoot>
  <button
    v-else-if="interactiveMember"
    type="button"
    class="message-heading-action"
    :data-member-action-id="interactiveMember?.id"
    aria-haspopup="menu"
    aria-expanded="false"
    :aria-label="
      t('sidebar.manageMember', {
        name: displayMemberName(interactiveMember, interactiveMember.id),
      })
    "
    v-bind="$attrs"
    @click.stop="openLazyMenu"
    @keydown.enter.stop.prevent="openLazyMenu"
    @keydown.space.stop.prevent="openLazyMenu"
    @keydown.arrow-down.stop.prevent="openLazyMenu"
  >
    <MemberIdentity
      :member="interactiveMember"
      :session-name="sessionName"
      :runtime="runtime"
      :appearance="appearance"
      :show-session-tooltip="true"
      :show-external-badge="showExternalBadge"
      tabindex="-1"
    />
  </button>
  <button
    v-else
    type="button"
    class="message-heading-action"
    :aria-label="t('sidebar.manageMember', { name: displayMemberName(member, member.id) })"
    disabled
    v-bind="$attrs"
  >
    <MemberIdentity
      :member="member"
      :session-name="sessionName"
      :runtime="runtime"
      :appearance="appearance"
      :show-external-badge="showExternalBadge"
      tabindex="-1"
    />
  </button>
</template>

<script setup lang="ts">
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import MemberIdentity from "@/domains/room/MemberIdentity.vue";
  import { useMemberDisplayName } from "@/domains/room/memberDisplayName";
  import {
    buildMemberRowActions,
    type MemberRowActionKey,
  } from "@/domains/room/memberSidebarAction";
  import { onContextMenuOpen } from "@/services/contextMenu";
  import { canOpenMemberActivity } from "@/services/memberTerminal";
  import type { AgentRuntime, Member } from "@/services/roomApi";

  defineOptions({ inheritAttrs: false });

  const props = withDefaults(
    defineProps<{
      member: Pick<Member, "id" | "name"> &
        Partial<Pick<Member, "kind" | "deletedAt" | "hostingMode" | "lastExternalSeenAt">>;
      actionMember?: Member;
      sessionName?: string;
      runtime?: AgentRuntime;
      appearance?: "default" | "author" | "text";
      showExternalBadge?: boolean;
      readonly?: boolean;
      directMode?: boolean;
      showFilterMessages?: boolean;
      busy?: boolean;
      interruptingMemberIds?: readonly string[];
      resumingMemberIds?: readonly string[];
      closingSessionMemberIds?: readonly string[];
    }>(),
    {
      actionMember: undefined,
      sessionName: undefined,
      runtime: undefined,
      appearance: "default",
      showExternalBadge: true,
      readonly: false,
      directMode: false,
      showFilterMessages: true,
      busy: false,
      interruptingMemberIds: () => [],
      resumingMemberIds: () => [],
      closingSessionMemberIds: () => [],
    },
  );

  const emit = defineEmits<{
    messageMember: [member: Member];
    filterMemberMessages: [member: Member];
    viewMemberDetails: [member: Member];
    openActivity: [member: Member];
    interruptMember: [member: Member];
    resumeMember: [member: Member];
    toggleHostingMode: [member: Member];
    editMember: [member: Member];
    closeMemberSession: [member: Member];
    deleteMember: [member: Member];
  }>();

  const { t } = useI18n();
  const displayMemberName = useMemberDisplayName();
  const menuMounted = ref(false);
  const menuOpen = ref(false);
  let skipMenuCloseAutoFocus = false;

  const interactiveMember = computed(() => {
    const candidate = props.actionMember;
    if (props.readonly || !candidate || candidate.kind !== "agent" || candidate.deletedAt) {
      return undefined;
    }
    if (props.directMode && !props.showFilterMessages && !canOpenMemberActivity(candidate)) {
      return undefined;
    }
    return candidate;
  });

  watch(interactiveMember, (member) => {
    if (!member) {
      menuOpen.value = false;
      menuMounted.value = false;
    }
  });

  function openLazyMenu(): void {
    if (!interactiveMember.value) {
      return;
    }
    skipMenuCloseAutoFocus = false;
    menuMounted.value = true;
    menuOpen.value = true;
  }

  function handleOpenChange(open: boolean): void {
    if (open) {
      skipMenuCloseAutoFocus = false;
    }
    menuOpen.value = open;
  }

  function handleMenuCloseAutoFocus(event: Event): void {
    if (!skipMenuCloseAutoFocus) {
      return;
    }
    skipMenuCloseAutoFocus = false;
    event.preventDefault();
  }

  function handleMessageMember(member: Member): void {
    skipMenuCloseAutoFocus = true;
    emit("messageMember", member);
  }

  function handleFilterMemberMessages(member: Member): void {
    skipMenuCloseAutoFocus = true;
    emit("filterMemberMessages", member);
  }

  function handleViewMemberDetails(member: Member): void {
    skipMenuCloseAutoFocus = true;
    emit("viewMemberDetails", member);
  }

  function triggerRowAction(key: MemberRowActionKey, member: Member): void {
    switch (key) {
      case "activity":
        emit("openActivity", member);
        return;
      case "interrupt":
        emit("interruptMember", member);
        return;
      case "toggleHostingMode":
        emit("toggleHostingMode", member);
        return;
      case "edit":
        emit("editMember", member);
        return;
      case "resume":
        emit("resumeMember", member);
        return;
      case "closeSession":
        emit("closeMemberSession", member);
        return;
      case "delete":
        emit("deleteMember", member);
    }
  }

  const rowActions = computed(() => {
    const target = interactiveMember.value;
    if (!target || !menuMounted.value) {
      return [];
    }
    return buildMemberRowActions(target, {
      busy: props.busy,
      resumingMemberIds: props.resumingMemberIds,
      interruptingMemberIds: props.interruptingMemberIds,
      closingSessionMemberIds: props.closingSessionMemberIds,
    }).map((action) => ({
      key: action.key,
      icon: action.icon,
      tone: action.tone,
      label: t(action.labelKey),
      disabled: action.disabled,
      loading: action.loading,
      onClick: () => triggerRowAction(action.key, target),
    }));
  });
  const primaryRowActions = computed(() =>
    rowActions.value.filter((action) => action.key === "activity"),
  );
  const secondaryRowActions = computed(() =>
    rowActions.value.filter((action) => action.key !== "activity"),
  );

  let stopContextMenuOpen: (() => void) | undefined;

  onMounted(() => {
    stopContextMenuOpen = onContextMenuOpen(() => {
      menuOpen.value = false;
    });
  });

  onBeforeUnmount(() => {
    stopContextMenuOpen?.();
    stopContextMenuOpen = undefined;
  });

  defineExpose({ openLazyMenu, menuMounted, menuOpen });
</script>
