<template>
  <RoomSidebarSection
    :title="t('sidebar.members')"
    :action-label="t('sidebar.addMember')"
    :aria-label="t('sidebar.roomMembers')"
    :busy="busy"
    @create="$emit('addMember')"
  >
    <template #actions>
      <button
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
      <button
        v-if="humanMember"
        type="button"
        class="sidebar-tree-item sidebar-human-node"
        :class="{ 'is-active': selectedMemberId === humanMember.id }"
        :aria-label="
          t('sidebar.filterMember', {
            name: t('member.you'),
          })
        "
        :aria-pressed="selectedMemberId === humanMember.id"
        @click="$emit('select', humanMember.id)"
      >
        <span class="sidebar-tree-row">
          <MemberIdentity :member="humanMember" />
        </span>
      </button>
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
          :draggable="!busy && canDragPanelNode(item.value)"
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
              <button
                type="button"
                class="sidebar-member-action-button sidebar-group-add-button"
                :disabled="busy"
                :aria-label="t('sidebar.addMemberToGroup', { name: folderLabel(item.value) })"
                :title="t('sidebar.addMemberToGroup', { name: folderLabel(item.value) })"
                @click.stop="addToFolder(item.value)"
              >
                <AppIcon name="plus" />
              </button>
            </template>
            <template v-else>
              <span class="sidebar-member-identity">
                <MemberIdentity
                  :member="item.value.member"
                  :session-name="
                    memberSessionName(item.value.member, snapshot.members, snapshot.sessions)
                  "
                  :runtime="
                    memberSessionRuntime(item.value.member, snapshot.members, snapshot.sessions)
                  "
                />
                <span
                  v-if="memberModels.has(item.value.member.id)"
                  class="sidebar-member-model"
                  :title="memberModels.get(item.value.member.id)"
                >
                  {{ memberModels.get(item.value.member.id) }}
                </span>
              </span>
              <span v-if="item.value.member.kind === 'agent'" class="sidebar-member-controls">
                <span
                  class="sidebar-item-meta sidebar-member-status"
                  :data-presence="item.value.member.presence"
                >
                  {{ t(`sidebar.${item.value.member.presence}`) }}
                </span>
                <span v-if="memberSidebarAction(item.value.member)" class="sidebar-member-actions">
                  <button
                    v-if="memberSidebarAction(item.value.member) === 'interrupt'"
                    type="button"
                    class="sidebar-member-action-button"
                    :disabled="busy || interruptingMemberIds.includes(item.value.member.id)"
                    :aria-label="t('sidebar.interruptMember', { name: item.value.member.name })"
                    :title="t('sidebar.interruptMember', { name: item.value.member.name })"
                    @click.stop="$emit('interrupt', item.value.member)"
                  >
                    {{ t("sidebar.interrupt") }}
                  </button>
                  <template v-else>
                    <button
                      v-if="memberSidebarAction(item.value.member) === 'edit-delete'"
                      type="button"
                      class="sidebar-member-action-button sidebar-member-edit-button"
                      :disabled="busy"
                      :aria-label="t('details.editMember', { name: item.value.member.name })"
                      :title="t('details.editMember', { name: item.value.member.name })"
                      @click.stop="$emit('editMember', item.value.member)"
                    >
                      {{ t("common.edit") }}
                    </button>
                    <button
                      v-else-if="memberSidebarAction(item.value.member) === 'resume-delete'"
                      type="button"
                      class="sidebar-member-action-button sidebar-member-resume-button"
                      :disabled="busy || resumingMemberIds.includes(item.value.member.id)"
                      :aria-label="t('sidebar.resumeMember', { name: item.value.member.name })"
                      :title="t('sidebar.resumeMember', { name: item.value.member.name })"
                      @click.stop="$emit('resume', item.value.member)"
                    >
                      {{ t("sidebar.resume") }}
                    </button>
                    <button
                      type="button"
                      class="sidebar-member-action-button"
                      :disabled="busy"
                      :aria-label="t('details.deleteMember', { name: item.value.member.name })"
                      :title="t('details.deleteMember', { name: item.value.member.name })"
                      @click.stop="$emit('deleteMember', item.value.member)"
                    >
                      {{ t("common.delete") }}
                    </button>
                  </template>
                </span>
              </span>
            </template>
          </span>
        </TreeItem>
      </TreeRoot>
    </div>
  </RoomSidebarSection>
