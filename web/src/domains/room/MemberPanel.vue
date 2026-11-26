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
    <div class="sidebar-list">
      <div class="sidebar-node sidebar-node-fixed">
        <button
          type="button"
          class="sidebar-list-item"
          :class="{ 'is-active': selectedMemberId === undefined && selectedGroupId === undefined }"
          :aria-pressed="selectedMemberId === undefined && selectedGroupId === undefined"
          :aria-label="t('sidebar.filterMember', { name: t('sidebar.allMembers') })"
          @click="$emit('select', undefined)"
        >
          <span class="member-identity">
            <AppIcon name="at" class="member-marker" />
            <span class="member-name">{{ t("sidebar.allMembers") }}</span>
          </span>
        </button>
      </div>
      <div v-if="humanMember" class="sidebar-node sidebar-node-fixed">
        <button
          type="button"
          class="sidebar-list-item"
          :class="{ 'is-active': selectedMemberId === humanMember.id }"
          :aria-label="
            t('sidebar.filterMember', {
              name: t('member.you'),
            })
          "
          :aria-pressed="selectedMemberId === humanMember.id"
          @click="$emit('select', humanMember.id)"
        >
          <MemberIdentity :member="humanMember" />
        </button>
      </div>
      <VueDraggable
        v-model="treeNodes"
        tag="ul"
        class="sidebar-sortable-list"
        :class="{ 'is-dragging': dragging }"
        data-group-id=""
        draggable=".sidebar-tree-branch"
        filter=".sidebar-member-action-button"
        :prevent-on-filter="false"
        ghost-class="sidebar-drag-ghost"
        chosen-class="sidebar-drag-chosen"
        :group="groupConfig"
        :animation="150"
        :force-fallback="true"
        :fallback-on-body="true"
        :fallback-tolerance="4"
        :swap-threshold="0.65"
        :invert-swap="true"
        :empty-insert-threshold="12"
        :disabled="busy || !canDrag"
        @start="handleDragStart"
        @end="handleDragEnd"
      >
        <MemberTreeBranch
          v-for="node in treeNodes"
          :key="node.key"
          :node="node"
          :snapshot="snapshot"
          :has-groups="hasGroups"
          :busy="busy"
          :can-drag="canDrag"
          :selected-member-id="selectedMemberId"
          :selected-group-id="selectedGroupId"
          :interrupting-member-ids="interruptingMemberIds"
          :group-config="groupConfig"
          @update-children="updateBranchChildren(node.key, $event)"
          @drag-start="handleDragStart"
          @drag-end="handleDragEnd"
          @move-key="moveNodeByKey"
          @select-group="$emit('selectGroup', $event)"
          @add-member-to-group="$emit('addMemberToGroup', $event)"
          @edit-member="$emit('editMember', $event)"
          @select="$emit('select', $event)"
          @interrupt="$emit('interrupt', $event)"
          @delete-member="$emit('deleteMember', $event)"
        />
      </VueDraggable>
      <p v-if="!humanMember && !members.length" class="sidebar-members-empty">
        {{ t("sidebar.noMembers") }}
      </p>
    </div>
  </RoomSidebarSection>
</template>

