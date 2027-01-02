import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { computed, ref } from "vue";

import { ApiClientError } from "@/services/api";
import type { Channel } from "@/services/channelApi";

const { createChannelMock, issueChannelIdMock, updateChannelMock } = vi.hoisted(() => ({
  createChannelMock: vi.fn(),
  issueChannelIdMock: vi.fn(),
  updateChannelMock: vi.fn(),
}));

vi.mock("@/services/channelApi", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    createChannel: createChannelMock,
    issueChannelId: issueChannelIdMock,
    updateChannel: updateChannelMock,
  };
});

import { useChannelMutations } from "@/domains/room/useChannelMutations";
import type { useMessageQueue } from "@/domains/room/useMessageQueue";
import type { useRoomDataSync } from "@/domains/room/useRoomDataSync";
import { useRoomPanel, type RoomMainTab } from "@/domains/room/useRoomPanel";
import type { MessageDescriptor } from "@/i18n";
import { roomCacheKey } from "@/services/cacheKeys";
import { useChannelsStore } from "@/stores/channels";
import { useToastsStore } from "@/stores/toasts";

function makeChannel(overrides: Partial<Channel> = {}): Channel {
  return {
    id: "ch-default",
    roomId: "room-1",
    name: "默认",
    description: "",
    workingPath: "D:/work/conflua",
    isDefault: false,
    status: "active",
    workspaceKind: "existing",
    createdAt: null,
    ...overrides,
  };
}

function createHarness(options: { mobile?: boolean; baseName?: string } = {}) {
  const mobile = ref(options.mobile ?? false);
  const currentRoomId = ref<string | undefined>("room-1");
  const currentChannelId = ref<string | undefined>("ch-default");
  const activeMainTab = ref<RoomMainTab>(options.mobile ? "channels" : "chat");
  const sending = ref(false);
  const saving = ref(false);
  const setupError = ref<MessageDescriptor | null>(null);
  const roomPanel = useRoomPanel(() => [], activeMainTab.value);
  const selectChannel = vi.fn(async (channelId: string) => {
    currentChannelId.value = channelId;
  });
  const onChannelCreated = vi.fn();

  const mutations = useChannelMutations({
    mobile,
    currentRoomId,
    currentChannelId,
    snapshot: computed(() => undefined),
    currentChannel: computed(() => undefined),
    sending,
    saving,
    setupError,
    activeMainTab,
    roomPanel,
    messageQueue: {
      cancel: vi.fn(),
      reset: vi.fn(),
      refresh: vi.fn(),
    } as unknown as ReturnType<typeof useMessageQueue>,
    queueCursor: {
      reset: vi.fn(),
    } as unknown as ReturnType<ReturnType<typeof useMessageQueue>["followEvents"]>,
    dataSync: {
      selectChannel,
      loadRoom: vi.fn(),
      cancelQueries: vi.fn(() => 0),
      getLoadVersion: vi.fn(() => 0),
      startEvents: vi.fn(),
      loadedQueryKey: ref<string | undefined>(),
      currentQueryKey: computed(() => ""),
      loadError: ref(null),
    } as unknown as ReturnType<typeof useRoomDataSync>,
    withoutMainTabPersist: (fn) => fn(),
    resetSearch: vi.fn(),
    cancelReply: vi.fn(),
    saveSetup: vi.fn(async () => {}),
    defaultNewChannelName: () => options.baseName ?? "新频道",
    onChannelCreated,
  });

  return {
    mutations,
    mobile,
    currentRoomId,
    currentChannelId,
    activeMainTab,
    selectChannel,
    onChannelCreated,
  };
}

