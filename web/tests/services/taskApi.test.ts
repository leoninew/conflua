import type { InternalAxiosRequestConfig } from "axios";
import { afterEach, describe, expect, it, vi } from "vitest";

import { apiClient } from "@/services/api";
import {
  clearTasks,
  createTask,
  deleteTask,
  fetchTask,
  fetchTasks,
  updateTask,
} from "@/services/taskApi";
import { taskFixture } from "../fixtures/task";

describe("channel task API", () => {
  const base = "/api/channel/ch%2F1/task";
  const task = taskFixture(1, { id: "t/1", channelId: "ch/1" });
  const adapter = apiClient.defaults.adapter;

  afterEach(() => {
    apiClient.defaults.adapter = adapter;
  });

  function respond(data: unknown, status = 200) {
    const transport = vi.fn(async (config: InternalAxiosRequestConfig) => ({
      config,
      data,
      status,
      statusText: "",
      headers: status === 204 ? {} : { "content-type": "application/json" },
    }));
    apiClient.defaults.adapter = transport;
    return transport;
  }

  it("lists every status by default and serializes explicit filters in snake_case", async () => {
    const request = respond({ tasks: [task] });
    await expect(fetchTasks("ch/1")).resolves.toEqual([task]);
    expect(apiClient.getUri(request.mock.calls[0][0])).toBe(base);
    await fetchTasks("ch/1", {
      status: "blocked",
      parentTaskId: "parent",
      assigneeMemberId: "worker",
      includeClosed: false,
    });
    const url = new URL(apiClient.getUri(request.mock.calls[1][0]), "https://example.test");
    expect(Object.fromEntries(url.searchParams)).toEqual({
      status: "blocked",
      parent_task_id: "parent",
      assignee_member_id: "worker",
      include_closed: "false",
    });
  });

  it("reads a task by ID or sequence and writes camelCase partial updates", async () => {
    const request = respond(task);
    await expect(fetchTask("ch/1", { id: task.id })).resolves.toEqual(task);
    await expect(fetchTask("ch/1", { seq: 1 })).resolves.toEqual(task);
    expect(request.mock.calls.map(([config]) => config.url)).toEqual([
      `${base}/t%2F1`,
      `${base}/by-seq/1`,
    ]);
    const fields = {
      title: "Review",
      dependsOnTaskIds: ["prior"],
      assigneeMemberId: "worker",
      sourceMessageSeq: 5,
    };
    const creation = respond(task, 201);
    await expect(createTask("ch/1", fields)).resolves.toEqual(task);
    expect(creation).toHaveBeenCalledWith(
      expect.objectContaining({ method: "post", url: base, data: JSON.stringify(fields) }),
    );
    const patch = {
      clearParent: true,
      clearAssignee: true,
      dependsOnTaskIds: [],
      status: "done" as const,
    };
    const update = respond(task);
    await expect(updateTask("ch/1", task.id, patch)).resolves.toEqual(task);
    expect(update).toHaveBeenCalledWith(
      expect.objectContaining({
        method: "patch",
        url: `${base}/t%2F1`,
        data: JSON.stringify(patch),
      }),
    );
  });

  it("accepts an empty deletion response and returns the server's clear count", async () => {
    const deletion = respond("", 204);
    await expect(deleteTask("ch/1", task.id)).resolves.toBeUndefined();
    expect(deletion).toHaveBeenCalledWith(
      expect.objectContaining({ method: "delete", url: `${base}/t%2F1` }),
    );
    const clear = respond({ clearedCount: 3 });
    await expect(clearTasks("ch/1")).resolves.toBe(3);
    expect(clear).toHaveBeenCalledWith(
      expect.objectContaining({ method: "post", url: `${base}/clear`, data: "{}" }),
    );
  });
});
