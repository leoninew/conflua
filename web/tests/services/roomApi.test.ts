import { AxiosError } from "axios";
import type { AxiosAdapter, InternalAxiosRequestConfig } from "axios";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { HTTP_TIMEOUT_MS, apiClient } from "@/services/api";
import type { CreateMessage, SessionCandidate } from "@/services/roomApi";
import {
  addRoomMember,
  clearRoom,
  createRoom,
  deleteQueueMessage,
  deleteRoom,
  deleteRoomMemberGroup,
  deleteRoomMessage,
  fetchRoom,
  fetchRoomEvents,
  fetchRoomMessage,
  fetchRoomMessages,
  fetchRoomMetadata,
  fetchRoomMessageUpdates,
  fetchRoomActivity,
  fetchMessageQueue,
  fetchRoomSessions,
  fetchSessionBindings,
  fetchSessionModels,
  fetchRooms,
  fetchRoomSkills,
  fetchMemberModels,
  fetchCodexSession,
  updateMemberModel,
  interruptRoomMember,
  resumeRoomMember,
  postRoomMessage,
  removeRoomMember,
  saveRoomMemberGroup,
  updateRoom,
  updateRoomMember,
  updateRoomMemberGroup,
  uploadRoomImage,
} from "@/services/roomApi";

import { roomFixture } from "../fixtures/room";

const adapterMock = vi.fn();
let originalAdapter: typeof apiClient.defaults.adapter;

