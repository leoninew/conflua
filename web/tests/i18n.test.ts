import { describe, expect, it } from "vitest";

import en from "@/i18n/en";
import zhCN from "@/i18n/zh-CN";
import { i18n, translateMessage } from "@/i18n";
import { formatDate, formatMinute, sameLocalDay } from "@/utils/time";

function entries(value: Record<string, unknown>, prefix = ""): Record<string, string[]> {
  return Object.fromEntries(
    Object.entries(value).flatMap(([key, item]) => {
      const path = prefix ? `${prefix}.${key}` : key;
      if (typeof item === "string") {
        return [[path, [...item.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort()]];
      }
      return Object.entries(entries(item as Record<string, unknown>, path));
    }),
  );
}

describe("translations", () => {
  it("groups equal instants and crosses midnight in local time with explicit-offset input", () => {
    const previous = new Date(2026, 10, 19, 23, 59).toISOString();
    const next = new Date(2026, 10, 20, 0, 1).toISOString();
    const nextWithOffset = `${new Date(Date.parse(next) + 8 * 60 * 60 * 1000).toISOString().slice(0, -1)}+08:00`;

    expect(formatMinute(previous)).toBe("23:59");
    expect(formatMinute(next)).toBe("00:01");
    expect(formatMinute(nextWithOffset)).toBe("00:01");
    expect(sameLocalDay(previous, next)).toBe(false);
    expect(sameLocalDay(next, nextWithOffset)).toBe(true);
  });
  it("has matching keys and interpolation parameters", () => {
    expect(entries(zhCN)).toEqual(entries(en));
  });

  it("renders existing descriptors and dates in the current language", () => {
    const descriptor = { key: "settings.loadFailed", requestId: "req1" };
    i18n.global.locale.value = "en";
    const english = translateMessage(descriptor);
    const englishDate = formatDate("2026-01-02T12:00:00");
    i18n.global.locale.value = "zh-CN";
    expect(translateMessage(descriptor)).not.toBe(english);
    expect(translateMessage(descriptor)).toContain("req1");
    expect(formatDate("2026-01-02T12:00:00")).not.toBe(englishDate);
    expect(sameLocalDay("2026-01-02T12:00:00", "2026-01-02T23:00:00")).toBe(true);
    i18n.global.locale.value = "en";
    expect(i18n.global.t("member.you")).toBe("User");
    expect(i18n.global.t("sidebar.allMembers")).toBe("All");
    expect(i18n.global.t("member.session", { name: "Frontend session" })).toBe("Frontend session");
    expect(i18n.global.t("settings.appearanceTitle")).toBe("Appearance");
    expect(i18n.global.t("gateways.relayTitle")).toBe("GATE");
    expect(i18n.global.t("peers.localTag")).toBe("LOCAL");
    expect(i18n.global.t("peers.channel.lan")).toBe("LAN");
    expect(i18n.global.t("peers.channel.gate")).toBe("GATE");
    expect(i18n.global.t("remoteAccess.lanTitle")).toBe("LAN");
    expect(i18n.global.t("remoteAccess.lanDisabledOption")).toBe("Disabled");
    expect(i18n.global.t("remoteAccess.localAddressesTitle")).toBe("Connection addresses");
    expect(i18n.global.t("remoteAccess.source.lan")).toBe("LAN");
    expect(i18n.global.t("remoteAccess.source.gate")).toBe("GATE");
    expect(i18n.global.t("remoteAccess.authTitle")).toBe("Authorization");
    expect(i18n.global.t("peers.missingServerDeviceId")).toContain("Settings → Connection");
    expect(i18n.global.t("remoteAccess.pendingNotice", { device: "iPhone" })).toBe(
      "Pairing request from iPhone",
    );
    expect(i18n.global.t("remoteAccess.dismissPendingNotice")).toBe("Dismiss pairing notice");
    i18n.global.locale.value = "zh-CN";
    expect(i18n.global.t("member.you")).toBe("用户");
    expect(i18n.global.t("sidebar.allMembers")).toBe("全部");
    expect(i18n.global.t("member.session", { name: "前端会话" })).toBe("前端会话");
    expect(i18n.global.t("settings.appearanceTitle")).toBe("外观");
    expect(i18n.global.t("gateways.relayTitle")).toBe("网关");
    expect(i18n.global.t("peers.localTag")).toBe("本机");
    expect(i18n.global.t("peers.channel.lan")).toBe("局域网");
    expect(i18n.global.t("peers.channel.gate")).toBe("网关");
    expect(i18n.global.t("remoteAccess.lanTitle")).toBe("局域网");
    expect(i18n.global.t("remoteAccess.lanDisabledOption")).toBe("不启用");
    expect(i18n.global.t("remoteAccess.localAddressesTitle")).toBe("连接地址");
    expect(i18n.global.t("remoteAccess.source.lan")).toBe("局域网");
    expect(i18n.global.t("remoteAccess.source.gate")).toBe("网关");
    expect(i18n.global.t("remoteAccess.authTitle")).toBe("授权管理");
    expect(i18n.global.t("peers.missingServerDeviceId")).toContain("「设置 → 连接」");
    expect(i18n.global.t("remoteAccess.pendingNotice", { device: "iPhone" })).toBe(
      "来自 iPhone 的配对请求",
    );
    expect(i18n.global.t("remoteAccess.dismissPendingNotice")).toBe("关闭配对提示");
    expect(i18n.global.t("validation.worktreeBaseBranch")).toContain("@{");
    expect(i18n.global.t("settings.autoReadHint")).not.toContain("朗读按钮");
    expect(i18n.global.t("details.deleteMessageTitle", { seq: 7 })).toBe("删除消息 #7");
    expect(i18n.global.t("tasks.panel")).toBe("流程");
    expect(i18n.global.t("shortcuts.actions.switchTabTasks")).toBe("切换到流程");
    expect(i18n.global.t("tasks.create")).toBe("添加任务");
    i18n.global.locale.value = "en";
    expect(i18n.global.t("validation.worktreeBaseBranch")).toContain("@{");
    expect(i18n.global.t("settings.autoReadHint")).not.toContain("speaker action");
    expect(i18n.global.t("details.deleteMessageTitle", { seq: 7 })).toBe("Delete message #7");
    expect(i18n.global.t("tasks.panel")).toBe("Flow");
    expect(i18n.global.t("shortcuts.actions.switchTabTasks")).toBe("Switch to Flow");
    expect(i18n.global.t("tasks.create")).toBe("New task");
  });
});
