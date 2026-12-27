import { describe, expect, it } from "vitest";

import {
  buildSenderSearchQuery,
  parseRoomSearchQuery,
  resolveRoomSearchQuery,
} from "@/domains/room/roomSearchQuery";
import type { Member, MemberGroup } from "@/services/roomApi";

function member(overrides: Partial<Member> & Pick<Member, "id" | "name">): Member {
  return {
    id: overrides.id,
    name: overrides.name,
    kind: overrides.kind ?? "agent",
    initials: overrides.name.slice(0, 2),
    presence: "available",
    activity: "",
    activitySource: "codex",
    sessionId: overrides.sessionId ?? null,
    groupId: overrides.groupId ?? null,
    observedAt: overrides.observedAt ?? null,
    deletedAt: overrides.deletedAt ?? null,
  };
}

function group(id: string, name: string): MemberGroup {
  return { id, name, parentGroupId: null };
}

describe("roomSearchQuery", () => {
  it("parses multi-word AND terms, quoted exact phrases, escapes, and negated terms", () => {
    const parsed = parseRoomSearchQuery(
      'deploy "exact phrase" -noise -"bad \\"quote\\"\\\\x" "sender:literal" "-dash"',
    );

    expect(parsed.unsatisfiable).toBe(false);
    expect(parsed.terms).toEqual(["deploy", "exact phrase", "sender:literal", "-dash"]);
    expect(parsed.excludeTerms).toEqual(["noise", 'bad "quote"\\x']);
    expect(parsed.senders).toEqual([]);
  });

  it("degrades unknown key:value prefixes, empty operators, invalid dates/seqs/flags, and unclosed quotes to literal terms", () => {
    const parsed = parseRoomSearchQuery(
      'http://example.com:8080/a error:500 sender: -to: after:2026-02-30 seq:abc seq:0 has:unknown -after:2026-12-20 "unclosed text',
    );

    expect(parsed.unsatisfiable).toBe(false);
    expect(parsed.senders).toEqual([]);
    expect(parsed.recipients).toEqual([]);
    expect(parsed.after).toBeNull();
    expect(parsed.before).toBeNull();
    expect(parsed.seqMin).toBeNull();
    expect(parsed.seqMax).toBeNull();
    expect(parsed.hasReply).toBeNull();
    expect(parsed.hasCode).toBeNull();
    expect(parsed.hasImage).toBeNull();
    expect(parsed.terms).toEqual([
      "http://example.com:8080/a",
      "error:500",
      "sender:",
      "-to:",
      "after:2026-02-30",
      "seq:abc",
      "seq:0",
      "has:unknown",
      "-after:2026-12-20",
      '"unclosed text',
    ]);
  });

  it("parses date ranges in local timezone to UTC ISO strings and intersects seq and has flags", () => {
    const onParsed = parseRoomSearchQuery(
      "on:2026-12-26 seq:10..50 seq:20..60 has:reply -has:code",
    );
    expect(onParsed.unsatisfiable).toBe(false);
    expect(onParsed.after).toBe(new Date(2026, 11, 26, 0, 0, 0, 0).toISOString());
    expect(onParsed.before).toBe(new Date(2026, 11, 27, 0, 0, 0, 0).toISOString());
    expect(onParsed.seqMin).toBe(20);
    expect(onParsed.seqMax).toBe(50);
    expect(onParsed.hasReply).toBe(true);
    expect(onParsed.hasCode).toBe(false);
    expect(onParsed.hasImage).toBeNull();

    const singleSeq = parseRoomSearchQuery("after:2026-12-20 before:2026-12-26 seq:42 has:image");
    expect(singleSeq.unsatisfiable).toBe(false);
    expect(singleSeq.after).toBe(new Date(2026, 11, 20, 0, 0, 0, 0).toISOString());
    expect(singleSeq.before).toBe(new Date(2026, 11, 26, 0, 0, 0, 0).toISOString());
    expect(singleSeq.seqMin).toBe(42);
    expect(singleSeq.seqMax).toBe(42);
    expect(singleSeq.hasImage).toBe(true);
  });

  it("resolves active and soft-deleted same-name members, direct IDs, human display aliases, and groups", () => {
    const members: Member[] = [
      member({ id: "u-human", name: "用户", kind: "human" }),
      member({ id: "m-dev-old", name: "开发", deletedAt: "2026-12-20T00:00:00Z" }),
      member({ id: "m-dev-new", name: "开发" }),
      member({ id: "m-qa", name: "QA" }),
    ];
    const groups: MemberGroup[] = [group("g-core", "核心组")];

    const resolved = resolveRoomSearchQuery(
      'SENDER:开发 from:Leon to:核心组 mention:历史旧组 -to:m-qa "SQL 迁移"',
      {
        members,
        groups,
        humanDisplayNames: ["Leon", "You"],
      },
    );

    expect(resolved.unsatisfiable).toBe(false);
    expect(resolved.filters).toEqual({
      senderIds: ["m-dev-old", "m-dev-new", "u-human"],
      groupIds: ["g-core"],
      groupNames: ["核心组", "历史旧组"],
      excludeRecipientIds: ["m-qa"],
      excludeGroupNames: ["m-qa"],
      terms: ["SQL 迁移"],
    });
    expect(resolved.highlightTerms).toEqual(["SQL 迁移"]);

    // Pure filter query leaves highlightTerms empty
    const pureFilter = resolveRoomSearchQuery("sender:me", { members });
    expect(pureFilter.unsatisfiable).toBe(false);
    expect(pureFilter.hasStructuredFilters).toBe(true);
    expect(pureFilter.filters).toEqual({ senderIds: ["u-human"] });
    expect(pureFilter.highlightTerms).toEqual([]);

    const plainText = resolveRoomSearchQuery("普通 关键词", { members });
    expect(plainText.hasStructuredFilters).toBe(false);
  });

  it("marks contradictory or unmatched positive sender queries unsatisfiable without penalizing unmatched negative sender", () => {
    const members: Member[] = [
      member({ id: "m-dev", name: "开发" }),
      member({ id: "m-qa", name: "QA" }),
    ];

    expect(resolveRoomSearchQuery("sender:不存在", { members }).unsatisfiable).toBe(true);
    expect(resolveRoomSearchQuery("sender:开发 -sender:开发", { members }).unsatisfiable).toBe(
      true,
    );
    expect(
      resolveRoomSearchQuery("after:2026-12-26 before:2026-12-20", { members }).unsatisfiable,
    ).toBe(true);
    expect(resolveRoomSearchQuery("seq:200..100", { members }).unsatisfiable).toBe(true);
    expect(resolveRoomSearchQuery("has:reply -has:reply", { members }).unsatisfiable).toBe(true);

    // Excluding a nonexistent member does not make the query unsatisfiable
    const negatedMissing = resolveRoomSearchQuery("-sender:不存在 报错", { members });
    expect(negatedMissing.unsatisfiable).toBe(false);
    expect(negatedMissing.filters).toEqual({ terms: ["报错"] });
    expect(negatedMissing.highlightTerms).toEqual(["报错"]);
  });

  it("formats sender filter queries safely and round-trips spaced or special member names", () => {
    expect(buildSenderSearchQuery("产品")).toBe("sender:产品");
    expect(buildSenderSearchQuery("前端 Worker")).toBe('sender:"前端 Worker"');
    expect(buildSenderSearchQuery('bot:"a"\\b')).toBe('sender:"bot:\\"a\\"\\\\b"');
    expect(buildSenderSearchQuery("   ")).toBe("");

    const members: Member[] = [
      member({ id: "u-1", name: "用户", kind: "human" }),
      member({ id: "m-1", name: "前端 Worker" }),
      member({ id: "m-2", name: 'bot:"a"\\b' }),
    ];

    expect(
      resolveRoomSearchQuery(buildSenderSearchQuery("前端 Worker"), { members }).filters,
    ).toEqual({ senderIds: ["m-1"] });
    expect(
      resolveRoomSearchQuery(buildSenderSearchQuery('bot:"a"\\b'), { members }).filters,
    ).toEqual({ senderIds: ["m-2"] });
    expect(
      resolveRoomSearchQuery(buildSenderSearchQuery("Leon Wang"), {
        members,
        humanDisplayNames: ["Leon Wang"],
      }).filters,
    ).toEqual({ senderIds: ["u-1"] });
  });
});
