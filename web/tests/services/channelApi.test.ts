import type { AxiosAdapter, InternalAxiosRequestConfig } from "axios";
import { afterEach, describe, expect, it, vi } from "vitest";

import { HTTP_TIMEOUT_MS, apiClient } from "@/services/api";
import {
  archiveChannel,
  createChannel,
  deleteChannel,
  fetchArchivedChannels,
  fetchChannel,
  fetchChannelMessageHeadsSummary,
  fetchChannels,
  fetchRoomWorktreeContext,
  fetchWorktreeRemovalPreview,
  issueChannelId,
  patchChannelReadCursors,
  unarchiveChannel,
  updateChannel,
} from "@/services/channelApi";

describe("channel API", () => {
  const originalAdapter = apiClient.defaults.adapter;

  afterEach(() => {
    apiClient.defaults.adapter = originalAdapter;
  });

  it("issues a channel ID with a bodyless POST at the room's issue-id endpoint", async () => {
    const channelId = "0000000000124";
    const adapter = vi.fn(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: { channelId },
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "OK",
    }));
    apiClient.defaults.adapter = adapter as AxiosAdapter;

    await expect(issueChannelId("0000000000122")).resolves.toBe(channelId);

    expect(adapter).toHaveBeenCalledOnce();
    expect(adapter).toHaveBeenCalledWith(
      expect.objectContaining({
        method: "post",
        url: "/api/room/0000000000122/channel/issue-id",
        data: undefined,
      }),
    );
  });

  it("updates only metadata at an escaped channel URL", async () => {
    const request = { name: "API", description: "Backend" };
    const adapter = vi.fn(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: { id: "channel/api", ...request },
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "OK",
    }));
    apiClient.defaults.adapter = adapter as AxiosAdapter;
    await expect(updateChannel("room/one", "channel/api", request)).resolves.toMatchObject(request);
    expect(adapter).toHaveBeenCalledWith(
      expect.objectContaining({
        method: "patch",
        url: "/api/channel/channel%2Fapi",
        data: JSON.stringify(request),
      }),
    );
  });

  it("deletes an escaped channel identity with close_session query and accepts an empty 204 response", async () => {
    const adapter = vi.fn(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: "",
      headers: {},
      status: 204,
      statusText: "No Content",
    }));
    apiClient.defaults.adapter = adapter as AxiosAdapter;

    await expect(deleteChannel("room/one", "channel/api")).resolves.toBeUndefined();

    expect(adapter).toHaveBeenCalledWith(
      expect.objectContaining({
        method: "delete",
        url: "/api/channel/channel%2Fapi",
        params: { close_session: true },
      }),
    );

    await expect(
      deleteChannel("room/one", "channel/api", { closeSession: false }),
    ).resolves.toBeUndefined();

    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "delete",
        url: "/api/channel/channel%2Fapi",
        params: { close_session: false },
      }),
    );

    await expect(
      deleteChannel("room/one", "channel/api", {
        closeSession: false,
        removeWorktree: true,
        deleteBranch: true,
        forceDeleteBranch: true,
      }),
    ).resolves.toBeUndefined();

    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "delete",
        url: "/api/channel/channel%2Fapi",
        params: {
          close_session: false,
          remove_worktree: true,
          delete_branch: true,
          force_delete_branch: true,
        },
        timeout: HTTP_TIMEOUT_MS.batchRuntime,
      }),
    );
  });

  it("fetches room worktree context and channel worktree removal preview with escaped IDs", async () => {
    const context = {
      isGitRepo: true,
      isRepositoryRoot: true,
      currentBranch: "develop",
      headCommit: "8b5c02f123",
      headShortCommit: "8b5c02f",
      branches: ["develop", "master", "origin/develop"],
      errorCode: null,
    };
    const preview = {
      channelId: "ch/wt",
      workingPath: "D:/work/conflua-ai-mcp",
      branch: "conflua/ai-mcp",
      baseBranch: "develop",
      baseCommit: "8b5c02f123",
      directoryExists: true,
      isValidWorktree: true,
      isDirty: false,
      uncommittedChangesCount: 0,
      currentBranch: "conflua/ai-mcp",
      branchMatchesChannel: true,
      branchExists: true,
      branchCheckedOutElsewhere: false,
      unmergedCommitCount: 0,
      isBranchMergedOrUnchanged: true,
      canRemoveWorktree: true,
      worktreeBlockReason: null,
      canDeleteBranch: true,
      requiresForceDeleteBranch: false,
      branchBlockReason: null,
    };
    const adapter = vi.fn(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: config.url?.includes("worktree-context") ? context : preview,
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "OK",
    }));
    apiClient.defaults.adapter = adapter as AxiosAdapter;
    const controller = new AbortController();

    await expect(fetchRoomWorktreeContext("room/one", controller.signal)).resolves.toEqual(context);
    expect(adapter).toHaveBeenCalledWith(
      expect.objectContaining({
        method: "get",
        url: "/api/room/room%2Fone/worktree-context",
        signal: controller.signal,
        timeout: HTTP_TIMEOUT_MS.fast,
      }),
    );

    await expect(fetchWorktreeRemovalPreview("ch/wt", controller.signal)).resolves.toEqual(preview);
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "get",
        url: "/api/channel/ch%2Fwt/worktree-removal-preview",
        signal: controller.signal,
        timeout: HTTP_TIMEOUT_MS.fast,
      }),
    );
  });

  it("sends the final name and optional closeSession in the archive POST", async () => {
    const name = "Finished API";
    const adapter = vi.fn(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: { id: "channel/api", name, status: "archived" },
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "OK",
    }));
    apiClient.defaults.adapter = adapter as AxiosAdapter;

    await expect(archiveChannel("room/one", "channel/api", name)).resolves.toMatchObject({
      id: "channel/api",
      name,
      status: "archived",
    });
    expect(adapter).toHaveBeenCalledWith(
      expect.objectContaining({
        method: "post",
        url: "/api/channel/channel%2Fapi/archive",
        data: JSON.stringify({ name }),
      }),
    );

    await expect(
      archiveChannel("room/one", "channel/api", name, { closeSession: false }),
    ).resolves.toMatchObject({
      id: "channel/api",
      name,
      status: "archived",
    });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "post",
        url: "/api/channel/channel%2Fapi/archive",
        data: JSON.stringify({ name, closeSession: false }),
      }),
    );
  });

  it("parses X-Conflua-Active-Agents header and optional seenSeq on channel-message-heads summary", async () => {
    const adapter = vi.fn(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: [{ roomId: "r1", channelId: "c1", latestSeq: 5, seenSeq: 2 }],
      headers: {
        "content-type": "application/json",
        "x-conflua-active-agents": "0",
      },
      status: 200,
      statusText: "OK",
    }));
    apiClient.defaults.adapter = adapter as AxiosAdapter;

    const controller = new AbortController();
    await expect(fetchChannelMessageHeadsSummary(controller.signal)).resolves.toEqual({
      heads: [{ roomId: "r1", channelId: "c1", latestSeq: 5, seenSeq: 2 }],
      hasActiveAgents: false,
    });
  });

  it("patches channel read cursors in a batch and skips empty payloads", async () => {
    const cursors = [
      { roomId: "r1", channelId: "c1", seenSeq: 12 },
      { roomId: "r2", channelId: "c2", seenSeq: 4 },
    ];
    const adapter = vi.fn(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: { updated: cursors },
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "OK",
    }));
    apiClient.defaults.adapter = adapter as AxiosAdapter;

    await expect(patchChannelReadCursors([])).resolves.toEqual([]);
    expect(adapter).not.toHaveBeenCalled();

    await expect(patchChannelReadCursors(cursors)).resolves.toEqual(cursors);
    expect(adapter).toHaveBeenCalledOnce();
    expect(adapter).toHaveBeenCalledWith(
      expect.objectContaining({
        method: "patch",
        url: "/api/channel/read-cursors",
        data: JSON.stringify({ cursors }),
        timeout: HTTP_TIMEOUT_MS.fast,
      }),
    );
  });

  it.each([{}, { name: "Restored API" }])(
    "restores the channel using the supplied fields %j",
    async (options) => {
      const restored = {
        id: "ch/api",
        name: options.name ?? "API",
        status: "active",
        archivedAt: null,
      };
      const adapter = vi.fn(async (config: InternalAxiosRequestConfig) => ({
        config,
        data: restored,
        headers: { "content-type": "application/json" },
        status: 200,
        statusText: "OK",
      }));
      apiClient.defaults.adapter = adapter;
      await expect(unarchiveChannel("room", restored.id, options)).resolves.toEqual(restored);
      expect(adapter).toHaveBeenCalledWith(
        expect.objectContaining({
          method: "post",
          url: "/api/channel/ch%2Fapi/unarchive",
          data: JSON.stringify(options),
        }),
      );
    },
  );

  it("applies fast, runtime, and batchRuntime timeout profiles across channel endpoints", async () => {
    const adapter = vi.fn(async (config: InternalAxiosRequestConfig) => ({
      config,
      data:
        config.method === "delete"
          ? ""
          : config.method === "get" && config.url?.endsWith("/channel")
            ? { channels: [], total: 0 }
            : [],
      headers: config.method === "delete" ? {} : { "content-type": "application/json" },
      status: config.method === "delete" ? 204 : 200,
      statusText: "OK",
    }));
    apiClient.defaults.adapter = adapter as AxiosAdapter;

    await expect(fetchChannels("room-1", { status: "all" })).resolves.toEqual([]);
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.fast, params: { status: "all" } }),
    );

    const archivedAdapter = vi.fn(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: {
        channels: [{ id: "ch-arch", name: "1203 Feature", status: "archived" }],
        total: 10,
      },
      headers: {
        "content-type": "application/json",
      },
      status: 200,
      statusText: "OK",
    }));
    apiClient.defaults.adapter = archivedAdapter as AxiosAdapter;
    await expect(
      fetchArchivedChannels("room-1", { keyword: "1203", limit: 5, offset: 5 }),
    ).resolves.toEqual({
      channels: [{ id: "ch-arch", name: "1203 Feature", status: "archived" }],
      total: 10,
    });
    expect(archivedAdapter).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "get",
        url: "/api/room/room-1/channel",
        params: { status: "archived", keyword: "1203", limit: 5, offset: 5 },
      }),
    );
    apiClient.defaults.adapter = adapter as AxiosAdapter;

    await fetchChannel("room-1", "ch-1");
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.fast }),
    );

    await issueChannelId("room-1").catch(() => {});
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.fast }),
    );

    await updateChannel("room-1", "ch-1", { name: "API", description: "" });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.fast }),
    );

    await deleteChannel("room-1", "ch-1");
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.batchRuntime }),
    );

    await deleteChannel("room-1", "ch-1", { closeSession: false });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.fast }),
    );

    await createChannel("room-1", {
      name: "Plain",
      description: "",
      channelId: "ch-2",
      useWorktree: false,
    });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.fast }),
    );

    await createChannel("room-1", {
      name: "Worktree",
      description: "",
      channelId: "ch-3",
      useWorktree: true,
    });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.runtime }),
    );

    await archiveChannel("room-1", "ch-1", "API");
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.batchRuntime }),
    );

    await archiveChannel("room-1", "ch-1", "API", { closeSession: true });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.batchRuntime }),
    );

    await archiveChannel("room-1", "ch-1", "API", { closeSession: false });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.fast }),
    );
  });
});
