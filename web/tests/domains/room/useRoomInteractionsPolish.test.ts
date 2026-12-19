import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { computed, createRenderer, defineComponent, h, nextTick, ref, ssrContextKey } from "vue";

import type MessageTimeline from "@/domains/room/MessageTimeline.vue";
import type RoomComposer from "@/domains/room/RoomComposer.vue";
import type RoomDialogsHost from "@/domains/room/RoomDialogsHost.vue";
import type { useComposerFocus } from "@/domains/room/useComposerFocus";
import type { useRoomDataSync } from "@/domains/room/useRoomDataSync";
import { useRoomInteractions } from "@/domains/room/useRoomInteractions";
import { useRoomPanel } from "@/domains/room/useRoomPanel";
import type { useRoomResourceMutations } from "@/domains/room/useRoomResourceMutations";
import type { useRoomSearch } from "@/domains/room/useRoomSearch";
import { createAppI18n } from "@/i18n";
import type { Channel } from "@/services/channelApi";
import { enableRemoteMode, resetRemoteContextForTest } from "@/services/remoteContext";
import type * as roomApi from "@/services/roomApi";
import type { Member, MessageDraft, RoomMessage, RoomSnapshot } from "@/services/roomApi";
import { usePreferencesStore } from "@/stores/preferences";
import { useRoomsStore } from "@/stores/rooms";
import { useToastsStore } from "@/stores/toasts";

const copyTextMock = vi.fn();
const fetchRoomMessagesMock = vi.fn();

vi.mock("@/utils/clipboard", () => ({
  copyText: (...args: unknown[]) => copyTextMock(...args),
}));

vi.mock("@/services/roomApi", async (importOriginal) => ({
  ...(await importOriginal<typeof roomApi>()),
  fetchRoomMessages: (...args: unknown[]) => fetchRoomMessagesMock(...args),
}));

interface MockNode {
  tag: string;
  parent: MockNode | null;
  children: MockNode[];
}

const testRenderer = createRenderer<MockNode, MockNode>({
  patchProp: () => undefined,
  insert(child, parent) {
    child.parent = parent;
    parent.children.push(child);
  },
  remove(child) {
    const parent = child.parent;
    if (parent) {
      const idx = parent.children.indexOf(child);
      if (idx !== -1) {
        parent.children.splice(idx, 1);
      }
      child.parent = null;
    }
  },
  createElement: (tag) => ({ tag, parent: null, children: [] }),
  createText: () => ({ tag: "#text", parent: null, children: [] }),
  createComment: () => ({ tag: "#comment", parent: null, children: [] }),
  setText: () => undefined,
  setElementText: () => undefined,
  parentNode: (node) => node.parent,
  nextSibling: () => null,
});

function makeChannel(overrides: Partial<Channel> = {}): Channel {
  return {
    id: "ch-1",
    roomId: "room-1",
    name: "default",
    description: "",
    isDefault: true,
    workingPath: "D:/work/conflua",
    status: "active",
    workspaceKind: "existing",
    createdAt: "2026-12-17T00:00:00Z",
    ...overrides,
  };
}

function makeMessage(seq: number, overrides: Partial<RoomMessage> = {}): RoomMessage {
  return {
    id: `msg-${seq}`,
    publicationId: `pub-${seq}`,
    seq,
    senderId: "human-1",
    senderName: "Human",
    content: `Hello #${seq}`,
    mentionedMemberIds: [],
    recipientIds: [],
    groupMentions: [],
    replyToMessageId: null,
    deliveries: [],
    createdAt: "2026-12-17T02:00:00Z",
    ...overrides,
  };
}

function makeMembers(): Member[] {
  return [
    {
      id: "human-1",
      name: "You",
      kind: "human",
      sessionId: null,
      initials: "Y",
      presence: "available",
      activity: "",
      activitySource: "",
      observedAt: null,
      deletedAt: null,
    },
    {
      id: "agent-1",
      name: "Coder",
      kind: "agent",
      sessionId: "sess-1",
      initials: "C",
      presence: "available",
      activity: "",
      activitySource: "",
      observedAt: null,
      deletedAt: null,
    },
  ];
}

