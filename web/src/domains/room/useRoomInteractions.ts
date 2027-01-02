import { nextTick, ref, watch, watchPostEffect, type ComputedRef, type Ref } from "vue";

import type RoomComposer from "@/domains/room/RoomComposer.vue";
import type { TimelineHandle } from "@/domains/room/useRoomEventStream";
import {
  buildChannelExportFilename,
  buildMessageExportFilename,
  downloadMarkdownFile,
  fetchAllChannelMessages,
  formatChannelMarkdownExport,
  formatMessageMarkdownExport,
} from "@/domains/room/channelExport";
import { useMemberDisplayName } from "@/domains/room/memberDisplayName";
import { memberSessionName, memberSessionRuntime } from "@/domains/room/memberSessionName";
import { buildMessageDeepLink } from "@/domains/room/messageDeepLink";
import type { FailedSendState } from "@/domains/room/messageSendState";
import {
  buildOptimisticMessage,
  findLastConfirmedMessage,
  isOptimisticMessage,
  lastConfirmedSeq,
} from "@/domains/room/optimisticMessage";
import type { useComposerFocus } from "@/domains/room/useComposerFocus";
import type { useRoomDataSync } from "@/domains/room/useRoomDataSync";
import { draftSnapshot } from "@/domains/room/useRoomDraft";
import {
  normalizeMainTabForViewport,
  type RoomMainTab,
  type useRoomPanel,
} from "@/domains/room/useRoomPanel";
import type { useRoomResourceMutations } from "@/domains/room/useRoomResourceMutations";
import type { useRoomSearch } from "@/domains/room/useRoomSearch";
import type { MessageDescriptor } from "@/i18n";
import type { Channel } from "@/services/channelApi";
import { getGateServerDeviceId, useRemoteContext } from "@/services/remoteContext";
import type {
  CreateMessage,
  Member,
  MemberGroup,
  MessageDraft,
  RoomMessage,
  RoomSnapshot,
} from "@/services/roomApi";
import { useSpeechPlayback } from "@/services/speechPlayback";
import { useChannelsStore } from "@/stores/channels";
import { useMemberActivityStore } from "@/stores/memberActivity";
import { useNavigationActivity } from "@/stores/navigationActivity";
import { useRoomsStore } from "@/stores/rooms";
import { useToastsStore } from "@/stores/toasts";
import { copyText } from "@/utils/clipboard";

export type RoomInteractionsOptions = {
  routeChannelId: () => string | undefined;
  active: Ref<boolean>;
  mobile: Ref<boolean>;
  currentRoomId: Ref<string | undefined>;
  currentChannelId: Ref<string | undefined>;
  snapshot: ComputedRef<RoomSnapshot | undefined>;
  isArchivedChannel: ComputedRef<boolean>;
  composerScope: ComputedRef<string>;
  requestScope: ComputedRef<string | undefined>;
  activeAgents: ComputedRef<Member[]>;
  activeMembers: ComputedRef<Member[]>;
  visibleMessages: ComputedRef<RoomMessage[]>;
  queueMessages: Ref<RoomMessage[]>;
  drafts: Ref<Record<string, MessageDraft>>;
  sending: Ref<boolean>;
  replyTo: Ref<RoomMessage | undefined>;
  composer: Ref<InstanceType<typeof RoomComposer> | undefined>;
  timeline: Ref<TimelineHandle | undefined>;
  currentRoomName?: () => string | undefined;
  currentChannelMeta?: () => { name?: string; isDefault?: boolean } | undefined;
  composerFocus: ReturnType<typeof useComposerFocus>;
  roomPanel: ReturnType<typeof useRoomPanel>;
  search: ReturnType<typeof useRoomSearch>;
  dataSync: ReturnType<typeof useRoomDataSync>;
  mutations: ReturnType<typeof useRoomResourceMutations>;
  publication: {
    send: (
      roomId: string,
      channelId: string,
      draft: MessageDraft,
      snapshot: ReturnType<typeof draftSnapshot>,
      onStart?: (request: CreateMessage) => void,
    ) => Promise<RoomMessage | undefined>;
    getLastError?: () => MessageDescriptor | null;
  };
  withoutMainTabPersist: (fn: () => void) => void;
  isMainTabPersistSuspended: () => boolean;
  saveMainTab: (roomId: string, tab: RoomMainTab) => void;
  openDetails?: () => void;
};