</template>

<script setup lang="ts">
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { TreeItem, TreeRoot, type TreeItemToggleEvent } from "reka-ui";

  import AppIcon from "@/components/AppIcon.vue";
  import MemberIdentity from "@/domains/room/MemberIdentity.vue";
  import RoomSidebarSection from "@/domains/room/RoomSidebarSection.vue";
  import {
    memberSessionModel,
    memberSessionName,
    memberSessionRuntime,
  } from "@/domains/room/memberSessionName";
  import { memberSidebarAction } from "@/domains/room/memberSidebarAction";
  import {
    buildPanelTree,
    canDragPanelNode,
    canDropPanelNode,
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
  import type { Member, MemberGroup, RoomSnapshot } from "@/services/roomApi";

  const { t } = useI18n();
  const props = defineProps<{
    snapshot: RoomSnapshot;
    members?: Member[];
    groups?: MemberGroup[];
    treeOrder?: string[];
    busy: boolean;
    selectedMemberId?: string;
    selectedGroupId?: string | null;
    interruptingMemberIds: string[];
    resumingMemberIds: string[];
  }>();
  const emit = defineEmits<{
    addMember: [];
    createGroup: [];
    selectGroup: [group: MemberGroup | null];
    addMemberToGroup: [group: MemberGroup | null];
    select: [memberId: string];
    reorder: [treeOrder: string[]];
    moveMemberGroup: [memberId: string, groupId: string | null];
    moveGroup: [groupId: string, parentGroupId: string | null];
    interrupt: [member: Member];
    resume: [member: Member];
    editMember: [member: Member];
    deleteMember: [member: Member];
  }>();

  const humanMember = computed(() =>
    props.snapshot.members.find((member) => member.kind === "human" && !member.deletedAt),
  );
  const activeMembers = computed(
    () =>
      props.members ??
      props.snapshot.members.filter((member) => member.kind === "agent" && !member.deletedAt),
  );
  const memberModels = computed(() => {
    const { members, sessions } = props.snapshot;
    const models = new Map<string, string>();
    for (const member of activeMembers.value) {
      const model = member.kind === "agent" ? memberSessionModel(member, members, sessions) : null;
      if (model) {
        models.set(member.id, model);
      }
    }
    return models;
  });
  const activeGroups = computed(() => props.groups ?? props.snapshot.groups ?? []);
  const panelTree = computed(() =>
    buildPanelTree(activeGroups.value, activeMembers.value, props.treeOrder ?? []),
  );

  const knownFolderKeys = new Set<string>();
  const expandedKeys = ref<string[]>([]);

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
      return t("sidebar.filterMember", { name: node.member.name });
    }
    return t("sidebar.filterGroup", { name: folderLabel(node) });
  }

  function selectTreeNode(node: PanelTreeNode): void {
    if (node.kind === "root") {
      emit("selectGroup", null);
      return;
    }
    if (node.kind === "group") {
      emit("selectGroup", node.group);
      return;
    }
    emit("select", node.member.id);
  }

  function addToFolder(node: Extract<PanelTreeNode, { kind: "root" | "group" }>): void {
    emit("addMemberToGroup", node.kind === "root" ? null : node.group);
  }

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
    () => props.busy,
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

  function handleDragStart(event: DragEvent, node: PanelTreeNode): void {
    if (props.busy || !canDragPanelNode(node)) {
      event.preventDefault();
      return;
    }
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
    if (props.busy) {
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
