import { describe, expect, it } from "vitest";

import {
  existingSessionStatusKey,
  existingSessionUnavailableReasonKey,
  filterExistingSessions,
  isSelectableExistingSession,
  orderExistingSessions,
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

  it("keeps usable offline antigravity sessions selectable while collapsing unusable ones", () => {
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
    expect(result.available.map((item) => item.id)).toEqual(["a1", "a2", "a3"]);
    expect(result.unavailable.map((item) => item.id)).toEqual(["a4"]);
  });

  it("allows selectable offline sessions across runtimes when backend marks them usable", () => {
    const offlineWithoutRuntime = candidate({
      runtime: undefined,
      usable: true,
      presence: "offline",
    });
    const unusableWithoutRuntime = candidate({
      runtime: undefined,
      usable: false,
      presence: "unknown",
    });

    expect(isSelectableExistingSession(offlineWithoutRuntime, "antigravity")).toBe(true);
    expect(isSelectableExistingSession(offlineWithoutRuntime, "codex")).toBe(true);
    expect(isSelectableExistingSession(unusableWithoutRuntime, "antigravity")).toBe(false);
    expect(isSelectableExistingSession(unusableWithoutRuntime, "codex")).toBe(false);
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
          presence: "unknown",
          unavailableReasonCode: "session_not_connected",
        }),
        "antigravity",
      ),
    ).toBe("session.notConnected");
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
          runtime: undefined,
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

  it("orders online sessions before offline while preserving backend recency order", () => {
    const offlineNewest = candidate({ id: "0000-newest", presence: "offline", name: "Newest Off" });
    const onlineBusy = candidate({ id: "1111-busy", presence: "busy", name: "Busy Online" });
    const offlineOlder = candidate({ id: "ffff-older", presence: "offline", name: "Older Off" });
    const onlineIdle = candidate({ id: "2222-idle", presence: "available", name: "Idle Online" });

    const ordered = orderExistingSessions([offlineNewest, onlineBusy, offlineOlder, onlineIdle]);
    expect(ordered.map((item) => item.id)).toEqual([
      "1111-busy",
      "2222-idle",
      "0000-newest",
      "ffff-older",
    ]);
  });

  it("filters existing sessions by title or session id case-insensitively", () => {
    const sessions = [
      candidate({ id: "94540b4f-1f78", name: "Adb Apk Debug Suffix" }),
      candidate({ id: "447ebfd7-152d", name: "Device Switching UI Redesign" }),
    ];

    expect(filterExistingSessions(sessions, "")).toHaveLength(2);
    expect(filterExistingSessions(sessions, "  debug ").map((item) => item.id)).toEqual([
      "94540b4f-1f78",
    ]);
    expect(filterExistingSessions(sessions, "447EBFD7").map((item) => item.id)).toEqual([
      "447ebfd7-152d",
    ]);
    expect(filterExistingSessions(sessions, "nomatch")).toEqual([]);
  });
});
