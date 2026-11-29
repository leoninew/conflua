import { describe, expect, it } from "vitest";

import {
  existingSessionStatusKey,
  existingSessionUnavailableReasonKey,
  isSelectableExistingSession,
  partitionExistingSessions,
} from "@/domains/room/sessionCandidates";
import type { SessionCandidate } from "@/services/roomApi";

function candidate(overrides: Partial<SessionCandidate> = {}): SessionCandidate {
  return {
    id: "sess-1",
    name: "Session 1",
    provider: "codex",
    runtime: "codex",
    presence: "available",
    observedAt: null,
    archived: false,
    memberId: null,
    joinedChannels: [],
    usable: true,
    unavailableReason: null,
    unavailableReasonCode: null,
    ...overrides,
  };
}

describe("sessionCandidates", () => {
  it("keeps codex session usability rules unchanged", () => {
    const idle = candidate({ id: "c1", runtime: "codex", usable: true, presence: "available" });
    const busy = candidate({ id: "c2", runtime: "codex", usable: true, presence: "busy" });
    const offline = candidate({ id: "c3", runtime: "codex", usable: true, presence: "offline" });
    const disconnected = candidate({
      id: "c4",
      runtime: "codex",
      usable: false,
      presence: "offline",
      unavailableReasonCode: "session_not_connected",
    });

    const result = partitionExistingSessions([idle, busy, offline, disconnected], "codex");
    expect(result.available.map((item) => item.id)).toEqual(["c1", "c2", "c3"]);
    expect(result.unavailable.map((item) => item.id)).toEqual(["c4"]);
  });

  it("partitions antigravity offline and unusable sessions into unavailable", () => {
    const onlineIdle = candidate({
      id: "a1",
      provider: "antigravity",
      runtime: "antigravity",
      usable: true,
      presence: "available",
    });
    const onlineBusy = candidate({
      id: "a2",
      provider: "antigravity",
      runtime: "antigravity",
      usable: true,
      presence: "busy",
    });
    const offlineHistorical = candidate({
      id: "a3",
      provider: "antigravity",
      runtime: "antigravity",
      usable: true,
      presence: "offline",
    });
    const unusableOnline = candidate({
      id: "a4",
      provider: "antigravity",
      runtime: "antigravity",
      usable: false,
      presence: "unknown",
      unavailableReasonCode: "session_not_connected",
    });

    const result = partitionExistingSessions(
      [onlineIdle, onlineBusy, offlineHistorical, unusableOnline],
      "antigravity",
    );
    expect(result.available.map((item) => item.id)).toEqual(["a1", "a2"]);
    expect(result.unavailable.map((item) => item.id)).toEqual(["a3", "a4"]);
  });

  it("falls back to activeRuntime when session.runtime is omitted", () => {
    const offlineWithoutRuntime = candidate({
      runtime: undefined,
      usable: true,
      presence: "offline",
    });

    expect(isSelectableExistingSession(offlineWithoutRuntime, "antigravity")).toBe(false);
    expect(isSelectableExistingSession(offlineWithoutRuntime, "codex")).toBe(true);
  });

  it("resolves status keys for antigravity offline and codex states", () => {
    expect(
      existingSessionStatusKey(
        candidate({ runtime: "antigravity", usable: true, presence: "offline" }),
        "antigravity",
      ),
    ).toBe("sidebar.offline");
    expect(
      existingSessionStatusKey(
        candidate({
          runtime: "antigravity",
          usable: false,
          presence: "offline",
          unavailableReasonCode: "session_not_connected",
        }),
        "antigravity",
      ),
    ).toBe("sidebar.offline");
    expect(
      existingSessionStatusKey(
        candidate({ runtime: "antigravity", usable: false, presence: "offline", archived: true }),
        "antigravity",
      ),
    ).toBe("session.archived");
    expect(
      existingSessionStatusKey(
        candidate({
          runtime: "codex",
          usable: false,
          presence: "offline",
          unavailableReasonCode: "session_not_connected",
        }),
        "codex",
      ),
    ).toBe("session.notConnected");
    expect(
      existingSessionStatusKey(
        candidate({
          runtime: "codex",
          usable: false,
          unavailableReasonCode: "session_error",
        }),
        "codex",
      ),
    ).toBe("session.error");
    expect(
      existingSessionStatusKey(
        candidate({ runtime: "antigravity", usable: true, presence: "busy" }),
        "antigravity",
      ),
    ).toBe("session.busy");
    expect(
      existingSessionStatusKey(
        candidate({ runtime: "antigravity", usable: true, presence: "available" }),
        "antigravity",
      ),
    ).toBe("session.idle");
  });

  it("resolves antigravity-specific unavailable reasons without leaking codex daemon copy", () => {
    const knownKeys = new Set([
      "session.session_archived",
      "session.session_error",
      "session.session_not_connected",
    ]);
    const hasTranslation = (key: string) => knownKeys.has(key);

    expect(
      existingSessionUnavailableReasonKey(
        candidate({
          runtime: "antigravity",
          presence: "offline",
          unavailableReasonCode: "session_not_connected",
        }),
        "antigravity",
        hasTranslation,
      ),
    ).toBe("session.antigravityOffline");

    expect(
      existingSessionUnavailableReasonKey(
        candidate({
          runtime: undefined,
          presence: "offline",
          unavailableReasonCode: null,
        }),
        "antigravity",
        hasTranslation,
      ),
    ).toBe("session.antigravityOffline");

    expect(
      existingSessionUnavailableReasonKey(
        candidate({
          runtime: "antigravity",
          presence: "unknown",
          unavailableReasonCode: "session_not_connected",
        }),
        "antigravity",
        hasTranslation,
      ),
    ).toBe("session.antigravityNotConnected");

    expect(
      existingSessionUnavailableReasonKey(
        candidate({
          runtime: "codex",
          presence: "offline",
          unavailableReasonCode: "session_not_connected",
        }),
        "codex",
        hasTranslation,
      ),
    ).toBe("session.session_not_connected");

    expect(
      existingSessionUnavailableReasonKey(
        candidate({
          runtime: "antigravity",
          presence: "unknown",
          unavailableReasonCode: "unmapped_code",
        }),
        "antigravity",
        hasTranslation,
      ),
    ).toBe("session.unavailableReason");
  });
});