function setupInteractions(options?: {
  send?: ReturnType<typeof vi.fn>;
  getLastError?: ReturnType<typeof vi.fn>;
}) {
  const pinia = createPinia();
  setActivePinia(pinia);

  const roomsStore = useRoomsStore(pinia);
  const preferencesStore = usePreferencesStore(pinia);
  preferencesStore.userName = "Alex";

  const currentRoomId = ref<string | undefined>("room-1");
  const currentChannelId = ref<string | undefined>("ch-1");
  const active = ref(true);
  const mobile = ref(false);
  const sending = ref(false);
  const drafts = ref<Record<string, MessageDraft>>({
    "room-1:ch-1": { content: "Pending message", mentionedMemberIds: ["agent-1"] },
  });
  const replyTo = ref<RoomMessage>();
  const members = makeMembers();

  const snapshot = computed<RoomSnapshot | undefined>(() =>
    currentRoomId.value && currentChannelId.value
      ? {
          room: {
            id: "room-1",
            name: "Conflua",
            workspacePath: "D:/work/conflua",
            rawWorkspacePath: "D:\\work\\conflua",
            description: "",
          },
          channels: [makeChannel()],
          members,
          groups: [],
          sessions: [],
          messages: [makeMessage(1)],
          hasMore: false,
          nextBeforeSeq: null,
          hasNewer: false,
          eventId: 1,
          summary: {
            totalMessages: 1,
            queuedCount: 0,
            receivedCount: 0,
            pendingCount: 0,
            submittingCount: 0,
            rejectedCount: 0,
            unknownCount: 0,
          },
        }
      : undefined,
  );

  const requestScope = computed(() =>
    currentRoomId.value && currentChannelId.value
      ? `${currentRoomId.value}:${currentChannelId.value}`
      : undefined,
  );
  const visibleMessages = computed(() => snapshot.value?.messages ?? []);
  const roomPanel = useRoomPanel(() => visibleMessages.value);

  const sendMock = options?.send ?? vi.fn();
  const getLastErrorMock = options?.getLastError ?? vi.fn(() => null);
  const loadRoomMock = vi.fn().mockResolvedValue(true);

  let interactions!: ReturnType<typeof useRoomInteractions>;
  const Harness = defineComponent({
    setup() {
      interactions = useRoomInteractions({
        routeChannelId: () => currentChannelId.value,
        active,
        mobile,
        currentRoomId,
        currentChannelId,
        snapshot,
        isArchivedChannel: computed(() => false),
        composerScope: computed(() => requestScope.value ?? ""),
        requestScope,
        activeAgents: computed(() => members.filter((m) => m.kind === "agent")),
        activeMembers: computed(() => members),
        visibleMessages,
        queueMessages: ref([]),
        drafts,
        sending,
        replyTo,
        composer: ref<InstanceType<typeof RoomComposer> | undefined>(),
        dialogsHost: ref<InstanceType<typeof RoomDialogsHost> | undefined>(),
        timeline: ref<InstanceType<typeof MessageTimeline> | undefined>({
          scrollToEnd: vi.fn(),
          scrollToMessage: vi.fn(),
          capturePosition: () => undefined,
          restorePosition: () => undefined,
        } as unknown as InstanceType<typeof MessageTimeline>),
        composerFocus: {
          clear: vi.fn(),
          focusInChat: vi.fn(),
        } as unknown as ReturnType<typeof useComposerFocus>,
        roomPanel,
        search: {
          keyword: ref(""),
          searchOpen: ref(false),
          closeResults: vi.fn(),
          resetSearch: vi.fn(),
        } as unknown as ReturnType<typeof useRoomSearch>,
        dataSync: {
          loading: ref(false),
          loadError: ref(null),
          messagesCurrent: computed(() => true),
          loadedQueryKey: ref("q"),
          loadRoom: loadRoomMock,
          selectChannel: vi.fn(),
        } as unknown as ReturnType<typeof useRoomDataSync>,
        mutations: {
          clearing: ref(false),
        } as unknown as ReturnType<typeof useRoomResourceMutations>,
        publication: {
          send: sendMock as unknown as (
            roomId: string,
            channelId: string,
            draft: MessageDraft,
            snapshot: string,
          ) => Promise<RoomMessage | undefined>,
          getLastError: getLastErrorMock,
        },
        withoutMainTabPersist: (fn) => fn(),
        isMainTabPersistSuspended: () => false,
        saveMainTab: vi.fn(),
      });
      return () => null;
    },
  });

  const container: MockNode = { tag: "root", parent: null, children: [] };
  const app = testRenderer.createApp({ render: () => h(Harness) });
  app.provide(ssrContextKey, { modules: new Set() });
  app.use(pinia);
  app.use(createAppI18n("zh-CN"));
  app.mount(container);

  return {
    app,
    interactions,
    roomsStore,
    toasts: useToastsStore(pinia),
    currentRoomId,
    currentChannelId,
    drafts,
    sendMock,
    getLastErrorMock,
  };
}