describe("useChannelMutations quickCreateChannel & inline rename", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    createChannelMock.mockReset();
    issueChannelIdMock.mockReset();
    updateChannelMock.mockReset();
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it("immediately creates a channel with generated name and empty description, enters inline rename, and keeps current mobile tab", async () => {
    const channelsStore = useChannelsStore();
    const existingDefault = makeChannel({ id: "ch-default", name: "默认", isDefault: true });
    const existingFirst = makeChannel({ id: "ch-1", name: "新频道 1" });
    channelsStore.byRoom[roomCacheKey("room-1", "channels")] = [existingDefault, existingFirst];

    issueChannelIdMock.mockResolvedValue("ch-2");
    createChannelMock.mockImplementation(async (_roomId: string, req) =>
      makeChannel({
        id: req.channelId,
        name: req.name,
        description: req.description,
      }),
    );

    const { mutations, activeMainTab, selectChannel, onChannelCreated } = createHarness({
      mobile: true,
      baseName: "新频道",
    });

    await mutations.quickCreateChannel();

    expect(issueChannelIdMock).toHaveBeenCalledWith("room-1");
    expect(createChannelMock).toHaveBeenCalledWith("room-1", {
      name: "新频道 2",
      description: "",
      channelId: "ch-2",
      useWorktree: false,
    });
    expect(mutations.channelCreateOpen.value).toBe(false);
    expect(mutations.inlineRenamingChannelId.value).toBe("ch-2");
    expect(onChannelCreated).toHaveBeenCalledWith("ch-2");
    expect(selectChannel).toHaveBeenCalledWith("ch-2");
    // Mobile stays on channels tab so the newly added node stays visible for inline rename
    expect(activeMainTab.value).toBe("channels");
  });

  it("retries with the next numeric suffix when the backend reports channel_name_conflict", async () => {
    const channelsStore = useChannelsStore();
    channelsStore.byRoom[roomCacheKey("room-1", "channels")] = [
      makeChannel({ id: "ch-default", name: "Default", isDefault: true }),
    ];

    issueChannelIdMock.mockResolvedValue("ch-new");
    createChannelMock
      .mockRejectedValueOnce(
        new ApiClientError("Conflict", "http_error", {
          status: 409,
          code: "channel_name_conflict",
        }),
      )
      .mockResolvedValueOnce(makeChannel({ id: "ch-new", name: "New channel 2", description: "" }));

    const { mutations } = createHarness({ baseName: "New channel" });

    await mutations.quickCreateChannel();

    expect(createChannelMock).toHaveBeenNthCalledWith(1, "room-1", {
      name: "New channel 1",
      description: "",
      channelId: "ch-new",
      useWorktree: false,
    });
    expect(createChannelMock).toHaveBeenNthCalledWith(2, "room-1", {
      name: "New channel 2",
      description: "",
      channelId: "ch-new",
      useWorktree: false,
    });
    expect(mutations.inlineRenamingChannelId.value).toBe("ch-new");
  });

  it("handles inline rename commit, no-op/blank cancel, Enter failure retry, Blur failure dismiss, and keeps editChannel/openChannelCreate intact", async () => {
    const channelsStore = useChannelsStore();
    const toasts = useToastsStore();
    const ch = makeChannel({ id: "ch-2", name: "新频道 1", description: "" });
    channelsStore.byRoom[roomCacheKey("room-1", "channels")] = [ch];

    const { mutations } = createHarness();
    mutations.inlineRenamingChannelId.value = ch.id;

    // 1. Blank or unchanged name exits inline rename with zero API calls
    await mutations.commitInlineRename({ channel: ch, name: "   ", source: "enter" });
    expect(updateChannelMock).not.toHaveBeenCalled();
    expect(mutations.inlineRenamingChannelId.value).toBeUndefined();

    mutations.inlineRenamingChannelId.value = ch.id;
    await mutations.commitInlineRename({ channel: ch, name: "新频道 1", source: "blur" });
    expect(updateChannelMock).not.toHaveBeenCalled();
    expect(mutations.inlineRenamingChannelId.value).toBeUndefined();

    // 2. Enter save failure keeps inlineRenamingChannelId active and shows toast
    mutations.inlineRenamingChannelId.value = ch.id;
    updateChannelMock.mockRejectedValueOnce(
      new ApiClientError("Conflict", "http_error", {
        status: 409,
        code: "channel_name_conflict",
      }),
    );
    await mutations.commitInlineRename({ channel: ch, name: "已存在", source: "enter" });
    expect(mutations.inlineRenamingChannelId.value).toBe(ch.id);
    expect(mutations.inlineRenameSaving.value).toBe(false);
    expect(toasts.items.length).toBeGreaterThan(0);

    // 3. Blur save failure shows toast and dismisses inline rename without stealing focus back
    updateChannelMock.mockRejectedValueOnce(
      new ApiClientError("Conflict", "http_error", {
        status: 409,
        code: "channel_name_conflict",
      }),
    );
    await mutations.commitInlineRename({ channel: ch, name: "已存在", source: "blur" });
    expect(mutations.inlineRenamingChannelId.value).toBeUndefined();

    // 4. Successful rename updates store and closes inline rename
    mutations.inlineRenamingChannelId.value = ch.id;
    updateChannelMock.mockResolvedValueOnce({ ...ch, name: "需求评审" });
    await mutations.commitInlineRename({ channel: ch, name: " 需求评审 ", source: "enter" });
    expect(updateChannelMock).toHaveBeenCalledWith("room-1", "ch-2", {
      name: "需求评审",
      description: "",
    });
    expect(channelsStore.channel("room-1", "ch-2")?.name).toBe("需求评审");
    expect(mutations.inlineRenamingChannelId.value).toBeUndefined();

    // 5. Existing channel edit dialog and worktree prefill create dialog remain intact
    mutations.inlineRenamingChannelId.value = ch.id;
    mutations.editChannel(ch);
    expect(mutations.editingChannel.value).toEqual(ch);
    expect(mutations.inlineRenamingChannelId.value).toBeUndefined();

    mutations.openChannelCreate({ useWorktree: true, baseBranch: "main" });
    expect(mutations.channelCreateOpen.value).toBe(true);
    expect(mutations.channelCreatePrefill.value).toEqual({
      useWorktree: true,
      baseBranch: "main",
    });
  });
});
