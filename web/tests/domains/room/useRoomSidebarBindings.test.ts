import { describe, expect, it, vi } from "vitest";
import { computed, ref } from "vue";

import { useRoomSidebarBindings } from "@/domains/room/useRoomSidebarBindings";
import type { useRoomResourceMutations } from "@/domains/room/useRoomResourceMutations";
import type { MemberGroup } from "@/services/roomApi";

import { roomFixture } from "../../fixtures/room";

function createBindingsHarness() {
  const snapshot = roomFixture();
  const member = snapshot.members[0]!;
  const group: MemberGroup = { id: "group-1", name: "研发组", parentGroupId: null };
  const viewChannelDetails = vi.fn();
  const exportChannel = vi.fn(async () => {});
  const viewGroupDetails = vi.fn();
  const messageMember = vi.fn(async () => {});
  const filterMemberMessages = vi.fn(async () => {});
  const messageGroup = vi.fn(async () => {});
  const closeMemberSession = vi.fn(async () => {});
  const closeMemberSessions = vi.fn(async () => {});
  const resumeMembers = vi.fn(async () => {});
  const mutations = {
    saving: ref(false),
    clearing: ref(false),
    archiving: ref(false),
    creatingChannel: ref(false),
    inlineRenamingChannelId: ref<string | undefined>(),
    inlineRenameSaving: ref(false),
    editChannel: vi.fn(),
    openArchive: vi.fn(),
    openClear: vi.fn(),
    openRestore: vi.fn(),
    openDelete: vi.fn(),
    openChannelCreate: vi.fn(),
    quickCreateChannel: vi.fn(),
    commitInlineRename: vi.fn(),
    cancelInlineRename: vi.fn(),
    moveMemberToGroup: vi.fn(),
    moveGroupToParent: vi.fn(),
    editMember: vi.fn(),
    openMemberGroup: vi.fn(),
    openMemberSetup: vi.fn(),
  } as unknown as ReturnType<typeof useRoomResourceMutations>;

  const rawTreeOrder = ref<string[]>([]);
  const treeOrder = computed({
    get: () => rawTreeOrder.value,
    set: (value: string[]) => {
      rawTreeOrder.value = value;
    },
  });

  const bindings = useRoomSidebarBindings({
    currentRoomId: ref(snapshot.room.id),
    currentChannelId: ref("channel-1"),
    defaultChannel: computed(() => undefined),
    archivedChannels: computed(() => []),
    archivedTotal: computed(() => 0),
    isArchivedChannel: computed(() => false),
    activeAgents: computed(() => snapshot.members.filter((item) => item.kind === "agent")),
    orderedGroups: computed(() => [group]),
    treeOrder,
    snapshot: computed(() => snapshot),
    sending: ref(false),
    selectedMemberId: ref<string>(),
    selectedGroupId: ref<string | null | undefined>(),
    selectedDirectoryId: computed(() => undefined),
    interruptingMemberIds: computed(() => []),
    resumingMemberIds: computed(() => []),
    closingSessionMemberIds: computed(() => []),
    batchResuming: computed(() => false),
    batchClosingSessions: computed(() => false),
    sessionNameMaxLength: ref(24),
    mutations,
    moveChannel: vi.fn(),
    selectChannelDesktop: vi.fn(async () => {}),
    selectChannelFromMobile: vi.fn(async () => {}),
    viewChannelDetails,
    exportChannel,
    interruptMember: vi.fn(),
    resumeMember: vi.fn(),
    closeMemberSession,
    closeMemberSessions,
    resumeMembers,
    openMemberActivity: vi.fn(),
    viewMemberDetails: vi.fn(),
    viewGroupDetails,
    selectMember: vi.fn(async () => {}),
    selectGroup: vi.fn(async () => {}),
    messageMember,
    filterMemberMessages,
    messageGroup,
  });

  return {
    bindings,
    mutations,
    member,
    group,
    viewChannelDetails,
    exportChannel,
    viewGroupDetails,
    messageMember,
    filterMemberMessages,
    messageGroup,
    closeMemberSession,
    closeMemberSessions,
    resumeMembers,
  };
}