export function useRoomInteractions(options: RoomInteractionsOptions) {
  const speech = useSpeechPlayback();
  const channelsStore = useChannelsStore();
  const memberActivityStore = useMemberActivityStore();
  const activity = useNavigationActivity();
  const toasts = useToastsStore();
  const roomsStore = useRoomsStore();
  const remote = useRemoteContext();
  const displayMemberName = useMemberDisplayName();

  const {
    active,
    mobile,
    currentRoomId,
    currentChannelId,
    snapshot,
    isArchivedChannel,
    composerScope,
    requestScope,
    activeAgents,
    activeMembers,
    visibleMessages,
    queueMessages,
    drafts,
    sending,
    replyTo,
    composer,
    timeline,
    composerFocus,
    roomPanel,
    search,
    dataSync,
    mutations,
    publication,
  } = options;
  const { selectedMemberId, drawerOpen, mainTab: activeMainTab } = roomPanel;

  let pendingScrollMessageId: string | undefined;
  let savedChatPosition: ReturnType<TimelineHandle["capturePosition"]>;
  let savedChatQuery: string | undefined;
  const sendFailure = ref<FailedSendState | null>(null);
  const exportingChannelId = ref<string | null>(null);

  function scrollTimelineToMessage(messageId: string): void {
    const instance = timeline.value;
    if (instance && activeMainTab.value === "chat") {
      pendingScrollMessageId = undefined;
      instance.scrollToMessage(messageId);
      return;
    }
    pendingScrollMessageId = messageId;
  }

  watch([currentRoomId, currentChannelId], () => {
    composerFocus.clear();
    pendingScrollMessageId = undefined;
    savedChatPosition = undefined;
    savedChatQuery = undefined;
    sendFailure.value = null;
  });

  watch(
    mobile,
    (isMobile) => {
      const normalized = normalizeMainTabForViewport(activeMainTab.value, isMobile);
      if (normalized !== activeMainTab.value) {
        options.withoutMainTabPersist(() => {
          activeMainTab.value = normalized;
        });
      }
    },
    { immediate: true },
  );

  watch(
    activeMainTab,
    (tab) => {
      if (options.isMainTabPersistSuspended() || !currentRoomId.value || isArchivedChannel.value) {
        return;
      }
      options.saveMainTab(currentRoomId.value, tab);
      if (tab !== "channels" && currentChannelId.value) {
        channelsStore.remember(currentRoomId.value, currentChannelId.value);
      }
    },
    { flush: "sync" },
  );

  watch(activeMainTab, (tab, previous) => {
    if (tab !== "chat") {
      composerFocus.clear();
    }
    if (previous === "chat" && tab !== "chat") {
      search.closeResults();
      if (!search.keyword.value) {
        search.searchOpen.value = false;
      }
      pendingScrollMessageId = undefined;
      savedChatPosition = timeline.value?.capturePosition();
      savedChatQuery = dataSync.loadedQueryKey.value;
    }
  });

  watch(
    timeline,
    (instance) => {
      if (!instance || activeMainTab.value !== "chat") {
        return;
      }
      if (pendingScrollMessageId) {
        const messageId = pendingScrollMessageId;
        pendingScrollMessageId = undefined;
        instance.scrollToMessage(messageId);
        return;
      }
      if (savedChatPosition && savedChatQuery === dataSync.loadedQueryKey.value) {
        instance.restorePosition(savedChatPosition);
      } else if (visibleMessages.value.length) {
        instance.scrollToEnd();
      }
    },
    { flush: "post" },
  );

  watchPostEffect(() => {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    if (
      !active.value ||
      isArchivedChannel.value ||
      !activity.visible ||
      !roomId ||
      !channelId ||
      channelId !== options.routeChannelId() ||
      activeMainTab.value !== "chat" ||
      !timeline.value ||
      dataSync.loading.value ||
      dataSync.loadError.value ||
      !dataSync.messagesCurrent.value ||
      snapshot.value?.hasNewer
    ) {
      return;
    }
    const last = findLastConfirmedMessage(visibleMessages.value);
    if (last) {
      activity.presented(roomId, channelId, last.seq);
    }
  });

  async function selectChannelFromMobile(channelId: string): Promise<void> {
    const roomId = currentRoomId.value;
    const targetChannel = roomId
      ? (channelsStore.channel(roomId, channelId) ??
        channelsStore.archivedChannels(roomId).find((candidate) => candidate.id === channelId))
      : undefined;
    const targetArchived = targetChannel?.status === "archived";
    options.withoutMainTabPersist(() => {
      activeMainTab.value = "chat";
    });
    if (roomId && targetChannel && !targetArchived) {
      options.saveMainTab(roomId, "chat");
    }
    await dataSync.selectChannel(channelId);
    if (
      roomId &&
      !targetChannel &&
      currentRoomId.value === roomId &&
      !isArchivedChannel.value &&
      activeMainTab.value === "chat"
    ) {
      options.saveMainTab(roomId, "chat");
    }
  }

  function syncDraftTargetsWhenUnmounted(
    mentionedMemberIds: string[],
    mentionedGroupIds: string[] = [],
  ): void {
    const scope = composerScope.value;
    if (!scope || composer.value) {
      return;
    }
    const existing = drafts.value[scope] ?? { content: "", mentionedMemberIds: [] };
    drafts.value[scope] = {
      ...existing,
      mentionedMemberIds,
      mentionedGroupIds,
    };
  }

  function syncComposerMemberTarget(memberId: string): void {
    if (isArchivedChannel.value) {
      return;
    }
    composer.value?.selectMember(memberId);
    const isAgent = activeAgents.value.some((member) => member.id === memberId);
    syncDraftTargetsWhenUnmounted(isAgent ? [memberId] : []);
  }

  async function selectMember(memberId: string): Promise<void> {
    if (
      selectedMemberId.value === memberId &&
      roomPanel.target.value?.kind === "member" &&
      roomPanel.target.value.id === memberId
    ) {
      roomPanel.selectMember(undefined);
      composer.value?.clearMemberSelection();
      syncDraftTargetsWhenUnmounted([]);
      return;
    }
    roomPanel.selectMember(memberId);
    syncComposerMemberTarget(memberId);
  }

  async function messageMember(member: Member): Promise<void> {
    drawerOpen.value = false;
    roomPanel.selectMember(member.id);
    await composerFocus.focusInChat({ kind: "member", id: member.id });
  }

  function viewMemberDetails(member: Member): void {
    roomPanel.selectMember(member.id);
    syncComposerMemberTarget(member.id);
    if (options.openDetails) {
      options.openDetails();
    } else {
      roomPanel.openDrawer();
    }
  }

  function buildMemberActivityTarget(member: Member) {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    if (!roomId || !channelId) {
      return null;
    }
    const channelMeta = options.currentChannelMeta?.();
    const snap = snapshot.value;
    return {
      roomId,
      roomName: options.currentRoomName?.() || snap?.room.name || roomId,
      channelId,
      channelName: channelMeta?.name ?? "",
      isDefaultChannel: Boolean(channelMeta?.isDefault),
      member,
      sessionName: snap ? memberSessionName(member, snap.members, snap.sessions) : undefined,
      runtime: snap ? memberSessionRuntime(member, snap.members, snap.sessions) : undefined,
    };
  }

  function openMemberActivity(member: Member): void {
    const next = buildMemberActivityTarget(member);
    if (next) {
      memberActivityStore.open(next);
    }
  }

  function toggleMemberActivity(member: Member): void {
    const next = buildMemberActivityTarget(member);
    if (next) {
      memberActivityStore.toggle(next);
    }
  }

  function selectChatMember(memberId: string, expandIfCollapsed = false): void {
    composer.value?.selectOnlyMember(
      memberId,
      expandIfCollapsed ? { expandIfCollapsed: true } : undefined,
    );
    if (activeMembers.value.some((member) => member.id === memberId)) {
      roomPanel.inspectMember(memberId);
    }
  }

  async function selectGroup(group: MemberGroup | null): Promise<void> {
    roomPanel.selectGroup(group);
    if (isArchivedChannel.value) {
      return;
    }
    composer.value?.selectGroup(group?.id ?? null);
    if (group === null) {
      syncDraftTargetsWhenUnmounted(activeAgents.value.map((member) => member.id));
    } else {
      syncDraftTargetsWhenUnmounted([], [group.id]);
    }
  }

  async function messageGroup(group: MemberGroup): Promise<void> {
    drawerOpen.value = false;
    roomPanel.selectGroup(group);
    await composerFocus.focusInChat({ kind: "group", id: group.id });
  }

  function selectMessage(messageId: string): void {
    const message =
      visibleMessages.value.find((item) => item.id === messageId) ??
      queueMessages.value.find((item) => item.id === messageId);
    if (message && !isOptimisticMessage(message)) {
      roomPanel.selectMessage(message);
      composer.value?.selectSenderIfEmpty(message.senderId);
    }
  }

  async function selectQueueMessage(messageId: string): Promise<void> {
    selectMessage(messageId);
    if (
      activeMainTab.value !== "chat" &&
      visibleMessages.value.some(({ id }) => id === messageId)
    ) {
      savedChatPosition = undefined;
      savedChatQuery = undefined;
      pendingScrollMessageId = messageId;
      activeMainTab.value = "chat";
      await nextTick();
    }
    if (activeMainTab.value === "chat") {
      scrollTimelineToMessage(messageId);
    }
  }

  async function openSourceMessage(seq: number): Promise<void> {
    const channelId = currentChannelId.value;
    drawerOpen.value = false;
    savedChatPosition = undefined;
    savedChatQuery = undefined;
    let found = visibleMessages.value.find((message) => message.seq === seq);
    if (found) {
      roomPanel.selectMessage(found);
      pendingScrollMessageId = found.id;
      activeMainTab.value = "chat";
      await nextTick();
      if (pendingScrollMessageId === found.id && timeline.value) {
        scrollTimelineToMessage(found.id);
      }
      return;
    }
    pendingScrollMessageId = undefined;
    activeMainTab.value = "chat";
    if (channelId) {
      selectedMemberId.value = undefined;
      search.resetSearch();
      if (
        !(await dataSync.loadRoom({ aroundSeq: seq, preservePosition: false })) ||
        channelId !== currentChannelId.value
      ) {
        return;
      }
      found = visibleMessages.value.find((message) => message.seq === seq);
    }
    if (!found) {
      toasts.error({ key: "tasks.sourceUnavailable", params: { seq } });
      return;
    }
    roomPanel.selectMessage(found);
    await nextTick();
    scrollTimelineToMessage(found.id);
  }

  function quoteMessage(message: RoomMessage): void {
    if (sending.value) {
      return;
    }
    replyTo.value = message;
    void composer.value?.quote(message);
  }

  function cancelReply(): void {
    const scope = requestScope.value;
    const draft = scope ? drafts.value[scope] : undefined;
    if (draft) {
      draft.replyToMessageId = undefined;
    }
    replyTo.value = undefined;
  }

  async function sendMessage(draft: MessageDraft): Promise<void> {
    const scope = requestScope.value;
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const editing = scope ? drafts.value[scope] : undefined;
    if (
      isArchivedChannel.value ||
      sending.value ||
      mutations.clearing.value ||
      !scope ||
      !roomId ||
      !channelId ||
      !editing
    ) {
      return;
    }
    const current = () => scope === requestScope.value;
    const snapshotStr = draftSnapshot(editing);
    const draftCopy: MessageDraft = {
      ...draft,
      mentionedMemberIds: [...draft.mentionedMemberIds],
      ...(draft.mentionedGroupIds ? { mentionedGroupIds: [...draft.mentionedGroupIds] } : {}),
      ...(draft.capabilities
        ? { capabilities: draft.capabilities.map((capability) => ({ ...capability })) }
        : {}),
    };
    const currentSnapshot = snapshot.value;
    const timelineFiltered =
      Boolean(search.timelineFilterActive?.value) || Boolean(selectedMemberId.value);
    const canOptimistic = Boolean(
      currentSnapshot &&
      !currentSnapshot.hasNewer &&
      dataSync.messagesCurrent.value &&
      !timelineFiltered,
    );
    let optimisticId: string | undefined;
    sendFailure.value = null;
    sending.value = true;
    try {
      const sentMessage = await publication.send(
        roomId,
        channelId,
        draft,
        snapshotStr,
        (request) => {
          if (!canOptimistic || !currentSnapshot || !current()) {
            return;
          }
          const humanMember =
            currentSnapshot.members.find(
              (member) => member.kind === "human" && !member.deletedAt,
            ) ?? currentSnapshot.members.find((member) => member.kind === "human");
          const optimisticMessage = buildOptimisticMessage({
            publicationId: request.publicationId,
            draft: draftCopy,
            members: currentSnapshot.members,
            groups: currentSnapshot.groups ?? [],
            fallbackSenderName: displayMemberName(humanMember, "human"),
            seq: lastConfirmedSeq(currentSnapshot.messages) + 1,
          });
          optimisticId = optimisticMessage.id;
          roomsStore.insertOptimisticMessage(roomId, channelId, optimisticMessage);
          void nextTick(() => {
            if (current() && activeMainTab.value === "chat") {
              timeline.value?.scrollToEnd();
            }
          });
        },
      );
      if (!sentMessage) {
        roomsStore.removeOptimisticMessage(roomId, channelId, optimisticId);
        if (current()) {
          sendFailure.value = {
            scope,
            draft: draftCopy,
            snapshot: snapshotStr,
            error: publication.getLastError?.() ?? { key: "composer.sendFailed" },
          };
        }
        return;
      }
      sendFailure.value = null;
      toasts.success({ key: "notice.published" });
      if (!current()) {
        roomsStore.confirmOptimisticMessage(roomId, channelId, optimisticId, sentMessage);
        return;
      }
      speech.stopSpeech();
      selectedMemberId.value = undefined;
      const latestSnapshot = snapshot.value;
      const needsReload =
        !latestSnapshot || latestSnapshot.hasNewer || !dataSync.messagesCurrent.value;
      let confirmedMessage: RoomMessage = sentMessage;
      if (needsReload) {
        roomsStore.removeOptimisticMessage(roomId, channelId, optimisticId);
        await dataSync.loadRoom({ preservePosition: false });
        confirmedMessage =
          visibleMessages.value.find((message) => message.id === sentMessage.id) ?? sentMessage;
      } else {
        confirmedMessage = roomsStore.confirmOptimisticMessage(
          roomId,
          channelId,
          optimisticId,
          sentMessage,
        );
      }
      if (!current()) {
        return;
      }
      if (activeMainTab.value !== "tasks") {
        roomPanel.selectMessage(confirmedMessage);
      } else {
        savedChatPosition = undefined;
        savedChatQuery = undefined;
      }
      const latest = findLastConfirmedMessage(visibleMessages.value);
      if (
        current() &&
        activeMainTab.value !== "tasks" &&
        latest &&
        latest.seq > confirmedMessage.seq
      ) {
        roomPanel.followLatestMessage(latest, confirmedMessage.id);
      }
    } finally {
      sending.value = false;
    }
    await nextTick();
    if (current()) {
      timeline.value?.scrollToEnd();
    }
  }

  async function retryFailedSend(): Promise<void> {
    const failure = sendFailure.value;
    if (!failure || sending.value || failure.scope !== requestScope.value) {
      return;
    }
    await sendMessage(failure.draft);
  }

  function dismissSendFailure(): void {
    sendFailure.value = null;
  }

  async function copyMessageLink(message: RoomMessage): Promise<void> {
    const channelId = currentChannelId.value;
    if (!channelId) {
      return;
    }
    const url = buildMessageDeepLink({
      channelId,
      seq: message.seq,
      origin: typeof window !== "undefined" ? window.location?.origin : undefined,
      baseUrl: import.meta.env.BASE_URL ?? "/",
      serverDeviceId: getGateServerDeviceId(),
      isRemoteGate: remote.accessMode.value === "gate",
    });
    try {
      await copyText(url);
      toasts.success({ key: "notice.linkCopied" });
    } catch {
      toasts.error({ key: "notice.copyFailed" });
    }
  }

  async function exportChannelMarkdown(channel: Channel): Promise<void> {
    const roomId = currentRoomId.value;
    if (!roomId || exportingChannelId.value) {
      return;
    }
    exportingChannelId.value = channel.id;
    try {
      const { messages, truncated } = await fetchAllChannelMessages(roomId, channel.id);
      if (!messages.length) {
        toasts.info({ key: "notice.exportEmpty" });
        return;
      }
      const roomName =
        snapshot.value?.room.name ??
        roomsStore.rooms.find((room) => room.id === roomId)?.name ??
        roomId;
      const members = snapshot.value?.members ?? activeMembers.value;
      const membersById = new Map(members.map((member) => [member.id, member]));
      const senderFallbacks = new Map<string, string>();
      for (const msg of messages) {
        if (
          !membersById.has(msg.senderId) &&
          msg.senderName &&
          !senderFallbacks.has(msg.senderId)
        ) {
          senderFallbacks.set(msg.senderId, msg.senderName);
        }
      }
      const resolveMemberName = (memberId: string): string => {
        const member = membersById.get(memberId);
        if (member) {
          return displayMemberName(member, memberId);
        }
        return senderFallbacks.get(memberId) ?? memberId;
      };
      const markdown = formatChannelMarkdownExport({
        roomName,
        channelName: channel.name,
        messages,
        members,
        truncated,
        resolveMemberName,
      });
      const filename = buildChannelExportFilename(roomName, channel.name);
      if (!downloadMarkdownFile(filename, markdown)) {
        toasts.error({ key: "notice.exportFailed" });
        return;
      }
      toasts.success({ key: "notice.exported" });
    } catch {
      toasts.error({ key: "notice.exportFailed" });
    } finally {
      exportingChannelId.value = null;
    }
  }

  function exportMessageMarkdown(message: RoomMessage): void {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    if (!roomId || !channelId) {
      return;
    }
    const markdown = formatMessageMarkdownExport(message);
    if (!markdown.trim()) {
      toasts.info({ key: "notice.exportEmpty" });
      return;
    }
    const roomName =
      snapshot.value?.room.name ??
      roomsStore.rooms.find((room) => room.id === roomId)?.name ??
      roomId;
    const channelName = channelsStore.channel(roomId, channelId)?.name ?? channelId;
    const filename = buildMessageExportFilename(roomName, channelName, message.seq);
    try {
      if (!downloadMarkdownFile(filename, markdown)) {
        toasts.error({ key: "notice.exportFailed" });
        return;
      }
      toasts.success({ key: "notice.exported" });
    } catch {
      toasts.error({ key: "notice.exportFailed" });
    }
  }

  return {
    sendFailure,
    exportingChannelId,
    selectChannelFromMobile,
    selectMember,
    messageMember,
    viewMemberDetails,
    openMemberActivity,
    toggleMemberActivity,
    selectChatMember,
    selectGroup,
    messageGroup,
    selectMessage,
    selectQueueMessage,
    openSourceMessage,
    quoteMessage,
    cancelReply,
    sendMessage,
    retryFailedSend,
    dismissSendFailure,
    copyMessageLink,
    exportChannelMarkdown,
    exportMessageMarkdown,
  };
}