describe("useRoomInteractions polish features", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
    copyTextMock.mockReset();
    copyTextMock.mockResolvedValue(undefined);
    fetchRoomMessagesMock.mockReset();
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("tracks sendFailure on failed publish, retries idempotently, and clears on dismiss or channel switch", async () => {
    const sendMock = vi
      .fn()
      .mockResolvedValueOnce(undefined)
      .mockResolvedValueOnce(makeMessage(2))
      .mockResolvedValueOnce(undefined);
    const getLastErrorMock = vi
      .fn()
      .mockReturnValueOnce({ key: "errors.network_error" })
      .mockReturnValueOnce(null);

    const h = setupInteractions({ send: sendMock, getLastError: getLastErrorMock });
    const draft: MessageDraft = { content: "Pending message", mentionedMemberIds: ["agent-1"] };

    // First send fails -> sendFailure recorded with publication error
    await h.interactions.sendMessage(draft);
    expect(h.interactions.sendFailure.value).toMatchObject({
      scope: "room-1:ch-1",
      draft,
      error: { key: "errors.network_error" },
    });

    // Retry succeeds -> sendFailure cleared and success toast shown
    await h.interactions.retryFailedSend();
    expect(sendMock).toHaveBeenCalledTimes(2);
    expect(sendMock.mock.calls[1][2]).toEqual(draft);
    expect(h.interactions.sendFailure.value).toBeNull();
    expect(h.toasts.items.at(-1)?.message.key).toBe("notice.published");

    // Second failure with null getLastError falls back to composer.sendFailed, then dismiss clears
    await h.interactions.sendMessage(draft);
    expect(h.interactions.sendFailure.value?.error).toEqual({ key: "composer.sendFailed" });
    h.interactions.dismissSendFailure();
    expect(h.interactions.sendFailure.value).toBeNull();

    // Channel switch clears sendFailure automatically
    sendMock.mockResolvedValueOnce(undefined);
    await h.interactions.sendMessage(draft);
    expect(h.interactions.sendFailure.value).not.toBeNull();
    h.currentChannelId.value = "ch-2";
    await nextTick();
    expect(h.interactions.sendFailure.value).toBeNull();

    h.app.unmount();
  });

  it("copies message deep links for local and GATE remote modes and handles copy failure", async () => {
    vi.stubGlobal("window", { location: { origin: "https://conflua.example.com" } });
    const h = setupInteractions();
    const msg = makeMessage(12);

    await h.interactions.copyMessageLink(msg);
    expect(copyTextMock).toHaveBeenCalledWith("https://conflua.example.com/channel/ch-1?seq=12");
    expect(h.toasts.items.at(-1)?.message.key).toBe("notice.linkCopied");

    // GATE mode includes ?device=...
    enableRemoteMode("pc-gate-01");
    await h.interactions.copyMessageLink(msg);
    expect(copyTextMock).toHaveBeenLastCalledWith(
      "https://conflua.example.com/channel/ch-1?seq=12&device=pc-gate-01",
    );

    // Copy error triggers notice.copyFailed
    copyTextMock.mockRejectedValueOnce(new Error("clipboard denied"));
    await h.interactions.copyMessageLink(msg);
    expect(h.toasts.items.at(-1)?.message.key).toBe("notice.copyFailed");

    h.app.unmount();
  });

  it("exports channel Markdown with reentrancy guard, empty state handling, and error toast", async () => {
    const h = setupInteractions();
    const channel = makeChannel();

    // 1. Empty channel shows exportEmpty toast
    fetchRoomMessagesMock.mockResolvedValueOnce({ messages: [], hasMore: false });
    await h.interactions.exportChannelMarkdown(channel);
    expect(h.toasts.items.at(-1)?.message.key).toBe("notice.exportEmpty");
    expect(h.interactions.exportingChannelId.value).toBeNull();

    // 2. Non-empty channel exports Markdown and enforces reentrancy lock
    const clickedAnchors: Array<{ download: string; href: string }> = [];
    const anchorEl = {
      href: "",
      download: "",
      style: { display: "" },
      click: vi.fn(() => {
        clickedAnchors.push({ download: anchorEl.download, href: anchorEl.href });
      }),
      remove: vi.fn(),
    };
    vi.stubGlobal("document", {
      body: { appendChild: vi.fn() },
      createElement: () => anchorEl,
    });
    const createObjectURL = vi.fn(() => "blob:mock-md");
    const revokeObjectURL = vi.fn();
    vi.stubGlobal("URL", { createObjectURL, revokeObjectURL });

    let resolvePage!: (value: { messages: RoomMessage[]; hasMore: boolean }) => void;
    fetchRoomMessagesMock.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolvePage = resolve;
        }),
    );

    const firstExport = h.interactions.exportChannelMarkdown(channel);
    expect(h.interactions.exportingChannelId.value).toBe("ch-1");

    // Reentrant call while first is pending is ignored
    await h.interactions.exportChannelMarkdown(channel);
    expect(fetchRoomMessagesMock).toHaveBeenCalledTimes(2);

    resolvePage({
      messages: [makeMessage(1, { content: "Export body" })],
      hasMore: false,
    });
    await firstExport;

    expect(createObjectURL).toHaveBeenCalledOnce();
    expect(revokeObjectURL).toHaveBeenCalledWith("blob:mock-md");
    expect(clickedAnchors[0]?.download).toMatch(/^Conflua-default-\d{8}\.md$/);
    expect(h.toasts.items.at(-1)?.message.key).toBe("notice.exported");
    expect(h.interactions.exportingChannelId.value).toBeNull();

    // 3. Error during fetch triggers exportFailed toast and releases lock
    fetchRoomMessagesMock.mockRejectedValueOnce(new Error("network error"));
    await h.interactions.exportChannelMarkdown(channel);
    expect(h.toasts.items.at(-1)?.message.key).toBe("notice.exportFailed");
    expect(h.interactions.exportingChannelId.value).toBeNull();

    // 4. Single-message Markdown export handles empty content, download, and failure
    h.interactions.exportMessageMarkdown(makeMessage(7, { content: "   " }));
    expect(h.toasts.items.at(-1)?.message.key).toBe("notice.exportEmpty");

    h.interactions.exportMessageMarkdown(makeMessage(7, { content: "# Summary\n\nDone" }));
    expect(clickedAnchors.at(-1)?.download).toMatch(/^Conflua-ch-1-msg-7-\d{8}\.md$/);
    expect(h.toasts.items.at(-1)?.message.key).toBe("notice.exported");

    vi.stubGlobal("document", undefined);
    h.interactions.exportMessageMarkdown(makeMessage(7, { content: "# Summary" }));
    expect(h.toasts.items.at(-1)?.message.key).toBe("notice.exportFailed");

    h.app.unmount();
  });
});