<script setup lang="ts">
  import { useI18n } from "vue-i18n";
  import { computed, ref, watch } from "vue";
  import { VueDraggable, type Options, type SortableEvent } from "vue-draggable-plus";

  import AppIcon from "@/components/AppIcon.vue";
  import MemberIdentity from "@/domains/room/MemberIdentity.vue";
  import MemberTreeBranch from "@/domains/room/MemberTreeBranch.vue";
  import RoomSidebarSection from "@/domains/room/RoomSidebarSection.vue";
  import {
    blockedGroupIds,
    buildMemberTree,
    flattenMemberTree,
    moveNodeInTree,
    type MemberTreeNode,
  } from "@/domains/room/memberTree";
  import type { Member, MemberGroup, RoomSnapshot } from "@/services/roomApi";

  const { t } = useI18n();
  const props = defineProps<{
    snapshot: RoomSnapshot;
    busy: boolean;
    selectedMemberId?: string;
    selectedGroupId?: string;
    interruptingMemberIds: string[];
  }>();
  const emit = defineEmits<{
    addMember: [];
    createGroup: [];
    selectGroup: [group: MemberGroup];
    addMemberToGroup: [group: MemberGroup];
    editMember: [member: Member];
    select: [memberId: string | undefined];
    moveMemberGroup: [memberId: string, groupId: string | null];
    moveGroup: [groupId: string, parentGroupId: string | null];
    interrupt: [member: Member];
    deleteMember: [member: Member];
  }>();

  const humanMember = computed(() =>
    props.snapshot.members.find((member) => member.kind === "human" && !member.deletedAt),
  );
  const members = defineModel<Member[]>("members", { required: true });
  const groupsModel = defineModel<MemberGroup[]>("groups");
  const treeOrderModel = defineModel<string[]>("treeOrder");
  const activeGroups = computed(() => groupsModel.value ?? props.snapshot.groups ?? []);
  const hasGroups = computed(() => Boolean(activeGroups.value.length));
  const canDrag = computed(() =>
    hasGroups.value
      ? activeGroups.value.length + members.value.length > 1
      : members.value.length > 1,
  );
  const dragging = ref(false);
  const treeNodes = ref<MemberTreeNode[]>([]);
  let syncingTree = false;

  const groupConfig: Options["group"] = {
    name: "member-tree",
    pull: true,
    put: (to, _from, dragEl) => {
      const nodeKey = dragEl.dataset.nodeKey;
      if (!nodeKey) {
        return false;
      }
      if (!nodeKey.startsWith("group:")) {
        return true;
      }
      const targetGroupId = to.el.dataset.groupId || null;
      if (targetGroupId === null) {
        return true;
      }
      const dragGroupId = nodeKey.slice("group:".length);
      return !blockedGroupIds(activeGroups.value, dragGroupId).has(targetGroupId);
    },
  };

  function syncTreeFromProps(): void {
    if (syncingTree || dragging.value) {
      return;
    }
    treeNodes.value = buildMemberTree(
      activeGroups.value,
      members.value,
      treeOrderModel.value ?? [],
    );
  }

  watch([activeGroups, members, treeOrderModel], syncTreeFromProps, {
    immediate: true,
    flush: "sync",
  });

  function persistTreeOrder(): void {
    const flattened = flattenMemberTree(treeNodes.value);
    const groupById = new Map(activeGroups.value.map((group) => [group.id, group]));
    const memberById = new Map(members.value.map((member) => [member.id, member]));
    syncingTree = true;
    try {
      if (treeOrderModel.value !== undefined) {
        treeOrderModel.value = flattened.treeOrder;
      }
      if (groupsModel.value !== undefined) {
        groupsModel.value = flattened.groupIds.flatMap((id) => {
          const group = groupById.get(id);
          return group ? [group] : [];
        });
      }
      members.value = flattened.memberIds.flatMap((id) => {
        const member = memberById.get(id);
        return member ? [member] : [];
      });
    } finally {
      syncingTree = false;
    }
  }

  function updateBranchChildren(targetKey: string, nextChildren: MemberTreeNode[]): void {
    treeNodes.value = treeNodes.value.map((node) =>
      node.key === targetKey && node.kind === "group" ? { ...node, children: nextChildren } : node,
    );
  }

  function moveNodeByKey(key: string, offset: number): void {
    if (props.busy || !canDrag.value) {
      return;
    }
    treeNodes.value = moveNodeInTree(treeNodes.value, key, offset);
    persistTreeOrder();
  }

  function handleDragStart(): void {
    dragging.value = true;
  }

  function handleDragEnd(event: SortableEvent): void {
    dragging.value = false;
    if (event.from === event.to && event.oldIndex === event.newIndex) {
      return;
    }
    const nodeKey = event.item.dataset.nodeKey;
    if (!nodeKey) {
      syncTreeFromProps();
      return;
    }
    const fromGroupId = event.from.dataset.groupId || null;
    const toGroupId = event.to.dataset.groupId || null;
    persistTreeOrder();
    if (fromGroupId === toGroupId) {
      return;
    }
    if (nodeKey.startsWith("group:")) {
      emit("moveGroup", nodeKey.slice("group:".length), toGroupId);
    } else if (nodeKey.startsWith("member:")) {
      emit("moveMemberGroup", nodeKey.slice("member:".length), toGroupId);
    }
  }
</script>