describe("room API", () => {
  beforeEach(() => {
    originalAdapter = apiClient.defaults.adapter;
    apiClient.defaults.adapter = adapterMock as AxiosAdapter;
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) => ({
      config,
      data:
        config.method === "post"
          ? roomFixture().messages[0]
          : config.url === "/api/room"
            ? [roomFixture().room]
            : roomFixture(),
      headers: { "content-type": "application/json" },
      status: config.method === "post" ? 201 : 200,
      statusText: "",
    }));
  });

  afterEach(() => {
    apiClient.defaults.adapter = originalAdapter;
    vi.clearAllMocks();
  });

  it("returns the new group's server-assigned id after creation", async () => {
    const request = { name: "Reviewers", parentGroupId: "parent" };
    const group = { id: "new-group", ...request };
    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: group,
      headers: { "content-type": "application/json" },
      status: 201,
    }));

    await expect(saveRoomMemberGroup("room", "channel", request)).resolves.toEqual(group);
    expect(adapterMock).toHaveBeenCalledWith(
      expect.objectContaining({
        method: "post",
        url: "/api/channel/channel/member/group",
        data: JSON.stringify(request),
      }),
    );
  });

  it("confirms recursive group deletion and uses the default session closure behavior", async () => {
    await deleteRoomMemberGroup("room", "channel", "group");

    expect(adapterMock).toHaveBeenCalledTimes(1);
    expect(adapterMock).toHaveBeenCalledWith(
      expect.objectContaining({
        method: "delete",
        url: "/api/channel/channel/member/group/group",
        params: { confirm_contents: true },
      }),
    );
  });

  it("preserves recovery details when group deletion completes but a session cannot close", async () => {
    const sessionCloseFailures = [
      {
        sessionId: "removed-member-session",
        code: "session_close_unknown",
        status: "unknown",
        bindings: [],
      },
    ];
    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => {
      throw new AxiosError("Unavailable", AxiosError.ERR_BAD_RESPONSE, config, undefined, {
        config,
        data: {
          code: "member_group_removal_partial",
          error: "Group removed, session closure unconfirmed.",
          requestId: "req-group",
          outcome: "partial",
          groupId: "group",
          sessionCloseFailures,
        },
        status: 503,
        statusText: "Service Unavailable",
        headers: { "content-type": "application/json" },
      });
    });

    await expect(deleteRoomMemberGroup("room", "channel", "group")).rejects.toMatchObject({
      outcome: "partial",
      groupRemovalPartial: { groupId: "group", sessionCloseFailures },
    });
  });

  it("uploads pasted image bytes to the actual channel URL", async () => {
    const id = "img-0123456789abcdef0123456789abcdef";
    const url = `/api/channel/0000000000123/image/${id}`;
    const file = new File([new Uint8Array([137, 80, 78, 71])], "paste.png", { type: "image/png" });
    const image = {
      id,
      url,
      markdown: `![paste.png](${url})`,
      mediaType: file.type,
      size: file.size,
    };
    const signal = new AbortController().signal;
    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: image,
      headers: { "content-type": "application/json" },
      status: 201,
      statusText: "Created",
    }));

    await expect(uploadRoomImage("0000000000122", file, signal, "0000000000123")).resolves.toEqual(
      image,
    );

    const [request] = adapterMock.mock.calls[0];
    expect(request).toMatchObject({
      method: "post",
      url: "/api/channel/0000000000123/image",
      signal,
    });
    expect(request.data.get("file")).toBe(file);
  });

  it("sends a scoped batch body and a separate lightweight activity request", async () => {
    const signal = new AbortController().signal;
    const query = {
      messageIds: ["changed"],
      retainedIds: [],
      memberId: "worker",
      keyword: "needle",
    };
    await fetchRoomMessageUpdates("room/a", query, signal, "channel/b");
    expect(adapterMock.mock.calls[0][0]).toMatchObject({
      method: "post",
      url: "/api/channel/channel%2Fb/message/updates",
      signal,
    });
    expect(JSON.parse(adapterMock.mock.calls[0][0].data)).toEqual(query);
    await fetchRoomActivity("room/a", signal, "channel/b");
    expect(adapterMock.mock.calls[1][0]).toMatchObject({
      method: "get",
      url: "/api/channel/channel%2Fb/activity",
      signal,
    });
  });

  it("posts a scoped interrupt without forwarding session IDs or queue options", async () => {
    await interruptRoomMember("room/a", "member/b", "channel/c");
    expect(adapterMock.mock.calls[0][0]).toMatchObject({
      method: "post",
      url: "/api/channel/channel%2Fc/member/member%2Fb/interrupt",
    });
    expect(adapterMock.mock.calls[0][0].data).toBeUndefined();
  });

  it("reads and updates the selected member model with escaped scope and the original binding", async () => {
    await fetchMemberModels("room/a", "member/b", "channel/c");
    expect(adapterMock.mock.calls[0][0]).toMatchObject({
      method: "get",
      url: "/api/channel/channel%2Fc/member/member%2Fb/model",
    });
    await updateMemberModel("room/a", "member/b", "channel/c", {
      sessionId: "thread",
      model: "provider/model",
    });
    expect(adapterMock.mock.calls[1][0]).toMatchObject({
      method: "patch",
      url: "/api/channel/channel%2Fc/member/member%2Fb/model",
    });
    expect(JSON.parse(adapterMock.mock.calls[1][0].data)).toEqual({
      sessionId: "thread",
      model: "provider/model",
    });
  });

  it("requests room skills with an escaped identity, explicit reload, and repeated runtime query params", async () => {
    const signal = new AbortController().signal;
    await fetchRoomSkills("room/a", true, signal, "channel-default");
    const withoutRuntime = adapterMock.mock.calls[0][0];
    expect(withoutRuntime).toMatchObject({
      url: "/api/channel/channel-default/skills",
      signal,
    });
    expect(withoutRuntime.params).toBeInstanceOf(URLSearchParams);
    expect(apiClient.getUri(withoutRuntime)).toBe(
      "/api/channel/channel-default/skills?force_reload=true",
    );

    await fetchRoomSkills("room/a", false, signal, "channel-default", []);
    const emptyRuntimes = adapterMock.mock.calls[1][0];
    expect(apiClient.getUri(emptyRuntimes)).toBe(
      "/api/channel/channel-default/skills?force_reload=false",
    );

    await fetchRoomSkills("room/a", false, signal, "channel-default", ["antigravity"]);
    const singleRuntime = adapterMock.mock.calls[2][0];
    expect(apiClient.getUri(singleRuntime)).toBe(
      "/api/channel/channel-default/skills?force_reload=false&runtime=antigravity",
    );

    await fetchRoomSkills("room/a", true, signal, "channel-default", [
      "antigravity",
      "codex",
      "antigravity",
    ]);
    const multiRuntimes = adapterMock.mock.calls[3][0];
    expect(apiClient.getUri(multiRuntimes)).toBe(
      "/api/channel/channel-default/skills?force_reload=true&runtime=antigravity&runtime=codex",
    );
  });

  it("loads a room and sends combined filters and a pagination cursor", async () => {
    await expect(fetchRooms()).resolves.toEqual([roomFixture().room]);
    await expect(fetchRoom("conflua", {}, undefined, "channel-default")).resolves.toEqual(
      roomFixture(),
    );
    await fetchRoom(
      "conflua",
      {
        memberId: "frontend-worker",
        keyword: "接口%_",
        beforeSeq: 80,
        limit: 25,
      },
      undefined,
      "channel-default",
    );
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "get",
        url: "/api/channel/channel-default/snapshot",
        params: {
          member_id: "frontend-worker",
          keyword: "接口%_",
          before_seq: 80,
          limit: 25,
        },
      }),
    );
  });

  it("loads history, exact references, metadata and event catchup independently", async () => {
    const signal = new AbortController().signal;
    await fetchRoomMessages(
      "room/one",
      { keyword: "接口", beforeSeq: 50 },
      signal,
      "channel-default",
    );
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        url: "/api/channel/channel-default/message",
        params: expect.objectContaining({ keyword: "接口", before_seq: 50 }),
        signal,
      }),
    );
    await fetchRoomMessages("room/one", { afterSeq: 50, limit: 20 }, signal, "channel-default");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        url: "/api/channel/channel-default/message",
        params: expect.objectContaining({ after_seq: 50, limit: 20 }),
        signal,
      }),
    );
    await fetchRoomMessages(
      "room/one",
      {
        senderIds: ["m-1", "m-2"],
        excludeSenderIds: ["m-3"],
        recipientIds: ["m-4"],
        groupIds: ["g-1"],
        groupNames: ["核心组"],
        terms: ["deploy", "failed"],
        excludeTerms: ["noise"],
        after: "2026-12-20T00:00:00.000Z",
        before: "2026-12-26T00:00:00.000Z",
        seqMin: 10,
        seqMax: 50,
        hasReply: true,
        hasCode: false,
        hasImage: true,
        beforeSeq: 45,
        limit: 30,
      },
      signal,
      "channel-default",
    );
    const structuredCall = adapterMock.mock.calls.at(-1)?.[0];
    expect(structuredCall?.params).toBeInstanceOf(URLSearchParams);
    expect(apiClient.getUri(structuredCall)).toBe(
      "/api/channel/channel-default/message?sender_id=m-1&sender_id=m-2&exclude_sender_id=m-3&recipient_id=m-4&group_id=g-1&group_name=%E6%A0%B8%E5%BF%83%E7%BB%84&term=deploy&term=failed&exclude_term=noise&after=2026-12-20T00%3A00%3A00.000Z&before=2026-12-26T00%3A00%3A00.000Z&seq_min=10&seq_max=50&has_reply=true&has_code=false&has_image=true&before_seq=45&limit=30",
    );
    await fetchRoom("room/one", { aroundSeq: 42 }, signal, "channel-default");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        url: "/api/channel/channel-default/snapshot",
        params: expect.objectContaining({ around_seq: 42 }),
        signal,
      }),
    );
    await fetchRoomMessage("room/one", "message/one", signal, "channel-default");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        url: "/api/channel/channel-default/message/message%2Fone",
        signal,
      }),
    );
    await fetchRoomMetadata("room/one", signal, "channel-default");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        url: "/api/channel/channel-default/metadata",
        signal,
      }),
    );
    await fetchRoomEvents("room/one", 123, signal, "channel-default");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        url: "/api/channel/channel-default/event",
        params: { after_event_id: 123 },
        signal,
      }),
    );
  });

  it("posts structured routing and capability references to the message endpoint", async () => {
    const request: CreateMessage = {
      publicationId: "test-publication",
      content: "核对契约",
      mentionedMemberIds: ["test-worker"],
      replyToMessageId: "msg-0001",
      capabilities: [
        { type: "skill", id: "skill-example", name: "Example skill" },
        { type: "mcp_server", id: "example", name: "Example MCP" },
      ],
    };
    await expect(postRoomMessage("conflua", request, "channel-default")).resolves.toEqual(
      roomFixture().messages[0],
    );
    expect(adapterMock).toHaveBeenCalledWith(
      expect.objectContaining({
        method: "post",
        url: "/api/channel/channel-default/message",
        data: JSON.stringify(request),
      }),
    );
  });

  it("deletes a single message using escaped channel and message identities", async () => {
    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: "",
      headers: {},
      status: 204,
      statusText: "No Content",
    }));

    await expect(
      deleteRoomMessage("room/one", "message/one", "channel/two"),
    ).resolves.toBeUndefined();
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "delete",
        url: "/api/channel/channel%2Ftwo/message/message%2Fone",
      }),
    );
  });

  it("loads a detail queue with resource filters and an older-message cursor", async () => {
    const signal = new AbortController().signal;
    await fetchMessageQueue(
      "room/one",
      { memberId: "test-worker", beforeSeq: 50, limit: 25 },
      signal,
      "channel-default",
    );
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "get",
        url: "/api/channel/channel-default/queue",
        params: {
          member_id: "test-worker",
          before_seq: 50,
          limit: 25,
        },
        signal,
      }),
    );
    await fetchMessageQueue("room/one", {}, undefined, "channel-default");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        params: { member_id: undefined, before_seq: undefined, limit: 50 },
      }),
    );
  });

  it("removes one queue message using escaped channel and message identities", async () => {
    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: { removedMessages: 1 },
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "",
    }));
    await expect(deleteQueueMessage("room/one", "message/one", "channel-default")).resolves.toEqual(
      {
        removedMessages: 1,
      },
    );
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "delete",
        url: "/api/channel/channel-default/queue/message%2Fone",
      }),
    );
  });

  it("loads project sessions for the selected channel", async () => {
    const signal = new AbortController().signal;
    const sessions: SessionCandidate[] = [
      {
        id: "existing-session",
        name: "Worker",
        provider: "codex",
        presence: "available",
        observedAt: null,
        archived: false,
        memberId: null,
        joinedChannels: [
          { id: "channel-api", name: "API" },
          { id: "channel-web", name: "Web" },
        ],
        usable: true,
        unavailableReason: null,
      },
    ];
    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: sessions,
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "",
    }));
    await expect(fetchRoomSessions("room/one", signal, "channel-default")).resolves.toEqual(
      sessions,
    );
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "get",
        url: "/api/channel/channel-default/session",
        signal,
      }),
    );
  });

  it("deletes the selected room with close_session query parameter", async () => {
    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: "",
      headers: {},
      status: 204,
      statusText: "No Content",
    }));

    await expect(deleteRoom("room/one")).resolves.toBeUndefined();
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "delete",
        url: "/api/room/room%2Fone",
        params: { close_session: true },
      }),
    );

    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: "",
      headers: {},
      status: 204,
      statusText: "No Content",
    }));

    await expect(deleteRoom("room/one", { closeSession: false })).resolves.toBeUndefined();
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "delete",
        url: "/api/room/room%2Fone",
        params: { close_session: false },
      }),
    );
  });

  it("clears the entire channel without passing message filters", async () => {
    const result = { removedMessages: 2, removedMembers: 1, metadata: roomFixture() };
    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: result,
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "OK",
    }));

    await expect(clearRoom("room/one", "channel-default")).resolves.toEqual(result);
    expect(adapterMock).toHaveBeenCalledOnce();
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "post",
        url: "/api/channel/channel-default/clear",
      }),
    );
    expect(adapterMock.mock.calls[0][0].params).toBeUndefined();
  });

  it("renames a room without sending its workspace path", async () => {
    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: { ...roomFixture().room, name: "Renamed" },
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "OK",
    }));

    await expect(updateRoom("room/one", { name: "Renamed" })).resolves.toMatchObject({
      name: "Renamed",
    });
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "patch",
        url: "/api/room/room%2Fone",
        data: JSON.stringify({ name: "Renamed" }),
      }),
    );
  });

  it.each(["closed", "not_found"] as const)(
    "accepts removeRoomMember receipt with sessionClose status %s",
    async (status) => {
      const metadata = roomFixture();
      const base = metadata.members[1];
      adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => ({
        config,
        data: {
          ...base,
          deletedAt: "2026-11-26T08:32:54Z",
          metadata,
          sessionClose: { sessionId: base.sessionId, status },
        },
        headers: { "content-type": "application/json" },
        status: 200,
        statusText: "OK",
      }));

      const result = await removeRoomMember(
        "room/one",
        base.id,
        { closeSession: true, expectedSessionId: base.sessionId },
        "channel-default",
      );

      expect(result.sessionClose).toEqual({ sessionId: base.sessionId, status });
    },
  );

  it("rejects removeRoomMember when closeSession is requested without a sessionClose receipt", async () => {
    const metadata = roomFixture();
    const base = metadata.members[1];
    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: {
        ...base,
        deletedAt: "2026-11-26T08:32:54Z",
        metadata,
        sessionClose: null,
      },
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "OK",
    }));

    await expect(
      removeRoomMember(
        "room/one",
        base.id,
        { closeSession: true, expectedSessionId: base.sessionId },
        "channel-default",
      ),
    ).rejects.toMatchObject({ kind: "contract_mismatch" });
  });

  it("passes runtime query param for antigravity models and sessions", async () => {
    const controller = new AbortController();
    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: [
        { id: "gemini-3-flash", model: "gemini-3-flash", displayName: "Flash", description: "" },
      ],
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "OK",
    }));
    await fetchSessionModels(controller.signal, "antigravity");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        url: "/api/session/models",
        params: { runtime: "antigravity" },
      }),
    );

    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: [],
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "OK",
    }));
    await fetchSessionModels(controller.signal, "codex", { all: true });
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        url: "/api/session/models",
        params: { all: true },
      }),
    );

    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: [],
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "OK",
    }));
    await fetchSessionModels(controller.signal, "antigravity", { all: true });
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        url: "/api/session/models",
        params: { runtime: "antigravity", all: true },
      }),
    );

    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: [],
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "OK",
    }));
    await fetchRoomSessions("room-1", controller.signal, "ch-1", "antigravity");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        url: "/api/channel/ch-1/session",
        params: { runtime: "antigravity" },
      }),
    );
  });

  it("posts to the member resume route and validates receipt and offline session lookup", async () => {
    const snapshot = roomFixture();
    const receipt = {
      ...snapshot.members[0],
      presence: "available" as const,
      metadata: {
        room: snapshot.room,
        members: snapshot.members,
        groups: snapshot.groups,
        sessions: snapshot.sessions,
        eventId: snapshot.eventId,
        summary: snapshot.summary,
      },
    };
    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: receipt,
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "OK",
    }));

    await expect(resumeRoomMember("room-1", "frontend-worker", "ch-1")).resolves.toEqual(receipt);
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "post",
        url: "/api/channel/ch-1/member/frontend-worker/resume",
      }),
    );

    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: { id: "sess-offline", archived: false, status: "offline" },
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "OK",
    }));
    await expect(fetchCodexSession("sess-offline")).resolves.toEqual({
      id: "sess-offline",
      archived: false,
      status: "offline",
    });
  });

  it("applies fast, runtime, and batchRuntime timeout profiles across room endpoints", async () => {
    const metadata = roomFixture();
    const member = metadata.members[1];
    const controller = new AbortController();

    const respondWith = (data: unknown, status = 200) => {
      adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => ({
        config,
        data,
        headers: status === 204 ? {} : { "content-type": "application/json" },
        status,
        statusText: "OK",
      }));
    };

    respondWith([]);
    await fetchSessionBindings("sess-1", controller.signal);
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.fast }),
    );

    respondWith([metadata.room]);
    await fetchRooms();
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.fast }),
    );

    respondWith(metadata.room, 201);
    await createRoom({ name: "Conflua", workspacePath: "D:/work/conflua" });
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.fast }),
    );

    respondWith(metadata.room);
    await updateRoom("room-1", { name: "Updated" });
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.fast }),
    );

    respondWith("", 204);
    await deleteRoom("room-1", { closeSession: false });
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.fast }),
    );

    respondWith("", 204);
    await deleteRoom("room-1");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.batchRuntime }),
    );

    respondWith("", 204);
    await deleteRoom("room-1", { closeSession: true });
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.batchRuntime }),
    );

    respondWith({ id: "grp-1", name: "Group", parentGroupId: null });
    await updateRoomMemberGroup("room-1", "ch-1", "grp-1", { name: "Renamed" });
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.fast }),
    );

    respondWith("", 204);
    await deleteRoomMemberGroup("room-1", "ch-1", "grp-1");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.batchRuntime }),
    );

    respondWith({ ...member, metadata });
    await updateRoomMember("room-1", member.id, { name: "Renamed" }, "ch-1");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.fast }),
    );

    respondWith({ ...member, metadata });
    await updateRoomMember("room-1", member.id, { sessionName: "Session" }, "ch-1");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.runtime }),
    );

    respondWith({
      ...member,
      deletedAt: "2026-11-30T10:00:00Z",
      metadata,
      sessionClose: null,
    });
    await removeRoomMember("room-1", member.id, { closeSession: false }, "ch-1");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.fast }),
    );

    respondWith({
      ...member,
      deletedAt: "2026-11-30T10:00:00Z",
      metadata,
      sessionClose: { sessionId: member.sessionId, status: "closed" },
    });
    await removeRoomMember(
      "room-1",
      member.id,
      { closeSession: true, expectedSessionId: member.sessionId },
      "ch-1",
    );
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.runtime }),
    );

    respondWith([]);
    await fetchSessionModels(controller.signal);
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.runtime }),
    );

    respondWith({ sessionId: "s1", provider: "codex", currentModel: null, models: [] });
    await fetchMemberModels("room-1", member.id, "ch-1");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.runtime }),
    );

    respondWith({ sessionId: "s1", provider: "codex", currentModel: "m1", models: [] });
    await updateMemberModel("room-1", member.id, "ch-1", { sessionId: "s1", model: "m1" });
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.runtime }),
    );

    respondWith({
      id: "img-1",
      url: "/api/channel/ch-1/image/img-1",
      markdown: "![a](/api/channel/ch-1/image/img-1)",
      mediaType: "image/png",
      size: 1,
    });
    await uploadRoomImage("room-1", new File(["a"], "a.png"), controller.signal, "ch-1");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.runtime }),
    );

    respondWith({ skills: [], errors: [] });
    await fetchRoomSkills("room-1", false, controller.signal, "ch-1");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.runtime }),
    );

    respondWith({ id: "sess-1", archived: false, status: "idle" });
    await fetchCodexSession("sess-1");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.runtime }),
    );

    respondWith({ removedMessages: 0, removedMembers: 0, metadata });
    await clearRoom("room-1", "ch-1");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.runtime }),
    );

    respondWith({ ...member, id: "new-m", sessionId: "sess-1", metadata }, 201);
    await addRoomMember("room-1", { name: "Agent", session: { kind: "new", model: "m1" } }, "ch-1");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.runtime }),
    );

    respondWith([]);
    await fetchRoomSessions("room-1", controller.signal, "ch-1");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.runtime }),
    );

    respondWith({ status: "interrupted", turnId: "t1" });
    await interruptRoomMember("room-1", member.id, "ch-1");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.runtime }),
    );

    respondWith({ ...member, metadata });
    await resumeRoomMember("room-1", member.id, "ch-1");
    expect(adapterMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ timeout: HTTP_TIMEOUT_MS.runtime }),
    );
  });
});
