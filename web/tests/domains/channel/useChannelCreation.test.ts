import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, nextTick } from "vue";

import { useChannelCreation } from "@/domains/channel/useChannelCreation";
import { ApiClientError } from "@/services/api";
import type { Channel, RoomWorktreeContext } from "@/services/channelApi";
import {
  createChannel,
  fetchChannel,
  fetchRoomWorktreeContext,
  issueChannelId,
} from "@/services/channelApi";

const SOURCE_CHANNEL_ID = "0000000000123";
const ISSUED_CHANNEL_ID = "0000000000124";

vi.mock("@/services/channelApi", () => ({
  archiveChannel: vi.fn(),
  createChannel: vi.fn(),
  deleteChannel: vi.fn(),
  fetchChannel: vi.fn(),
  fetchChannels: vi.fn(),
  fetchRoomWorktreeContext: vi.fn(),
  issueChannelId: vi.fn(),
}));

function channel(id: string, worktree = false): Channel {
  return {
    id,
    roomId: "room-1",
    name: "API",
    description: "Backend work",
    workingPath: "D:/work/conflua",
    isDefault: false,
    status: "active",
    workspaceKind: worktree ? "worktree" : "existing",
    createdAt: null,
  };
}

describe("channel creation", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    setActivePinia(createPinia());
    vi.mocked(issueChannelId).mockResolvedValue(ISSUED_CHANNEL_ID);
    vi.mocked(createChannel).mockImplementation(async (_room, request) =>
      channel(request.channelId, request.useWorktree),
    );
    vi.mocked(fetchRoomWorktreeContext).mockResolvedValue({
      isGitRepo: true,
      isRepositoryRoot: true,
      currentBranch: "develop",
      headCommit: "8b5c02f123",
      headShortCommit: "8b5c02f",
      branches: ["develop", "master"],
      errorCode: null,
    });
  });

  it("issues the ID before creating once with that exact ID and no worktree by default", async () => {
    const creation = useChannelCreation(
      () => "room-1",
      () => SOURCE_CHANNEL_ID,
    );
    creation.name.value = " API ";
    creation.description.value = " Backend work ";

    expect(creation.useWorktree.value).toBe(false);
    expect(await creation.submit()).toBe(true);
    expect(issueChannelId).toHaveBeenCalledOnce();
    expect(issueChannelId).toHaveBeenCalledWith("room-1");
    expect(vi.mocked(issueChannelId).mock.invocationCallOrder[0]).toBeLessThan(
      vi.mocked(createChannel).mock.invocationCallOrder[0],
    );
    expect(createChannel).toHaveBeenCalledOnce();
    expect(createChannel).toHaveBeenCalledWith("room-1", {
      name: "API",
      description: "Backend work",
      channelId: ISSUED_CHANNEL_ID,
      useWorktree: false,
    });
  });

  it("creates a worktree channel without a base override", async () => {
    const creation = useChannelCreation(
      () => "room-1",
      () => SOURCE_CHANNEL_ID,
    );
    creation.name.value = "API";
    creation.useWorktree.value = true;
    creation.worktreeName.value = " AI-MCP ";

    expect(await creation.submit()).toBe(true);
    expect(createChannel).toHaveBeenCalledOnce();
    expect(createChannel).toHaveBeenCalledWith("room-1", {
      name: "API",
      description: "",
      channelId: creation.channelId.value,
      useWorktree: true,
      worktreeName: "ai-mcp",
    });
  });

  it("returns a rejected request to the form", async () => {
    vi.mocked(createChannel).mockRejectedValue(
      new ApiClientError("Name conflict", "http_error", {
        code: "channel_name_conflict",
        status: 409,
      }),
    );
    const creation = useChannelCreation(
      () => "room-1",
      () => SOURCE_CHANNEL_ID,
    );
    creation.name.value = "API";

    expect(await creation.submit()).toBe(false);
    expect(creation.step.value).toBe("form");
    expect(creation.busy.value).toBe(false);
    expect(creation.error.value).toBe("errors.channel_name_conflict");
  });

  it("keeps uncertain worktree 409 outcomes in unknown state to avoid duplicate worktrees", async () => {
    const saved = new Map<string, string>();
    const storage = {
      getItem: (key: string) => saved.get(key) ?? null,
      setItem: (key: string, value: string) => saved.set(key, value),
      removeItem: (key: string) => saved.delete(key),
    };
    vi.mocked(createChannel).mockRejectedValue(
      new ApiClientError("Git timeout", "http_error", {
        code: "worktree_operation_uncertain",
        status: 409,
      }),
    );
    const creation = useChannelCreation(
      () => "room-1",
      () => SOURCE_CHANNEL_ID,
      storage,
    );
    creation.name.value = "API";
    creation.useWorktree.value = true;

    expect(await creation.submit()).toBe(false);
    expect(creation.step.value).toBe("unknown");
    expect(creation.error.value).toBe("errors.worktree_operation_uncertain");
    expect(saved.size).toBe(1);
    expect(await creation.submit()).toBe(false);
    expect(createChannel).toHaveBeenCalledOnce();
  });

  it("restores an unknown request and looks up the same ID without sending another create", async () => {
    const saved = new Map<string, string>();
    const storage = {
      getItem: (key: string) => saved.get(key) ?? null,
      setItem: (key: string, value: string) => saved.set(key, value),
      removeItem: (key: string) => saved.delete(key),
    };
    vi.mocked(createChannel).mockRejectedValue(new Error("timeout"));
    const first = useChannelCreation(
      () => "room-1",
      () => SOURCE_CHANNEL_ID,
      storage,
    );
    first.name.value = "API";
    first.description.value = "Backend work";
    expect(await first.submit()).toBe(false);
    expect(first.error.value).toBe("errors.channelCreate");
    const channelId = first.channelId.value!;

    setActivePinia(createPinia());
    const restored = useChannelCreation(
      () => "room-1",
      () => SOURCE_CHANNEL_ID,
      storage,
    );
    expect(restored.step.value).toBe("unknown");
    expect(restored.description.value).toBe("Backend work");
    expect(restored.channelId.value).toBe(channelId);
    expect(await restored.submit()).toBe(false);
    expect(createChannel).toHaveBeenCalledOnce();
    expect(
      useChannelCreation(
        () => "room-2",
        () => SOURCE_CHANNEL_ID,
        storage,
      ).step.value,
    ).toBe("form");
    expect(
      useChannelCreation(
        () => "room-1",
        () => "channel-other",
        storage,
      ).step.value,
    ).toBe("form");

    vi.mocked(fetchChannel).mockResolvedValue(channel(channelId));
    expect(await restored.lookup(channelId)).toBe(true);
    expect(fetchChannel).toHaveBeenCalledWith("room-1", channelId);
    expect(issueChannelId).toHaveBeenCalledOnce();
    expect(createChannel).toHaveBeenCalledOnce();
    expect(saved.size).toBe(0);
  });

  it("lazy-loads worktree context only when enabled and fills default branch without overwriting user input", async () => {
    let resolveContext!: (value: RoomWorktreeContext) => void;
    vi.mocked(fetchRoomWorktreeContext).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveContext = resolve;
        }),
    );

    const scope = effectScope();
    try {
      const creation = scope.run(() =>
        useChannelCreation(
          () => "room-1",
          () => SOURCE_CHANNEL_ID,
        ),
      )!;
      await nextTick();
      expect(fetchRoomWorktreeContext).not.toHaveBeenCalled();

      creation.useWorktree.value = true;
      await nextTick();
      expect(fetchRoomWorktreeContext).toHaveBeenCalledOnce();
      expect(fetchRoomWorktreeContext).toHaveBeenCalledWith("room-1", expect.any(AbortSignal));
      expect(creation.worktreeContextLoading.value).toBe(true);

      // Simulate user editing baseBranch before lazy load resolves.
      creation.baseBranch.value = " release/2.0 ";
      expect(creation.baseBranchTouched.value).toBe(true);

      resolveContext({
        isGitRepo: true,
        isRepositoryRoot: true,
        currentBranch: "develop",
        headCommit: "8b5c02f123",
        headShortCommit: "8b5c02f",
        branches: ["develop", "release/2.0"],
        errorCode: null,
      });
      await Promise.resolve();
      await nextTick();

      expect(creation.worktreeContextLoading.value).toBe(false);
      expect(creation.baseBranch.value).toBe(" release/2.0 ");

      creation.name.value = "Release";
      expect(await creation.submit()).toBe(true);
      expect(createChannel).toHaveBeenLastCalledWith("room-1", {
        name: "Release",
        description: "",
        channelId: ISSUED_CHANNEL_ID,
        useWorktree: true,
        baseBranch: "release/2.0",
      });
    } finally {
      scope.stop();
    }
  });

  it("auto-fills detached HEAD short commit and preserves restored baseBranch on unknown draft without lazy overwrite", async () => {
    const saved = new Map<string, string>();
    const storage = {
      getItem: (key: string) => saved.get(key) ?? null,
      setItem: (key: string, value: string) => saved.set(key, value),
      removeItem: (key: string) => saved.delete(key),
    };
    vi.mocked(fetchRoomWorktreeContext).mockResolvedValueOnce({
      isGitRepo: true,
      isRepositoryRoot: true,
      currentBranch: null,
      headCommit: "8b5c02f123456",
      headShortCommit: "8b5c02f",
      branches: ["develop", "master"],
      errorCode: null,
    });
    vi.mocked(createChannel).mockRejectedValueOnce(new Error("timeout"));

    const scope = effectScope();
    try {
      const first = scope.run(() =>
        useChannelCreation(
          () => "room-1",
          () => SOURCE_CHANNEL_ID,
          storage,
        ),
      )!;
      first.useWorktree.value = true;
      await nextTick();
      await Promise.resolve();
      await nextTick();

      expect(first.baseBranch.value).toBe("8b5c02f");
      expect(first.baseBranchTouched.value).toBe(false);

      first.name.value = "Hotfix";
      first.baseBranch.value = "origin/release";
      expect(await first.submit()).toBe(false);
      expect(first.step.value).toBe("unknown");

      vi.mocked(fetchRoomWorktreeContext).mockClear();
      const restored = scope.run(() =>
        useChannelCreation(
          () => "room-1",
          () => SOURCE_CHANNEL_ID,
          storage,
        ),
      )!;
      await nextTick();
      await Promise.resolve();

      expect(restored.step.value).toBe("unknown");
      expect(restored.useWorktree.value).toBe(true);
      expect(restored.baseBranch.value).toBe("origin/release");
      expect(fetchRoomWorktreeContext).not.toHaveBeenCalled();
    } finally {
      scope.stop();
    }
  });
});
