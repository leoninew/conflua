<template>
  <RoomSidebarSection
    :title="t('sidebar.members')"
    :action-label="readonly ? undefined : t('sidebar.addMember')"
    :aria-label="t('sidebar.roomMembers')"
    :busy="busy"
    @create="$emit('addMember')"
  >
    <template #actions>
      <button
        v-if="!readonly"
        type="button"
        class="icon-button"
        :disabled="busy"
        :aria-label="t('groups.create')"
        :title="t('groups.create')"
        @click="$emit('createGroup')"
      >
        <AppIcon name="folder-plus" />
      </button>
    </template>
    <div class="sidebar-list sidebar-member-list">
      <div
        v-if="humanMember"
        role="button"
        tabindex="0"
        class="sidebar-tree-item sidebar-human-node"
        :class="{ 'is-active': selectedMemberId === humanMember.id }"
        :aria-label="
          t('sidebar.filterMember', {
            name: displayMemberName(humanMember, humanMember.id),
          })
        "
        :aria-pressed="selectedMemberId === humanMember.id"
        @pointerdown="recordOpenMenuPointerDown($event, memberNodeKey(humanMember.id))"
        @contextmenu="handleHumanContextMenu($event, humanMember)"
        @click="selectHumanMember(humanMember)"
        @keydown.enter.self.prevent="selectHumanMember(humanMember)"
        @keydown.space.self.prevent="selectHumanMember(humanMember)"
      >
        <span class="sidebar-tree-row">
          <MemberIdentity :member="humanMember" />
          <span v-if="!readonly" class="sidebar-member-controls">
            <DropdownMenuRoot
              :modal="false"
              :open="openMenuKey === memberNodeKey(humanMember.id)"
              @update:open="setRowMenuOpen(memberNodeKey(humanMember.id), $event)"
            >
              <DropdownMenuTrigger as-child>
                <button
                  type="button"
                  class="sidebar-member-action-button sidebar-member-more-button"
                  :aria-label="
                    t('sidebar.manageMember', {
                      name: displayMemberName(humanMember, humanMember.id),
                    })
                  "
                  :title="
                    t('sidebar.manageMember', {
                      name: displayMemberName(humanMember, humanMember.id),
                    })
                  "
                  @click.stop
                >
                  <AppIcon name="more" />
                </button>
              </DropdownMenuTrigger>
              <DropdownMenuPortal>
                <DropdownMenuContent
                  class="room-switcher-menu"
                  :aria-label="
                    t('sidebar.manageMember', {
                      name: displayMemberName(humanMember, humanMember.id),
                    })
                  "
                  side="bottom"
                  align="end"
                  :side-offset="4"
                  :collision-padding="12"
                  @close-auto-focus="handleMenuCloseAutoFocus"
                >
                  <template
                    v-for="(entry, entryIndex) in humanMenuEntries"
                    :key="entry.kind === 'separator' ? `sep-${entryIndex}` : entry.key"
                  >
                    <DropdownMenuSeparator
                      v-if="entry.kind === 'separator'"
                      class="context-menu-separator"
                    />
                    <DropdownMenuItem
                      v-else
                      class="room-menu-action"
                      @select="runHumanMemberAction(entry.key, humanMember)"
                    >
                      <AppIcon :name="entry.icon" />{{ t(entry.labelKey) }}
                    </DropdownMenuItem>
                  </template>
                </DropdownMenuContent>
              </DropdownMenuPortal>
            </DropdownMenuRoot>
          </span>
        </span>
      </div>
      <TooltipProvider :delay-duration="200" :skip-delay-duration="0">
        <TreeRoot
          v-slot="{ flattenItems }"
          v-model:expanded="expandedKeys"
          :model-value="selectedTreeNode"
          :items="panelTree"
          :get-key="(node) => node.key"
          :get-children="getNodeChildren"
          selection-behavior="replace"
          class="sidebar-tree-root"
          :aria-label="t('sidebar.roomMembers')"
          @dragleave="handleTreeDragLeave"
        >
          <TreeItem
            v-for="item in flattenItems"
            :key="item._id"
            v-slot="{ isExpanded, handleToggle }"
            v-bind="item.bind"
            :draggable="!readonly && !busy && canDragPanelNode(item.value)"
            class="sidebar-tree-item"
            :class="{
              'is-active': item._id === selectedKey,
              'is-folder': item.value.kind !== 'member',
              'is-member': item.value.kind === 'member',
              'is-dragging': item._id === draggingKey,
              'is-drop-target': dropTarget?.key === item._id && dropTarget.placement === 'inside',
              'is-drop-before': dropTarget?.key === item._id && dropTarget.placement === 'before',
              'is-drop-after': dropTarget?.key === item._id && dropTarget.placement === 'after',
            }"
            :aria-label="treeItemAriaLabel(item.value)"
            @pointerdown="recordOpenMenuPointerDown($event, item._id)"
            @contextmenu="handleTreeItemContextMenu($event, item.value)"
            @select.prevent="selectTreeNode(item.value)"
            @toggle="handleTreeToggle"
            @dragstart="handleDragStart($event, item.value)"
            @dragover="handleDragOver($event, item.value)"
            @dragleave="handleDragLeave($event, item.value)"
            @drop="handleDrop($event, item.value)"
            @dragend="clearDragState"
          >
            <span
              v-for="(segment, colIndex) in treeGuidesByKey.get(item._id) ?? []"
              :key="colIndex"
              class="sidebar-tree-guide"
              :class="`is-${segment}`"
              aria-hidden="true"
            />
            <span class="sidebar-tree-row" :class="{ 'has-stem': isExpanded && item.hasChildren }">
              <template v-if="item.value.kind !== 'member'">
                <span class="member-identity">
                  <button
                    v-if="item.hasChildren"
                    type="button"
                    class="sidebar-tree-toggle"
                    tabindex="-1"
                    :aria-label="
                      t(isExpanded ? 'sidebar.collapseGroup' : 'sidebar.expandGroup', {
                        name: folderLabel(item.value),
                      })
                    "
                    :aria-expanded="isExpanded"
                    @click.stop="handleToggle"
                  >
                    <AppIcon :name="isExpanded ? 'folder-open' : 'folder'" class="member-marker" />
                  </button>
                  <AppIcon v-else name="folder" class="member-marker" />
                  <span class="member-name">{{ folderLabel(item.value) }}</span>
                </span>
                <span v-if="!readonly" class="sidebar-group-actions">
                  <button
                    type="button"
                    class="sidebar-member-action-button sidebar-group-add-button"
                    :disabled="busy"
                    :aria-label="t('sidebar.addMemberToGroup', { name: folderLabel(item.value) })"
                    :title="t('sidebar.addMember')"
                    @click.stop="addToFolder(item.value)"
                  >
                    <AppIcon name="plus" />
                  </button>
                  <DropdownMenuRoot
                    :modal="false"
                    :open="openMenuKey === item._id"
                    @update:open="setRowMenuOpen(item._id, $event)"
                  >
                    <DropdownMenuTrigger as-child>
                      <button
                        type="button"
                        class="sidebar-member-action-button sidebar-group-more-button"
                        :disabled="busy"
                        :aria-label="t('sidebar.manageGroup', { name: folderLabel(item.value) })"
                        :title="t('sidebar.manageGroup', { name: folderLabel(item.value) })"
                        @click.stop
                      >
                        <AppIcon name="more" />
                      </button>
                    </DropdownMenuTrigger>
                    <DropdownMenuPortal>
                      <DropdownMenuContent
                        class="room-switcher-menu"
                        :aria-label="t('sidebar.manageGroup', { name: folderLabel(item.value) })"
                        side="bottom"
                        align="end"
                        :side-offset="4"
                        :collision-padding="12"
                        @close-auto-focus="handleMenuCloseAutoFocus"
                      >
                        <template
                          v-for="(entry, entryIndex) in groupMenuEntries(item.value)"
                          :key="entry.kind === 'separator' ? `sep-${entryIndex}` : entry.key"
                        >
                          <DropdownMenuSeparator
                            v-if="entry.kind === 'separator'"
                            class="context-menu-separator"
                          />
                          <DropdownMenuItem
                            v-else
                            class="room-menu-action"
                            :class="{ 'room-menu-danger': entry.tone === 'destructive' }"
                            :disabled="entry.disabled"
                            @select="runGroupAction(entry.key, item.value)"
                          >
                            <AppSpinner v-if="entry.loading" />
                            <AppIcon v-else :name="entry.icon" />
                            <span>{{ t(entry.labelKey) }}</span>
                          </DropdownMenuItem>
                        </template>
                      </DropdownMenuContent>
                    </DropdownMenuPortal>
                  </DropdownMenuRoot>
                </span>
              </template>
              <template v-else>
                <span class="member-identity">
                  <AppIcon :name="memberView(item.value.member).markerIcon" class="member-marker" />
                  <TooltipRoot
                    v-slot="{ open }"
                    :disabled="Boolean(draggingKey || openMenuKey)"
                    disable-hoverable-content
                    ignore-non-keyboard-focus
                  >
                    <TooltipTrigger as-child>
                      <span class="member-name">
                        {{ memberView(item.value.member).displayName }}
                      </span>
                    </TooltipTrigger>
                    <MemberTreeTooltip
                      v-if="open && !draggingKey && !openMenuKey && snapshot"
                      :room-id="snapshot.room.id"
                      :channel-id="readonly ? undefined : channelId"
                      :readonly="readonly"
                      :member="item.value.member"
                      :runtime="memberView(item.value.member).runtime"
                      :session-name="memberView(item.value.member).sessionName"
                      :snapshot-model="memberView(item.value.member).snapshotModel"
                      :name-max-length="nameMaxLength"
                    />
                  </TooltipRoot>
                </span>
                <span
                  v-if="!readonly && item.value.member.kind === 'agent'"
                  class="sidebar-member-controls"
                >
                  <span
                    class="sidebar-item-meta sidebar-member-status"
                    :data-presence="memberView(item.value.member).status.presence"
                    :aria-busy="memberView(item.value.member).status.pending || undefined"
                    :title="memberView(item.value.member).statusTitle"
                  >
                    <AppSpinner
                      v-if="memberView(item.value.member).status.pending"
                      class="sidebar-member-status-spinner"
                    />
                    {{ memberView(item.value.member).statusLabel }}
                  </span>
                  <DropdownMenuRoot
                    :modal="false"
                    :open="openMenuKey === item._id"
                    @update:open="setRowMenuOpen(item._id, $event)"
                  >
                    <DropdownMenuTrigger as-child>
                      <button
                        type="button"
                        class="sidebar-member-action-button sidebar-member-more-button"
                        :aria-label="
                          t('sidebar.manageMember', {
                            name: memberView(item.value.member).displayName,
                          })
                        "
                        :title="
                          t('sidebar.manageMember', {
                            name: memberView(item.value.member).displayName,
                          })
                        "
                        @click.stop
                      >
                        <AppIcon name="more" />
                      </button>
                    </DropdownMenuTrigger>
                    <DropdownMenuPortal>
                      <DropdownMenuContent
                        class="room-switcher-menu"
                        :aria-label="
                          t('sidebar.manageMember', {
                            name: memberView(item.value.member).displayName,
                          })
                        "
                        side="bottom"
                        align="end"
                        :side-offset="4"
                        :collision-padding="12"
                        @close-auto-focus="handleMenuCloseAutoFocus"
                      >
                        <template
                          v-for="(entry, entryIndex) in memberView(item.value.member).menuEntries"
                          :key="entry.kind === 'separator' ? `sep-${entryIndex}` : entry.key"
                        >
                          <DropdownMenuSeparator
                            v-if="entry.kind === 'separator'"
                            class="context-menu-separator"
                          />
                          <DropdownMenuItem
                            v-else
                            class="room-menu-action"
                            :class="{ 'room-menu-danger': entry.tone === 'destructive' }"
                            :disabled="entry.disabled"
                            @select="runAgentMemberAction(entry.key, item.value.member)"
                          >
                            <AppSpinner v-if="entry.loading" />
                            <AppIcon v-else :name="entry.icon" />
                            <span>{{ t(entry.labelKey) }}</span>
                          </DropdownMenuItem>
                        </template>
                      </DropdownMenuContent>
                    </DropdownMenuPortal>
                  </DropdownMenuRoot>
                </span>
              </template>
            </span>
          </TreeItem>
        </TreeRoot>
      </TooltipProvider>
    </div>
  </RoomSidebarSection>
