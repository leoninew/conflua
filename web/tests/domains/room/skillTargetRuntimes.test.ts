import { describe, expect, it } from "vitest";

import {
  normalizeSkillTargetRuntimes,
  resolveSkillTargetRuntimes,
} from "@/domains/room/skillTargetRuntimes";
import type { AgentRuntime, Member, Session } from "@/services/roomApi";

function makeMember(
  id: string,
  options: {
    kind?: Member["kind"];
    sessionId?: string | null;
    activitySource?: string;
    deletedAt?: string | null;
  } = {},
): Member {
  return {
    id,
    kind: options.kind ?? "agent",
    sessionId: options.sessionId === undefined ? `sess-${id}` : options.sessionId,
    name: id,
    initials: id.slice(0, 2).toUpperCase(),
    presence: "available",
    activity: "",
    activitySource: options.activitySource ?? "",
    observedAt: null,
    deletedAt: options.deletedAt ?? null,
  };
}

function makeSession(id: string, runtime?: AgentRuntime): Session {
  return {
    id,
    name: id,
    provider: runtime ?? "codex",
    runtime,
    presence: "available",
    observedAt: null,
  };
}

describe("skill target runtimes", () => {
  const members: Member[] = [
    makeMember("human", { kind: "human", sessionId: null, activitySource: "user" }),
    makeMember("codex-1"),
    makeMember("codex-2"),
    makeMember("agy-1"),
    makeMember("claude-activity", { sessionId: null, activitySource: "claude" }),
    makeMember("deleted-grok", { deletedAt: "2026-12-19T00:00:00Z" }),
  ];

  const sessions: Session[] = [
    makeSession("sess-codex-1", "codex"),
    makeSession("sess-codex-2", "codex"),
    makeSession("sess-agy-1", "antigravity"),
    makeSession("sess-deleted-grok", "grok"),
  ];

  it("returns the single runtime for one selected recipient", () => {
    expect(resolveSkillTargetRuntimes(members, sessions, ["agy-1"])).toEqual(["antigravity"]);
  });

  it("deduplicates and lexicographically sorts runtimes across multiple selected recipients", () => {
    expect(resolveSkillTargetRuntimes(members, sessions, ["codex-1", "codex-2", "agy-1"])).toEqual([
      "antigravity",
      "codex",
    ]);
  });

  it("falls back to all active agent members in the channel when no recipients are selected", () => {
    expect(resolveSkillTargetRuntimes(members, sessions, [])).toEqual([
      "antigravity",
      "claude",
      "codex",
    ]);
  });

  it("ignores human and deleted members when resolving selected or fallback runtimes", () => {
    expect(resolveSkillTargetRuntimes(members, sessions, ["human", "deleted-grok"])).toEqual([]);
  });

  it("returns an empty list when the channel has no active agent members", () => {
    const onlyHumanAndDeleted: Member[] = [
      makeMember("human", { kind: "human", sessionId: null }),
      makeMember("deleted-codex", { deletedAt: "2026-12-19T00:00:00Z" }),
    ];
    expect(resolveSkillTargetRuntimes(onlyHumanAndDeleted, sessions, [])).toEqual([]);
  });

  it("normalizes arbitrary runtime lists by deduplicating and sorting lexicographically", () => {
    expect(normalizeSkillTargetRuntimes(undefined)).toEqual([]);
    expect(normalizeSkillTargetRuntimes([])).toEqual([]);
    expect(normalizeSkillTargetRuntimes(["grok", "codex", "antigravity", "codex"])).toEqual([
      "antigravity",
      "codex",
      "grok",
    ]);
  });
});