describe("useRoomSidebarBindings", () => {
  it("binds messageMember, messageGroup, closeSession, closeMemberSessions and resumeMembers for both desktop and mobile member panels", () => {
    const {
      bindings,
      mutations,
      member,
      group,
      viewChannelDetails,
      exportChannel,
      viewGroupDetails,
      messageMember,
      filterMemberMessages,
      messageGroup,
      closeMemberSession,
      closeMemberSessions,
      resumeMembers,
    } = createBindingsHarness();
    const closeNavigation = vi.fn();

    expect(bindings.memberPanelProps.value.batchClosingSessions).toBe(false);

    const desktopChannelEvents = bindings.bindChannelBarEvents(closeNavigation);
    const channel = {
      id: "channel-1",
      roomId: "room-1",
      name: "默认",
      description: "",
      workingPath: "/tmp",
      isDefault: true,
      status: "active" as const,
      workspaceKind: "existing" as const,
      createdAt: null,
    };
    desktopChannelEvents.viewDetails(channel);
    desktopChannelEvents.export(channel);
    expect(viewChannelDetails).toHaveBeenCalledWith(channel);
    expect(exportChannel).toHaveBeenCalledWith(channel);
    expect(closeNavigation).toHaveBeenCalledTimes(2);

    // Quick create keeps sidebar navigation open so the new channel can be renamed inline
    desktopChannelEvents.create();
    expect(mutations.quickCreateChannel).toHaveBeenCalledOnce();
    expect(closeNavigation).toHaveBeenCalledTimes(2);

    desktopChannelEvents.commitInlineRename({ channel, name: "Renamed", source: "enter" });
    desktopChannelEvents.cancelInlineRename(channel.id);
    expect(mutations.commitInlineRename).toHaveBeenCalledWith({
      channel,
      name: "Renamed",
      source: "enter",
    });
    expect(mutations.cancelInlineRename).toHaveBeenCalledWith(channel.id);

    const mobileChannelEvents = bindings.bindChannelBarEvents();
    mobileChannelEvents.viewDetails(channel);
    mobileChannelEvents.export(channel);
    expect(viewChannelDetails).toHaveBeenCalledTimes(2);
    expect(exportChannel).toHaveBeenCalledTimes(2);

    closeNavigation.mockClear();
    const desktopEvents = bindings.bindMemberPanelEvents(closeNavigation);
    desktopEvents.viewGroupDetails(group);
    desktopEvents.messageMember(member);
    desktopEvents.filterMemberMessages(member);
    desktopEvents.messageGroup(group);
    desktopEvents.closeSession(member);
    desktopEvents.closeMemberSessions([member]);
    desktopEvents.resumeMembers([member]);

    expect(viewGroupDetails).toHaveBeenCalledWith(group);
    expect(messageMember).toHaveBeenCalledWith(member);
    expect(filterMemberMessages).toHaveBeenCalledWith(member);
    expect(messageGroup).toHaveBeenCalledWith(group);
    expect(closeMemberSession).toHaveBeenCalledWith(member);
    expect(closeMemberSessions).toHaveBeenCalledWith([member]);
    expect(resumeMembers).toHaveBeenCalledWith([member]);
    expect(closeNavigation).toHaveBeenCalledTimes(3);

    const mobileEvents = bindings.bindMemberPanelEvents();
    mobileEvents.viewGroupDetails(null);
    mobileEvents.messageMember(member);
    mobileEvents.filterMemberMessages(member);
    mobileEvents.messageGroup(group);
    mobileEvents.closeSession(member);
    mobileEvents.closeMemberSessions([member]);
    mobileEvents.resumeMembers([member]);

    expect(viewGroupDetails).toHaveBeenNthCalledWith(2, null);
    expect(messageMember).toHaveBeenCalledTimes(2);
    expect(filterMemberMessages).toHaveBeenCalledTimes(2);
    expect(messageGroup).toHaveBeenCalledTimes(2);
    expect(closeMemberSession).toHaveBeenCalledTimes(2);
    expect(closeMemberSessions).toHaveBeenCalledTimes(2);
    expect(resumeMembers).toHaveBeenCalledTimes(2);
  });

  it("handles undefined snapshot safely while switching to an uncached channel", () => {
    const mutations = {
      saving: ref(false),
      clearing: ref(false),
      archiving: ref(false),
      creatingChannel: ref(false),
      inlineRenamingChannelId: ref<string | undefined>(),
      inlineRenameSaving: ref(false),
      editChannel: vi.fn(),
      openArchive: vi.fn(),
      openClear: vi.fn(),
      openRestore: vi.fn(),
      openDelete: vi.fn(),
      openChannelCreate: vi.fn(),
      quickCreateChannel: vi.fn(),
      commitInlineRename: vi.fn(),
      cancelInlineRename: vi.fn(),
      moveMemberToGroup: vi.fn(),
      moveGroupToParent: vi.fn(),
      editMember: vi.fn(),
      openMemberGroup: vi.fn(),
      openMemberSetup: vi.fn(),
    } as unknown as ReturnType<typeof useRoomResourceMutations>;
    const rawTreeOrder = ref<string[]>([]);
    const treeOrder = computed({
      get: () => rawTreeOrder.value,
      set: (value: string[]) => {
        rawTreeOrder.value = value;
      },
    });

    const bindings = useRoomSidebarBindings({
      currentRoomId: ref("room-1"),
      currentChannelId: ref("channel-2"),
      defaultChannel: computed(() => undefined),
      archivedChannels: computed(() => []),
      archivedTotal: computed(() => 0),
      isArchivedChannel: computed(() => false),
      activeAgents: computed(() => []),
      orderedGroups: computed(() => []),
      treeOrder,
      snapshot: computed(() => undefined),
      sending: ref(false),
      selectedMemberId: ref<string>(),
      selectedGroupId: ref<string | null | undefined>(),
      selectedDirectoryId: computed(() => undefined),
      interruptingMemberIds: computed(() => []),
      resumingMemberIds: computed(() => []),
      closingSessionMemberIds: computed(() => []),
      batchResuming: computed(() => false),
      batchClosingSessions: computed(() => false),
      sessionNameMaxLength: ref(24),
      mutations,
      moveChannel: vi.fn(),
      selectChannelDesktop: vi.fn(async () => {}),
      selectChannelFromMobile: vi.fn(async () => {}),
      viewChannelDetails: vi.fn(),
      interruptMember: vi.fn(),
      resumeMember: vi.fn(),
      closeMemberSession: vi.fn(),
      closeMemberSessions: vi.fn(),
      resumeMembers: vi.fn(),
      openMemberActivity: vi.fn(),
      viewMemberDetails: vi.fn(),
      viewGroupDetails: vi.fn(),
      selectMember: vi.fn(async () => {}),
      selectGroup: vi.fn(async () => {}),
      messageMember: vi.fn(async () => {}),
      filterMemberMessages: vi.fn(async () => {}),
      messageGroup: vi.fn(async () => {}),
    });

    expect(bindings.memberPanelProps.value.snapshot).toBeUndefined();
    expect(bindings.memberPanelProps.value.busy).toBe(true);
    expect(bindings.memberPanelProps.value.members).toEqual([]);
    expect(bindings.memberPanelProps.value.groups).toEqual([]);
  });
});
