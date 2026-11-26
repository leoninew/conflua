<template>
  <li class="sidebar-tree-branch" :data-node-key="node.key">
    <div
      class="sidebar-node sidebar-tree-node"
      :class="{
        'sidebar-member-node': node.kind === 'member',
        'sidebar-group-node': node.kind === 'group',
      }"
    >
      <button
        type="button"
        class="sidebar-drag-handle"
        :aria-label="
          node.kind === 'group'
            ? t('sidebar.moveGroup', { name: node.group.name })
            : hasGroups
              ? t('sidebar.moveMember', { name: node.member.name })
              : t('sidebar.reorderMember', { name: node.member.name })
        "
        :title="hasGroups ? t('sidebar.moveNode') : t('sidebar.reorder')"
        :disabled="busy || !canDrag"
        @keydown.up.prevent="$emit('moveKey', node.key, -1)"
        @keydown.down.prevent="$emit('moveKey', node.key, 1)"
        @click="editFromHandle"
      >
        <AppIcon name="grip" />
      </button>
      <button
        v-if="node.kind === 'group'"
        type="button"
        class="sidebar-list-item"
        :class="{ 'is-active': selectedGroupId === node.group.id }"
        :aria-label="t('sidebar.filterGroup', { name: node.group.name })"
        :aria-pressed="selectedGroupId === node.group.id"
        :disabled="busy"
        @click="$emit('selectGroup', node.group)"
      >
        <span class="member-identity">
          <AppIcon name="folder" class="member-marker" />
          <span class="member-name">{{ node.group.name }}</span>
        </span>
      </button>
      <button
        v-if="node.kind === 'group'"
        type="button"
        class="sidebar-member-action-button sidebar-group-add-button"
        :disabled="busy"
        :aria-label="t('sidebar.addMemberToGroup', { name: node.group.name })"
        :title="t('sidebar.addMemberToGroup', { name: node.group.name })"
        @click.stop="$emit('addMemberToGroup', node.group)"
      >
        <AppIcon name="plus" />
      </button>
      <template v-else>
        <button
          type="button"
          class="sidebar-list-item"
          :class="{ 'is-active': selectedMemberId === node.member.id }"
          :aria-label="t('sidebar.filterMember', { name: node.member.name })"
          :aria-pressed="selectedMemberId === node.member.id"
          @click="$emit('select', node.member.id)"
        >
          <MemberIdentity
            :member="node.member"
            :session-name="memberSessionName(node.member, snapshot.members, snapshot.sessions)"
          />
          <span
            v-if="node.member.kind === 'agent'"
            class="sidebar-item-meta sidebar-member-status"
            :class="{
              'is-interruptible': memberSidebarAction(node.member) === 'interrupt',
              'is-actionable': Boolean(memberSidebarAction(node.member)),
            }"
            :data-presence="node.member.presence"
          >
            {{ t(`sidebar.${node.member.presence}`) }}
          </span>
        </button>
        <button
          v-if="memberSidebarAction(node.member) === 'interrupt'"
          type="button"
          class="sidebar-member-action-button"
          :disabled="busy || interruptingMemberIds.includes(node.member.id)"
          :aria-label="t('sidebar.interruptMember', { name: node.member.name })"
          :title="t('sidebar.interruptMember', { name: node.member.name })"
          @click.stop="$emit('interrupt', node.member)"
        >
          {{ t("sidebar.interrupt") }}
        </button>
        <button
          v-else-if="memberSidebarAction(node.member) === 'delete'"
          type="button"
          class="sidebar-member-action-button"
          :disabled="busy"
          :aria-label="t('details.deleteMember', { name: node.member.name })"
          :title="t('details.deleteMember', { name: node.member.name })"
          @click.stop="$emit('deleteMember', node.member)"
        >
          {{ t("common.delete") }}
        </button>
      </template>
    </div>
    <VueDraggable
      v-if="node.kind === 'group'"
      :model-value="node.children"
      tag="ul"
      class="sidebar-tree-children"
      :class="{ 'is-empty': !node.children.length }"
      :data-group-id="node.group.id"
      :data-empty-label="t('groups.dropHint')"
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
      @update:model-value="$emit('updateChildren', $event)"
      @start="$emit('dragStart')"
      @end="$emit('dragEnd', $event)"
    >
      <MemberTreeBranch
        v-for="child in node.children"
        :key="child.key"
        :node="child"
        :snapshot="snapshot"
        :has-groups="hasGroups"
        :busy="busy"
        :can-drag="canDrag"
        :selected-member-id="selectedMemberId"
        :selected-group-id="selectedGroupId"
        :interrupting-member-ids="interruptingMemberIds"
        :group-config="groupConfig"
        @update-children="updateChildChildren(child.key, $event)"
        @drag-start="$emit('dragStart')"
        @drag-end="$emit('dragEnd', $event)"
        @move-key="(key, offset) => $emit('moveKey', key, offset)"
        @select-group="$emit('selectGroup', $event)"
        @add-member-to-group="$emit('addMemberToGroup', $event)"
        @edit-member="$emit('editMember', $event)"
        @select="$emit('select', $event)"
        @interrupt="$emit('interrupt', $event)"
        @delete-member="$emit('deleteMember', $event)"
      />
    </VueDraggable>
  </li>
</template>

<script setup lang="ts">
  import { useI18n } from "vue-i18n";
  import { VueDraggable, type Options, type SortableEvent } from "vue-draggable-plus";

  import AppIcon from "@/components/AppIcon.vue";
  import MemberIdentity from "@/domains/room/MemberIdentity.vue";
  import { memberSessionName } from "@/domains/room/memberSessionName";
  import { memberSidebarAction } from "@/domains/room/memberSidebarAction";
  import type { MemberTreeNode } from "@/domains/room/memberTree";
  import type { Member, MemberGroup, RoomSnapshot } from "@/services/roomApi";

  const { t } = useI18n();
  const props = defineProps<{
    node: MemberTreeNode;
    snapshot: RoomSnapshot;
    hasGroups: boolean;
    busy: boolean;
    canDrag: boolean;
    selectedMemberId?: string;
    selectedGroupId?: string;
    interruptingMemberIds: string[];
    groupConfig: Options["group"];
  }>();
  const emit = defineEmits<{
    updateChildren: [children: MemberTreeNode[]];
    dragStart: [];
    dragEnd: [event: SortableEvent];
    moveKey: [key: string, offset: number];
    selectGroup: [group: MemberGroup];
    addMemberToGroup: [group: MemberGroup];
    editMember: [member: Member];
    select: [memberId: string];
    interrupt: [member: Member];
    deleteMember: [member: Member];
  }>();

  function editFromHandle(): void {
    if (!props.hasGroups) {
      return;
    }
    if (props.node.kind === "group") {
      emit("selectGroup", props.node.group);
    } else {
      emit("editMember", props.node.member);
    }
  }

  function updateChildChildren(targetKey: string, nextChildren: MemberTreeNode[]): void {
    if (props.node.kind !== "group") {
      return;
    }
    emit(
      "updateChildren",
      props.node.children.map((child) =>
        child.key === targetKey && child.kind === "group"
          ? { ...child, children: nextChildren }
          : child,
      ),
    );
  }
</script>
