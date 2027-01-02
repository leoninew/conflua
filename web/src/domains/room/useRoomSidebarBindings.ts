import { computed, type ComputedRef, type Ref } from "vue";

import type { useRoomResourceMutations } from "@/domains/room/useRoomResourceMutations";
import type { useRoomResourceOrder } from "@/domains/room/useRoomResourceOrder";
import type { Channel } from "@/services/channelApi";
import type { Member, MemberGroup, RoomSnapshot } from "@/services/roomApi";

type RoomResourceTreeOrder = ReturnType<typeof useRoomResourceOrder>["treeOrder"]["value"];

export type RoomSidebarBindingsOptions = {
  currentRoomId: Ref<string | undefined>;
  currentChannelId: Ref<string | undefined>;
  defaultChannel: ComputedRef<Channel | undefined>;
  archivedChannels: ComputedRef<Channel[]>;
  archivedTotal: ComputedRef<number>;
  isArchivedChannel: ComputedRef<boolean>;
  activeAgents: ComputedRef<Member[]>;
  orderedGroups: ComputedRef<MemberGroup[]>;
  treeOrder: ReturnType<typeof useRoomResourceOrder>["treeOrder"];
  snapshot: ComputedRef<RoomSnapshot | undefined>;
  sending: Ref<boolean>;
  selectedMemberId: Readonly<Ref<string | undefined>>;
  selectedGroupId: Ref<string | null | undefined>;
  selectedDirectoryId: ComputedRef<string | undefined>;
  interruptingMemberIds: ComputedRef<string[]>;
  resumingMemberIds: ComputedRef<string[]>;
  closingSessionMemberIds: ComputedRef<string[]>;
  batchResuming: ComputedRef<boolean>;
  batchClosingSessions: ComputedRef<boolean>;
  sessionNameMaxLength: Ref<number>;
  mutations: ReturnType<typeof useRoomResourceMutations>;
  moveChannel: (channelId: string, toIndex: number) => Promise<void> | void;
  selectChannelDesktop: (channelId: string) => Promise<void>;
  selectChannelFromMobile: (channelId: string) => Promise<void>;
  viewChannelDetails: (channel: Channel) => void;
  exportChannel?: (channel: Channel) => Promise<void> | void;
  interruptMember: (member: Member) => Promise<void> | void;
  resumeMember: (member: Member) => Promise<void> | void;
  closeMemberSession: (member: Member) => Promise<void> | void;
  closeMemberSessions: (members: Member[]) => Promise<void> | void;
  resumeMembers: (members: Member[]) => Promise<void> | void;
  openMemberActivity: (member: Member) => void;
  viewMemberDetails: (member: Member) => void;
  viewGroupDetails: (group: MemberGroup | null) => void;
  selectMember: (memberId: string) => Promise<void>;
  selectGroup: (group: MemberGroup | null) => Promise<void>;
  messageMember: (member: Member) => Promise<void>;
  filterMemberMessages?: (member: Member) => Promise<void>;
  messageGroup: (group: MemberGroup) => Promise<void>;
};

function wrapBefore<Args extends unknown[]>(
  before: (() => void) | undefined,
  fn: (...args: Args) => unknown,
) {
  return (...args: Args) => {
    before?.();
    fn(...args);
  };
}