</template>

<script setup lang="ts">
  import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
    TooltipProvider,
    TooltipRoot,
    TooltipTrigger,
    TreeItem,
    TreeRoot,
    type TreeItemToggleEvent,
  } from "reka-ui";

  import AppIcon from "@/components/AppIcon.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import MemberIdentity from "@/domains/room/MemberIdentity.vue";
  import MemberTreeTooltip from "@/domains/room/MemberTreeTooltip.vue";
  import RoomSidebarSection from "@/domains/room/RoomSidebarSection.vue";
  import { useMemberDisplayName } from "@/domains/room/memberDisplayName";
  import { memberMarkerIcon, type MemberMarkerIcon } from "@/domains/room/memberSessionName";
  import {
    buildAgentMemberMenuActions,
    buildGroupMenuActions,
    buildHumanMemberMenuActions,
    buildSidebarContextMenuItems,
    resolveMemberStatusView,
    type GroupMenuActionKey,
    type GroupMenuEntry,
    type MemberMenuActionKey,
    type MemberMenuEntry,
    type MemberStatusView,
  } from "@/domains/room/memberSidebarAction";
  import { isExternalMember, isUnboundAgentMember } from "@/domains/room/memberStatusHint";
  import { formatCompactDateTime } from "@/utils/time";
  import {
    buildPanelTree,
    canDragPanelNode,
    canDropPanelNode,
    collectFolderMembers,
    collectPanelFolderKeys,
    computePanelTreeGuides,
    dropTargetGroupId,
    findPanelTreeNode,
    groupNodeKey,
    memberNodeKey,
    reorderPanelTreeOrder,
    type PanelDropPlacement,
    type PanelTreeNode,
  } from "@/domains/room/memberTree";
  import { isResumableMember } from "@/domains/room/useMemberResume";
  import { isClosableSessionMember } from "@/domains/room/useMemberSessionClose";
  import { onContextMenuOpen, openContextMenuFromEvent } from "@/services/contextMenu";
  import type { AgentRuntime, Member, MemberGroup, RoomSnapshot } from "@/services/roomApi";
  import { isAgentRuntime } from "@/services/runtimeRegistry";
  import { useToastsStore } from "@/stores/toasts";
  import { copyText } from "@/utils/clipboard";

  const { t } = useI18n();
  const toasts = useToastsStore();
  const displayMemberName = useMemberDisplayName();
  const props = defineProps<{
    readonly?: boolean;
    tapOpensMenu?: boolean;
    snapshot?: RoomSnapshot;
    roomId?: string;
    channelId?: string;
    members?: Member[];
    groups?: MemberGroup[];
    treeOrder?: string[];
    busy: boolean;
    selectedMemberId?: string;
    selectedGroupId?: string | null;
    interruptingMemberIds: string[];
    resumingMemberIds: string[];
    closingSessionMemberIds?: string[];
    batchResuming?: boolean;
    batchClosingSessions?: boolean;
    nameMaxLength?: number;
  }>();
  const emit = defineEmits<{
    addMember: [];
    createGroup: [];
    selectGroup: [group: MemberGroup | null];
    addMemberToGroup: [group: MemberGroup | null];
    select: [memberId: string];
    messageMember: [member: Member];
    filterMemberMessages: [member: Member];
    messageGroup: [group: MemberGroup];
    reorder: [treeOrder: string[]];
    moveMemberGroup: [memberId: string, groupId: string | null];
    moveGroup: [groupId: string, parentGroupId: string | null];
    interrupt: [member: Member];
    resume: [member: Member];
    closeSession: [member: Member];
    closeMemberSessions: [members: Member[]];
    resumeMembers: [members: Member[]];
    openActivity: [member: Member];
    viewMemberDetails: [member: Member];
    viewGroupDetails: [group: MemberGroup | null];
    toggleHostingMode: [member: Member];
    editMember: [member: Member];
    deleteMember: [member: Member];
    editGroup: [group: MemberGroup];
    deleteGroup: [group: MemberGroup];
  }>();

  const humanMember = computed(() =>
    props.snapshot?.members.find((member) => member.kind === "human" && !member.deletedAt),
  );
  const activeMembers = computed(
    () =>
      props.members ??
      props.snapshot?.members.filter((member) => member.kind === "agent" && !member.deletedAt) ??
      [],
  );
  const activeGroups = computed(() => props.groups ?? props.snapshot?.groups ?? []);
  const panelTree = computed(() =>
    buildPanelTree(activeGroups.value, activeMembers.value, props.treeOrder ?? []),
  );

  const knownFolderKeys = new Set<string>();
  const expandedKeys = ref<string[]>([]);

  function resetFolderExpansion(): void {
    const folderKeys = collectPanelFolderKeys(panelTree.value);
    knownFolderKeys.clear();
    for (const key of folderKeys) {
      knownFolderKeys.add(key);
    }
    expandedKeys.value = [...folderKeys];
  }

  watch(
    () => collectPanelFolderKeys(panelTree.value),
    (folderKeys) => {
      const folderSet = new Set(folderKeys);
      const next = expandedKeys.value.filter((key) => folderSet.has(key));
      for (const key of folderKeys) {
        if (!knownFolderKeys.has(key)) {
          knownFolderKeys.add(key);
          next.push(key);
        }
      }
      expandedKeys.value = next;
    },
    { immediate: true },
  );

  const treeGuidesByKey = computed(() =>
    computePanelTreeGuides(panelTree.value, expandedKeys.value),
  );

  const selectedKey = computed(() => {
    if (props.selectedMemberId !== undefined) {
      return memberNodeKey(props.selectedMemberId);
    }
    if (props.selectedGroupId === null) {
      return "root";
    }
    if (props.selectedGroupId !== undefined) {
      return groupNodeKey(props.selectedGroupId);
    }
    return undefined;
  });

  const selectedTreeNode = computed(() =>
    selectedKey.value ? findPanelTreeNode(panelTree.value, selectedKey.value) : undefined,
  );

  function getNodeChildren(node: PanelTreeNode): PanelTreeNode[] | undefined {
    if (node.kind === "member" || !node.children.length) {
      return undefined;
    }
    return node.children;
  }

  function folderLabel(node: Extract<PanelTreeNode, { kind: "root" | "group" }>): string {
    return node.kind === "root" ? t("sidebar.allMembers") : node.group.name;
  }

  function treeItemAriaLabel(node: PanelTreeNode): string {
    if (node.kind === "member") {
      return t("sidebar.filterMember", { name: displayMemberName(node.member, node.member.id) });
    }
    return t("sidebar.filterGroup", { name: folderLabel(node) });
  }

  const openMenuKey = ref<string | null>(null);
  let closedOnPointerDownKey: string | null = null;
  let skipMenuCloseAutoFocus = false;

  function recordOpenMenuPointerDown(event: PointerEvent, key: string): void {
    const target = event.target instanceof Element ? event.target : null;
    if (target?.closest(".sidebar-member-more-button, .sidebar-group-more-button")) {
      closedOnPointerDownKey = null;
      return;
    }
    closedOnPointerDownKey = openMenuKey.value === key ? key : null;
  }

  function setRowMenuOpen(key: string, open: boolean): void {
    if (open) {
      skipMenuCloseAutoFocus = false;
      openMenuKey.value = key;
      return;
    }
    if (openMenuKey.value === key) {
      openMenuKey.value = null;
    }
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

  function handleViewGroupDetails(group: MemberGroup | null): void {
    skipMenuCloseAutoFocus = true;
    emit("viewGroupDetails", group);
  }

  function handleMessageGroup(group: MemberGroup): void {
    skipMenuCloseAutoFocus = true;
    emit("messageGroup", group);
  }

  function toggleRowMenu(key: string): void {
    if (closedOnPointerDownKey === key) {
      closedOnPointerDownKey = null;
      openMenuKey.value = null;
      return;
    }
    closedOnPointerDownKey = null;
    openMenuKey.value = openMenuKey.value === key ? null : key;
  }

  function selectHumanMember(member: Member): void {
    const key = memberNodeKey(member.id);
    if (props.tapOpensMenu && !props.readonly) {
      toggleRowMenu(key);
      return;
    }
    openMenuKey.value = null;
    closedOnPointerDownKey = null;
    if (props.tapOpensMenu) {
      emit("viewMemberDetails", member);
      return;
    }
    emit("select", member.id);
  }

  function selectTreeNode(node: PanelTreeNode): void {
    if (node.kind === "member" && node.member.kind === "agent") {
      if (props.tapOpensMenu && !props.readonly) {
        toggleRowMenu(node.key);
        return;
      }
      openMenuKey.value = null;
      closedOnPointerDownKey = null;
      if (props.tapOpensMenu) {
        emit("viewMemberDetails", node.member);
        return;
      }
      emit("select", node.member.id);
      return;
    }
    if (node.kind === "root" || node.kind === "group") {
      const targetGroup = node.kind === "root" ? null : node.group;
      if (props.tapOpensMenu && !props.readonly) {
        toggleRowMenu(node.key);
        return;
      }
      openMenuKey.value = null;
      closedOnPointerDownKey = null;
      if (props.tapOpensMenu) {
        emit("viewGroupDetails", targetGroup);
        return;
      }
      emit("selectGroup", targetGroup);
      return;
    }
    emit("select", node.member.id);
  }

  const humanMenuEntries = computed(() => buildHumanMemberMenuActions());

  async function handleCopySessionId(member: Member): Promise<void> {
    const sessionId = member.sessionId?.trim();
    if (!sessionId) {
      return;
    }
    skipMenuCloseAutoFocus = true;
    try {
      await copyText(sessionId);
      toasts.success({ key: "sidebar.sessionIdCopied" });
    } catch {
      toasts.error({ key: "notice.codexIdCopyFailed" });
    }
  }

  function runHumanMemberAction(key: MemberMenuActionKey, member: Member): void {
    if (key === "viewDetails") {
      handleViewMemberDetails(member);
      return;
    }
    if (key === "filterMessages") {
      handleFilterMemberMessages(member);
    }
  }

  function runAgentMemberAction(key: MemberMenuActionKey, member: Member): void {
    switch (key) {
      case "viewDetails":
        handleViewMemberDetails(member);
        return;
      case "sendMessage":
        handleMessageMember(member);
        return;
      case "filterMessages":
        handleFilterMemberMessages(member);
        return;
      case "copySessionId":
        void handleCopySessionId(member);
        return;
      case "activity":
        emit("openActivity", member);
        return;
      case "interrupt":
        emit("interrupt", member);
        return;
      case "toggleHostingMode":
        emit("toggleHostingMode", member);
        return;
      case "edit":
        emit("editMember", member);
        return;
      case "resume":
        emit("resume", member);
        return;
      case "closeSession":
        emit("closeSession", member);
        return;
      case "delete":
        emit("deleteMember", member);
        return;
    }
  }

  function memberStatus(member: Member): MemberStatusView {
    const view = resolveMemberStatusView(
      member,
      props.resumingMemberIds,
      props.interruptingMemberIds,
      props.closingSessionMemberIds,
    );
    if (!view.pending && isUnboundAgentMember(member)) {
      return { ...view, labelKey: "sidebar.unbound" };
    }
    return view;
  }

  function memberStatusTitle(member: Member): string | undefined {
    if (!isExternalMember(member)) {
      return undefined;
    }
    return member.lastExternalSeenAt
      ? t("member.externalLastSeen", { time: formatCompactDateTime(member.lastExternalSeenAt) })
      : t("member.externalLastSeenNever");
  }

  function agentMenuEntries(member: Member): MemberMenuEntry[] {
    return buildAgentMemberMenuActions(member, {
      readonly: props.readonly,
      busy: props.busy,
      resumingMemberIds: props.resumingMemberIds,
      interruptingMemberIds: props.interruptingMemberIds,
      closingSessionMemberIds: props.closingSessionMemberIds,
    });
  }

  type ComputedMemberRowView = {
    displayName: string;
    runtime: AgentRuntime | undefined;
    sessionName: string | undefined;
    snapshotModel: string | undefined;
    markerIcon: MemberMarkerIcon;
    status: MemberStatusView;
    statusLabel: string;
    statusTitle: string | undefined;
    menuEntries: MemberMenuEntry[];
  };

  const sessionsById = computed(
    () => new Map((props.snapshot?.sessions ?? []).map((session) => [session.id, session])),
  );

  function buildMemberRowView(member: Member): ComputedMemberRowView {
    const session = member.sessionId ? sessionsById.value.get(member.sessionId) : undefined;
    const runtime: AgentRuntime | undefined = isAgentRuntime(session?.runtime)
      ? session.runtime
      : isAgentRuntime(member.activitySource)
        ? member.activitySource
        : undefined;
    const status = memberStatus(member);
    return {
      displayName: displayMemberName(member, member.id),
      runtime,
      sessionName: session?.name,
      snapshotModel: session?.model?.trim() || undefined,
      markerIcon: memberMarkerIcon(member, runtime),
      status,
      statusLabel: t(status.labelKey),
      statusTitle: memberStatusTitle(member),
      menuEntries: agentMenuEntries(member),
    };
  }

  const memberViewById = computed(() => {
    const map = new Map<string, ComputedMemberRowView>();
    for (const member of activeMembers.value) {
      map.set(member.id, buildMemberRowView(member));
    }
    return map;
  });

  function memberView(member: Member): ComputedMemberRowView {
    return memberViewById.value.get(member.id) ?? buildMemberRowView(member);
  }

  function addToFolder(node: Extract<PanelTreeNode, { kind: "root" | "group" }>): void {
    emit("addMemberToGroup", node.kind === "root" ? null : node.group);
  }

  function folderClosableSessionMembers(
    node: Extract<PanelTreeNode, { kind: "root" | "group" }>,
  ): Member[] {
    return collectFolderMembers(node).filter(isClosableSessionMember);
  }

  function closeFolderSessions(node: Extract<PanelTreeNode, { kind: "root" | "group" }>): void {
    const members = folderClosableSessionMembers(node);
    if (!members.length) {
      return;
    }
    emit("closeMemberSessions", members);
  }

  function folderResumableMembers(
    node: Extract<PanelTreeNode, { kind: "root" | "group" }>,
  ): Member[] {
    return collectFolderMembers(node).filter(isResumableMember);
  }

  function resumeFolder(node: Extract<PanelTreeNode, { kind: "root" | "group" }>): void {
    const members = folderResumableMembers(node);
    if (!members.length) {
      return;
    }
    emit("resumeMembers", members);
  }

  function groupMenuEntries(
    node: Extract<PanelTreeNode, { kind: "root" | "group" }>,
  ): GroupMenuEntry[] {
    return buildGroupMenuActions({
      kind: node.kind,
      readonly: props.readonly,
      busy: props.busy,
      batchClosingSessions: props.batchClosingSessions,
      batchResuming: props.batchResuming,
      closableCount: folderClosableSessionMembers(node).length,
      resumableCount: folderResumableMembers(node).length,
    });
  }

  function runGroupAction(
    key: GroupMenuActionKey,
    node: Extract<PanelTreeNode, { kind: "root" | "group" }>,
  ): void {
    switch (key) {
      case "viewDetails":
        handleViewGroupDetails(node.kind === "root" ? null : node.group);
        return;
      case "sendMessage":
        if (node.kind === "group") {
          handleMessageGroup(node.group);
        }
        return;
      case "addMember":
        addToFolder(node);
        return;
      case "closeSessions":
        closeFolderSessions(node);
        return;
      case "resumeMembers":
        resumeFolder(node);
        return;
      case "editGroup":
        if (node.kind === "group") {
          emit("editGroup", node.group);
        }
        return;
      case "deleteGroup":
        if (node.kind === "group") {
          emit("deleteGroup", node.group);
        }
        return;
    }
  }

  function handleHumanContextMenu(event: MouseEvent, member: Member): void {
    openContextMenuFromEvent(event, {
      ariaLabel: t("sidebar.manageMember", { name: displayMemberName(member, member.id) }),
      items: buildSidebarContextMenuItems(humanMenuEntries.value, t, (key) =>
        runHumanMemberAction(key, member),
      ),
    });
  }

  function handleTreeItemContextMenu(event: MouseEvent, node: PanelTreeNode): void {
    if (node.kind === "member") {
      const entries =
        node.member.kind === "human" ? humanMenuEntries.value : memberView(node.member).menuEntries;
      openContextMenuFromEvent(event, {
        ariaLabel: t("sidebar.manageMember", {
          name: displayMemberName(node.member, node.member.id),
        }),
        items: buildSidebarContextMenuItems(entries, t, (key) =>
          node.member.kind === "human"
            ? runHumanMemberAction(key, node.member)
            : runAgentMemberAction(key, node.member),
        ),
      });
      return;
    }
    const entries = groupMenuEntries(node);
    openContextMenuFromEvent(event, {
      ariaLabel: t("sidebar.manageGroup", { name: folderLabel(node) }),
      items: buildSidebarContextMenuItems(entries, t, (key) => runGroupAction(key, node)),
    });
  }

  let stopContextMenuOpen: (() => void) | undefined;

  onMounted(() => {
    stopContextMenuOpen = onContextMenuOpen(() => {
      openMenuKey.value = null;
      closedOnPointerDownKey = null;
    });
  });

  onBeforeUnmount(() => {
    stopContextMenuOpen?.();
    stopContextMenuOpen = undefined;
  });

  function handleTreeToggle(event: TreeItemToggleEvent<PanelTreeNode>): void {
    if (
      !(event.detail.originalEvent instanceof KeyboardEvent) &&
      event.detail.isExpanded &&
      !event.detail.isSelected
    ) {
      event.preventDefault();
    }
  }

  const draggingKey = ref<string>();
  const dropTarget = ref<{ key: string; placement: PanelDropPlacement }>();
  const draggingNode = computed(() =>
    draggingKey.value ? findPanelTreeNode(panelTree.value, draggingKey.value) : undefined,
  );

  watch(
    () => props.busy || props.readonly,
    (busy) => {
      if (busy) {
        clearDragState();
      }
    },
  );

  function clearDragState(): void {
    draggingKey.value = undefined;
    dropTarget.value = undefined;
  }

  watch(
    () => [props.roomId, props.channelId] as const,
    ([nextRoomId, nextChannelId], [prevRoomId, prevChannelId]) => {
      if (nextRoomId === prevRoomId && nextChannelId === prevChannelId) {
        return;
      }
      openMenuKey.value = null;
      closedOnPointerDownKey = null;
      skipMenuCloseAutoFocus = false;
      clearDragState();
      resetFolderExpansion();
    },
  );

  function handleDragStart(event: DragEvent, node: PanelTreeNode): void {
    if (props.readonly || props.busy || !canDragPanelNode(node)) {
      event.preventDefault();
      return;
    }
    openMenuKey.value = null;
    closedOnPointerDownKey = null;
    draggingKey.value = node.key;
    dropTarget.value = undefined;
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = "move";
      event.dataTransfer.setData("text/plain", node.key);
    }
  }

  function resolveDraggingNode(event: DragEvent): PanelTreeNode | undefined {
    if (draggingNode.value) {
      return draggingNode.value;
    }
    const transferredKey = event.dataTransfer?.getData("text/plain");
    return transferredKey ? findPanelTreeNode(panelTree.value, transferredKey) : undefined;
  }

  function resolveDropPlacement(event: DragEvent, targetNode: PanelTreeNode): PanelDropPlacement {
    if (targetNode.kind === "root") {
      return "inside";
    }
    const element = event.currentTarget as HTMLElement | null;
    if (!element) {
      return targetNode.kind === "group" ? "inside" : "after";
    }
    const rect = element.getBoundingClientRect();
    if (rect.height <= 0) {
      return targetNode.kind === "group" ? "inside" : "after";
    }
    const ratio = (event.clientY - rect.top) / rect.height;
    if (targetNode.kind === "member") {
      return ratio < 0.5 ? "before" : "after";
    }
    if (ratio < 0.25) {
      return "before";
    }
    if (ratio > 0.75) {
      return "after";
    }
    return "inside";
  }

  function handleDragOver(event: DragEvent, targetNode: PanelTreeNode): void {
    if (props.readonly || props.busy) {
      return;
    }
    const sourceNode = resolveDraggingNode(event);
    const placement = resolveDropPlacement(event, targetNode);
    if (!canDropPanelNode(activeGroups.value, sourceNode, targetNode, placement, panelTree.value)) {
      if (dropTarget.value?.key === targetNode.key) {
        dropTarget.value = undefined;
      }
      return;
    }
    event.preventDefault();
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = "move";
    }
    dropTarget.value = { key: targetNode.key, placement };
  }

  function handleDragLeave(event: DragEvent, targetNode: PanelTreeNode): void {
    if (dropTarget.value?.key !== targetNode.key) {
      return;
    }
    const current = event.currentTarget as HTMLElement | null;
    const related = event.relatedTarget as Node | null;
    if (current && related && current.contains(related)) {
      return;
    }
    dropTarget.value = undefined;
  }

  function handleTreeDragLeave(event: DragEvent): void {
    const current = event.currentTarget as HTMLElement | null;
    const related = event.relatedTarget as Node | null;
    if (current && related && current.contains(related)) {
      return;
    }
    dropTarget.value = undefined;
  }

  function handleDrop(event: DragEvent, targetNode: PanelTreeNode): void {
    const sourceNode = resolveDraggingNode(event);
    const placement =
      dropTarget.value?.key === targetNode.key
        ? dropTarget.value.placement
        : resolveDropPlacement(event, targetNode);
    clearDragState();
    if (
      props.readonly ||
      props.busy ||
      !sourceNode ||
      sourceNode.kind === "root" ||
      !canDropPanelNode(activeGroups.value, sourceNode, targetNode, placement, panelTree.value)
    ) {
      return;
    }
    event.preventDefault();
    const targetGroupId = dropTargetGroupId(activeGroups.value, targetNode, placement);
    const groupIds = new Set(activeGroups.value.map(({ id }) => id));
    const rawSourceGroupId =
      sourceNode.kind === "member" ? sourceNode.member.groupId : sourceNode.group.parentGroupId;
    const sourceGroupId =
      rawSourceGroupId && groupIds.has(rawSourceGroupId) ? rawSourceGroupId : null;
    const nextTreeOrder = reorderPanelTreeOrder(
      activeGroups.value,
      activeMembers.value,
      props.treeOrder ?? [],
      sourceNode.key,
      targetNode.key,
      placement,
    );
    if (nextTreeOrder) {
      emit("reorder", nextTreeOrder);
    }
    if (placement === "inside" && !expandedKeys.value.includes(targetNode.key)) {
      expandedKeys.value = [...expandedKeys.value, targetNode.key];
    }
    if (sourceGroupId === targetGroupId) {
      return;
    }
    if (sourceNode.kind === "member") {
      emit("moveMemberGroup", sourceNode.member.id, targetGroupId);
      return;
    }
    if (sourceNode.kind === "group") {
      emit("moveGroup", sourceNode.group.id, targetGroupId);
    }
  }
</script>
