import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@/services/workspaceFilesApi", () => ({
  fetchWorkspaceFile: vi.fn(),
  searchWorkspaceFiles: vi.fn(),
}));

import { ApiClientError } from "@/services/api";
import {
  fetchWorkspaceFile,
  searchWorkspaceFiles,
  type WorkspaceFileResponse,
} from "@/services/workspaceFilesApi";
import {
  isWorkspaceFileNotFoundError,
  resolveWorkspaceFileLink,
} from "@/domains/workspace/resolveWorkspaceFileLink";

const mockedFetchFile = vi.mocked(fetchWorkspaceFile);
const mockedSearchFiles = vi.mocked(searchWorkspaceFiles);

function makeFileResponse(overrides: Partial<WorkspaceFileResponse> = {}): WorkspaceFileResponse {
  return {
    rootId: "main",
    path: "web/src/App.vue",
    content: "<template />\n",
    size: 13,
    mtimeMs: 1,
    isBinary: false,
    truncated: false,
    encoding: "utf-8",
    lineEnding: "lf",
    languageHint: "html",
    ...overrides,
  };
}

function makeNotFoundError(): ApiClientError {
  return new ApiClientError("Path not found", "http_error", {
    code: "workspace_file_not_found",
    status: 404,
  });
}

describe("resolveWorkspaceFileLink", () => {
  beforeEach(() => {
    vi.resetAllMocks();
  });

  it("returns resolved directly without searching when the path exists in preferredRootId", async () => {
    const file = makeFileResponse({ rootId: "channel:ch-1", path: "src/app.ts" });
    mockedFetchFile.mockResolvedValueOnce(file);

    const result = await resolveWorkspaceFileLink({
      roomId: "room-1",
      preferredRootId: "channel:ch-1",
      path: "./src/app.ts",
    });

    expect(result).toEqual({
      kind: "resolved",
      rootId: "channel:ch-1",
      path: "src/app.ts",
      fileData: file,
    });
    expect(mockedSearchFiles).not.toHaveBeenCalled();
  });

  it("falls back to workspace search on 404 and prioritizes unique suffix match in preferredRootId", async () => {
    const resolvedFile = makeFileResponse({
      rootId: "channel:ch-1",
      path: "web/src/domains/room/RoomPage.vue",
    });
    mockedFetchFile.mockRejectedValueOnce(makeNotFoundError()).mockResolvedValueOnce(resolvedFile);
    mockedSearchFiles.mockResolvedValueOnce({
      query: "RoomPage.vue",
      matches: [
        {
          rootId: "main",
          rootLabel: "conflua",
          path: "web/src/domains/room/RoomPage.vue",
          name: "RoomPage.vue",
          directory: "web/src/domains/room",
        },
        {
          rootId: "channel:ch-1",
          rootLabel: "conflua-wt",
          path: "web/src/domains/room/RoomPage.vue",
          name: "RoomPage.vue",
          directory: "web/src/domains/room",
        },
        {
          rootId: "channel:ch-1",
          rootLabel: "conflua-wt",
          path: "web/src/domains/room/MyRoomPage.vue",
          name: "MyRoomPage.vue",
          directory: "web/src/domains/room",
        },
      ],
      truncated: false,
    });

    const result = await resolveWorkspaceFileLink({
      roomId: "room-1",
      preferredRootId: "channel:ch-1",
      path: "RoomPage.vue",
    });

    expect(result).toEqual({
      kind: "resolved",
      rootId: "channel:ch-1",
      path: "web/src/domains/room/RoomPage.vue",
      fileData: resolvedFile,
    });
    expect(mockedSearchFiles).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({ query: "RoomPage.vue" }),
    );
  });

  it("resolves unique cross-root match when the file only exists in another registered root", async () => {
    const mainFile = makeFileResponse({ rootId: "main", path: "docs/plan.md" });
    mockedFetchFile.mockRejectedValueOnce(makeNotFoundError()).mockResolvedValueOnce(mainFile);
    mockedSearchFiles.mockResolvedValueOnce({
      query: "docs/plan.md",
      matches: [
        {
          rootId: "main",
          rootLabel: "conflua",
          path: "docs/plan.md",
          name: "plan.md",
          directory: "docs",
        },
      ],
      truncated: false,
    });

    const result = await resolveWorkspaceFileLink({
      roomId: "room-1",
      preferredRootId: "channel:ch-1",
      path: "docs/plan.md",
    });

    expect(result).toEqual({
      kind: "resolved",
      rootId: "main",
      path: "docs/plan.md",
      fileData: mainFile,
    });
  });

  it("returns ambiguous with exact boundary matches when multiple files match", async () => {
    mockedFetchFile.mockRejectedValueOnce(makeNotFoundError());
    mockedSearchFiles.mockResolvedValueOnce({
      query: "index.ts",
      matches: [
        {
          rootId: "main",
          rootLabel: "conflua",
          path: "web/src/i18n/index.ts",
          name: "index.ts",
          directory: "web/src/i18n",
        },
        {
          rootId: "main",
          rootLabel: "conflua",
          path: "web/src/domains/workspace/index.ts",
          name: "index.ts",
          directory: "web/src/domains/workspace",
        },
        {
          rootId: "main",
          rootLabel: "conflua",
          path: "web/src/domains/workspace/my-index.ts",
          name: "my-index.ts",
          directory: "web/src/domains/workspace",
        },
      ],
      truncated: false,
    });

    const result = await resolveWorkspaceFileLink({
      roomId: "room-1",
      preferredRootId: "main",
      path: "index.ts",
    });

    expect(result.kind).toBe("ambiguous");
    if (result.kind === "ambiguous") {
      expect(result.query).toBe("index.ts");
      expect(result.matches.map((m) => m.path)).toEqual([
        "web/src/i18n/index.ts",
        "web/src/domains/workspace/index.ts",
      ]);
    }
  });

  it("returns not_found when neither direct lookup nor search finds an exact suffix match", async () => {
    mockedFetchFile.mockRejectedValueOnce(makeNotFoundError());
    mockedSearchFiles.mockResolvedValueOnce({
      query: "src/views/PipelineMksBindingSection.vue",
      matches: [],
      truncated: false,
    });

    const result = await resolveWorkspaceFileLink({
      roomId: "room-1",
      preferredRootId: "main",
      path: "src/views/PipelineMksBindingSection.vue",
    });

    expect(result).toEqual({
      kind: "not_found",
      path: "src/views/PipelineMksBindingSection.vue",
    });
  });

  it("returns error for non-404 failures and rethrows canceled requests", async () => {
    const networkErr = new ApiClientError("Network request failed.", "network_error");
    mockedFetchFile.mockRejectedValueOnce(networkErr);

    const errResult = await resolveWorkspaceFileLink({
      roomId: "room-1",
      preferredRootId: "main",
      path: "src/app.ts",
    });
    expect(errResult).toEqual({
      kind: "error",
      path: "src/app.ts",
      error: networkErr,
    });
    expect(mockedSearchFiles).not.toHaveBeenCalled();

    const cancelErr = new ApiClientError("Request canceled.", "canceled");
    mockedFetchFile.mockRejectedValueOnce(cancelErr);
    await expect(
      resolveWorkspaceFileLink({
        roomId: "room-1",
        preferredRootId: "main",
        path: "src/app.ts",
      }),
    ).rejects.toBe(cancelErr);
  });

  it("identifies workspace 404 errors accurately", () => {
    expect(isWorkspaceFileNotFoundError(makeNotFoundError())).toBe(true);
    expect(
      isWorkspaceFileNotFoundError(
        new ApiClientError("Root missing", "http_error", {
          code: "workspace_root_unavailable",
          status: 404,
        }),
      ),
    ).toBe(true);
    expect(
      isWorkspaceFileNotFoundError(
        new ApiClientError("Forbidden", "http_error", {
          code: "workspace_path_forbidden",
          status: 403,
        }),
      ),
    ).toBe(false);
    expect(isWorkspaceFileNotFoundError(new Error("boom"))).toBe(false);
  });
});
