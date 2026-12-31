import { describe, expect, it } from "vitest";

import {
  isExternalMember,
  isUnboundAgentMember,
  resolveMemberHostingMode,
  resolveMemberStatusHint,
  resolveMemberStatusHintKey,
} from "@/domains/room/memberStatusHint";
import { createAppI18n } from "@/i18n";

describe("memberStatusHint", () => {
  it("returns undefined for non-agent or non-unknown members", () => {
    const i18n = createAppI18n("zh-CN");
    const t = (key: string) => i18n.global.t(key);

    expect(
      resolveMemberStatusHint(
        { kind: "human", presence: "unknown", activity: "未绑定会话", sessionId: null },
        t,
      ),
    ).toBeUndefined();
    expect(
      resolveMemberStatusHint(
        { kind: "agent", presence: "available", activity: "Codex 会话已不存在", sessionId: "s1" },
        t,
      ),
    ).toBeUndefined();
    expect(
      resolveMemberStatusHint(
        { kind: "agent", presence: "offline", activity: "会话已离线", sessionId: "s1" },
        t,
      ),
    ).toBeUndefined();
  });

  it.each([
    {
      name: "unbound without sessionId",
      member: {
        kind: "agent" as const,
        presence: "unknown" as const,
        activity: "",
        sessionId: null,
      },
      expectedKey: "member.statusHint.unbound",
    },
    {
      name: "codex session missing",
      member: {
        kind: "agent" as const,
        presence: "unknown" as const,
        activity:
          "Codex 会话已不存在（未产生对话的会话不会持久化，重启后会自动清除且无法恢复），请解绑或添加会话",
        sessionId: "019d0000-0000-7000-8000-000000000001",
      },
      expectedKey: "member.statusHint.codexSessionMissing",
    },
    {
      name: "session error",
      member: {
        kind: "agent" as const,
        presence: "unknown" as const,
        activity: "会话状态异常，无法继续接收投递",
        sessionId: "019d0000-0000-7000-8000-000000000002",
      },
      expectedKey: "member.statusHint.sessionError",
    },
    {
      name: "session archived",
      member: {
        kind: "agent" as const,
        presence: "unknown" as const,
        activity: "会话已归档，请先恢复后再投递",
        sessionId: "019d0000-0000-7000-8000-000000000003",
      },
      expectedKey: "member.statusHint.sessionArchived",
    },
    {
      name: "codex not connected",
      member: {
        kind: "agent" as const,
        presence: "unknown" as const,
        activity: "未能核验原会话的当前接入状态；请使用共享 daemon 打开后刷新",
        sessionId: "019d0000-0000-7000-8000-000000000004",
      },
      expectedKey: "member.statusHint.codexNotConnected",
    },
  ])("maps $name to localized zh-CN and en hints", ({ member, expectedKey }) => {
    expect(resolveMemberStatusHintKey(member)).toBe(expectedKey);

    for (const locale of ["zh-CN", "en"] as const) {
      const i18n = createAppI18n(locale);
      const t = (key: string) => i18n.global.t(key);
      const hint = resolveMemberStatusHint(member, t);
      expect(hint).toBe(i18n.global.t(expectedKey));
      expect(hint).not.toBe(expectedKey);
    }
  });

  it("falls back to trimmed raw activity for unrecognized unknown agent diagnostics", () => {
    const i18n = createAppI18n("en");
    const t = (key: string) => i18n.global.t(key);

    expect(
      resolveMemberStatusHint(
        {
          kind: "agent",
          presence: "unknown",
          activity: "  Custom diagnostic hint  ",
          sessionId: "s-custom",
        },
        t,
      ),
    ).toBe("Custom diagnostic hint");
    expect(
      resolveMemberStatusHint(
        {
          kind: "agent",
          presence: "unknown",
          activity: "   ",
          sessionId: "s-empty",
        },
        t,
      ),
    ).toBeUndefined();
  });

  it("identifies unbound agent members only when agent has no sessionId and unknown presence", () => {
    expect(isUnboundAgentMember({ kind: "agent", sessionId: null, presence: "unknown" })).toBe(
      true,
    );
    expect(isUnboundAgentMember({ kind: "agent", sessionId: "", presence: "unknown" })).toBe(true);
    expect(isUnboundAgentMember({ kind: "agent", sessionId: "sess-1", presence: "unknown" })).toBe(
      false,
    );
    expect(isUnboundAgentMember({ kind: "agent", sessionId: null, presence: "offline" })).toBe(
      false,
    );
    expect(isUnboundAgentMember({ kind: "human", sessionId: null, presence: "unknown" })).toBe(
      false,
    );
    expect(
      isUnboundAgentMember({
        kind: "agent",
        sessionId: null,
        presence: "unknown",
        hostingMode: "external",
      }),
    ).toBe(false);
  });

  it("identifies external members and provides localized external status hints instead of offline/error diagnostics", () => {
    expect(resolveMemberHostingMode(undefined)).toBe("managed");
    expect(resolveMemberHostingMode({ hostingMode: "managed" })).toBe("managed");
    expect(resolveMemberHostingMode({ hostingMode: "external" })).toBe("external");
    expect(isExternalMember({ hostingMode: "external" })).toBe(true);
    expect(isExternalMember({ hostingMode: undefined })).toBe(false);

    const externalAgent = {
      kind: "agent" as const,
      presence: "offline" as const,
      activity: "会话离线",
      sessionId: "sess-ext",
      hostingMode: "external" as const,
    };
    expect(resolveMemberStatusHintKey(externalAgent)).toBe("member.statusHint.external");

    for (const locale of ["zh-CN", "en"] as const) {
      const i18n = createAppI18n(locale);
      const t = (key: string) => i18n.global.t(key);
      expect(resolveMemberStatusHint(externalAgent, t)).toBe(
        i18n.global.t("member.statusHint.external"),
      );
    }
  });
});
