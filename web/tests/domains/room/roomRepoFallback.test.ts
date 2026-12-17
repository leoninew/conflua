import { describe, expect, it } from "vitest";

import {
  readRepoQuery,
  resolveRequestedRoomId,
  stripRepoQuery,
} from "@/domains/room/useRoomDataSync";
import type { Room } from "@/services/roomApi";

function makeRoom(overrides: Partial<Room>): Room {
  return {
    id: "room-1",
    name: "Conflua",
    workspacePath: "D:/work/conflua",
    rawWorkspacePath: "D:\\work\\conflua",
    description: "",
    repositoryKey: "github.com/preflite/conflua",
    ...overrides,
  };
}

describe("room ?repo= fallback resolution", () => {
  it("normalizes and strips temporary repo query while preserving other params", () => {
    expect(readRepoQuery({ repo: " github.com/preflite/conflua " })).toBe(
      "github.com/preflite/conflua",
    );
    expect(readRepoQuery({ repo: ["github.com/a/b", "github.com/c/d"] })).toBe("github.com/a/b");
    expect(readRepoQuery({ repo: "   " })).toBeUndefined();
    expect(readRepoQuery({})).toBeUndefined();

    expect(
      stripRepoQuery({
        device: "pc-home-01",
        repo: "github.com/preflite/conflua",
      }),
    ).toEqual({
      device: "pc-home-01",
    });
  });

  it("matches exact roomId first, rematches by repositoryKey on stale roomId, and falls back gracefully", () => {
    const rooms: Room[] = [
      makeRoom({ id: "room-new", repositoryKey: "github.com/preflite/conflua" }),
      makeRoom({ id: "room-other", name: "Other", repositoryKey: "github.com/preflite/other" }),
    ];

    expect(
      resolveRequestedRoomId({
        requestedRoomId: "room-new",
        repoQuery: "github.com/preflite/conflua",
        rooms,
        entryRoomId: () => "room-other",
      }),
    ).toEqual({ kind: "matched", roomId: "room-new" });

    expect(
      resolveRequestedRoomId({
        requestedRoomId: "room-deleted",
        repoQuery: "github.com/preflite/conflua",
        rooms,
        entryRoomId: () => "room-other",
      }),
    ).toEqual({ kind: "rematched", roomId: "room-new" });

    expect(
      resolveRequestedRoomId({
        requestedRoomId: "room-deleted",
        repoQuery: "github.com/preflite/nonexistent",
        rooms,
        entryRoomId: () => "room-other",
      }),
    ).toEqual({ kind: "fallback", roomId: "room-other" });

    expect(
      resolveRequestedRoomId({
        requestedRoomId: "room-deleted",
        repoQuery: "github.com/preflite/nonexistent",
        rooms: [],
        entryRoomId: () => undefined,
      }),
    ).toEqual({ kind: "fallback", roomId: undefined });

    expect(
      resolveRequestedRoomId({
        requestedRoomId: "room-deleted",
        repoQuery: undefined,
        rooms,
        entryRoomId: () => "room-other",
      }),
    ).toEqual({ kind: "passthrough", roomId: "room-deleted" });
  });
});