export function useRoomSidebarBindings(options: RoomSidebarBindingsOptions) {
  const { mutations } = options;

  const channelBarProps = computed(() => ({
    roomId: options.currentRoomId.value,
    defaultChannel: options.defaultChannel.value,
    archivedChannels: options.archivedChannels.value,
    archivedTotal: options.archivedTotal.value,
    channelId: options.currentChannelId.value,
    creating: mutations.creatingChannel.value,
    inlineRenamingChannelId: mutations.inlineRenamingChannelId.value,
    inlineRenameSaving: mutations.inlineRenameSaving.value,
    disabled:
      mutations.saving.value ||
      options.sending.value ||
      mutations.clearing.value ||
      mutations.archiving.value ||
      !options.currentRoomId.value,
  }));

  const memberPanelProps = computed(() => ({
    readonly: options.isArchivedChannel.value,
    roomId: options.currentRoomId.value,
    members: options.activeAgents.value,
    groups: options.orderedGroups.value,
    treeOrder: options.treeOrder.value,
    snapshot: options.snapshot.value,
    channelId: options.currentChannelId.value,
    busy:
      options.sending.value ||
      mutations.saving.value ||
      mutations.clearing.value ||
      !options.snapshot.value,
    selectedMemberId: options.selectedMemberId.value,
    selectedGroupId: options.selectedGroupId.value,
    interruptingMemberIds: options.interruptingMemberIds.value,
    resumingMemberIds: options.resumingMemberIds.value,
    closingSessionMemberIds: options.closingSessionMemberIds.value,
    batchResuming: options.batchResuming.value,
    batchClosingSessions: options.batchClosingSessions.value,
    nameMaxLength: options.sessionNameMaxLength.value,
  }));

  function bindChannelBarEvents(closeNavigation?: () => void) {
    return {
      move: options.moveChannel,
      viewDetails: wrapBefore(closeNavigation, options.viewChannelDetails),
      edit: wrapBefore(closeNavigation, mutations.editChannel),
      export: wrapBefore(closeNavigation, (channel: Channel) => {
        void options.exportChannel?.(channel);
      }),
      archive: wrapBefore(closeNavigation, mutations.openArchive),
      clear: wrapBefore(closeNavigation, mutations.openClear),
      unarchive: wrapBefore(closeNavigation, mutations.openRestore),
      delete: wrapBefore(closeNavigation, (node: Channel) =>
        mutations.openDelete({ kind: "channel", node }),
      ),
      create: () => void mutations.quickCreateChannel(),
      commitInlineRename: mutations.commitInlineRename,
      cancelInlineRename: mutations.cancelInlineRename,
      select: (channelId: string) => {
        if (closeNavigation) {
          void options.selectChannelDesktop(channelId);
          closeNavigation();
        } else {
          void options.selectChannelFromMobile(channelId);
        }
      },
    };
  }

  function bindMemberPanelEvents(closeNavigation?: () => void) {
    const closeAfter =
      <Args extends unknown[]>(fn: (...args: Args) => unknown) =>
      (...args: Args) => {
        fn(...args);
        closeNavigation?.();
      };
    return {
      reorder: (order: RoomResourceTreeOrder) => {
        options.treeOrder.value = order;
      },
      moveMemberGroup: mutations.moveMemberToGroup,
      moveGroup: mutations.moveGroupToParent,
      interrupt: options.interruptMember,
      resume: options.resumeMember,
      closeSession: options.closeMemberSession,
      closeMemberSessions: options.closeMemberSessions,
      resumeMembers: options.resumeMembers,
      openActivity: closeAfter(options.openMemberActivity),
      viewMemberDetails: options.viewMemberDetails,
      viewGroupDetails: options.viewGroupDetails,
      toggleHostingMode: mutations.toggleMemberHostingMode,
      editMember: mutations.editMember,
      deleteMember: (node: Member) => mutations.openDelete({ kind: "member", node }),
      editGroup: (group: MemberGroup) => mutations.openMemberGroup(group),
      deleteGroup: (node: MemberGroup) => mutations.openDelete({ kind: "group", node }),
      select: closeAfter(options.selectMember),
      selectGroup: closeAfter(options.selectGroup),
      addMember: wrapBefore(closeNavigation, () =>
        mutations.openMemberSetup(options.selectedDirectoryId.value),
      ),
      createGroup: wrapBefore(closeNavigation, () =>
        mutations.openMemberGroup(undefined, options.selectedDirectoryId.value ?? null),
      ),
      addMemberToGroup: wrapBefore(closeNavigation, (group?: MemberGroup) =>
        mutations.openMemberSetup(group?.id),
      ),
      messageMember: closeAfter((member: Member) => void options.messageMember(member)),
      filterMemberMessages: closeAfter(
        (member: Member) => void options.filterMemberMessages?.(member),
      ),
      messageGroup: closeAfter((group: MemberGroup) => void options.messageGroup(group)),
    };
  }

  return {
    channelBarProps,
    memberPanelProps,
    bindChannelBarEvents,
    bindMemberPanelEvents,
  };
}
