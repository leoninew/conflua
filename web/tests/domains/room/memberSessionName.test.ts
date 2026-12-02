import { describe, expect, it } from "vitest";

import {
  memberMarkerIcon,
  memberSessionModel,
  memberSessionName,
  memberSessionRuntime,
} from "@/domains/room/memberSessionName";

import { roomFixture } from "../../fixtures/room";

describe("member session names and runtime icons", () => {
  it("resolves the original session name through the member binding", () => {
    const snapshot = roomFixture();

    expect(memberSessionName({ id: "frontend-worker" }, snapshot.members, snapshot.sessions)).toBe(
      "前端会话",
    );
  });

  it("returns undefined when the bound session is unavailable", () => {
    const snapshot = roomFixture();

    expect(
      memberSessionName({ id: "backend-worker" }, snapshot.members, snapshot.sessions),
    ).toBeUndefined();
  });

  it("resolves the trimmed model from the member's bound session", () => {
    const snapshot = roomFixture();
    snapshot.sessions[0] = { ...snapshot.sessions[0], model: "  provider/model  " };

    expect(memberSessionModel({ id: "frontend-worker" }, snapshot.members, snapshot.sessions)).toBe(
      "provider/model",
    );
    expect(
      memberSessionModel({ id: "backend-worker" }, snapshot.members, snapshot.sessions),
    ).toBeUndefined();
  });

  it.each([undefined, null, "  "])("ignores an absent or blank session model (%s)", (model) => {
    const snapshot = roomFixture();
    snapshot.sessions[0] = { ...snapshot.sessions[0], model };

    expect(
      memberSessionModel({ id: "frontend-worker" }, snapshot.members, snapshot.sessions),
    ).toBeUndefined();
  });

  it("resolves runtime from bound session first and falls back to activitySource", () => {
    const snapshot = roomFixture();
    snapshot.sessions[0] = { ...snapshot.sessions[0], runtime: "antigravity" };
    snapshot.members[1] = { ...snapshot.members[1], activitySource: "codex" };

    expect(
      memberSessionRuntime({ id: "frontend-worker" }, snapshot.members, snapshot.sessions),
    ).toBe("antigravity");

    snapshot.members[2] = { ...snapshot.members[2], activitySource: "codex" };
    expect(
      memberSessionRuntime({ id: "backend-worker" }, snapshot.members, snapshot.sessions),
    ).toBe("codex");

    expect(
      memberSessionRuntime({ id: "user" }, snapshot.members, snapshot.sessions),
    ).toBeUndefined();
  });

  it("maps member kind and runtime to the appropriate icon marker", () => {
    expect(memberMarkerIcon({ kind: "human" }, "codex")).toBe("user");
    expect(memberMarkerIcon({ kind: "agent" }, "codex")).toBe("codex");
    expect(memberMarkerIcon({ kind: "agent" }, "antigravity")).toBe("antigravity");
    expect(memberMarkerIcon({ kind: "agent" }, "grok")).toBe("grok");
    expect(memberMarkerIcon({ kind: "agent" }, "claude")).toBe("claude");
    expect(memberMarkerIcon({ kind: "agent" }, undefined)).toBe("bot");
  });
});
