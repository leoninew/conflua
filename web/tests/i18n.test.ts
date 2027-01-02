import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import en from "@/i18n/en";
import zhCN from "@/i18n/zh-CN";
import { createAppI18n, i18n, translateMessage } from "@/i18n";
import { ApiClientError, describeApiError } from "@/services/api";
import { formatDate, formatMinute, sameLocalDay } from "@/utils/time";

const WEB_SRC_DIR = resolve(dirname(fileURLToPath(import.meta.url)), "../src");

function listSourceFiles(dir: string): string[] {
  const files: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const fullPath = join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name === "i18n") {
        continue;
      }
      files.push(...listSourceFiles(fullPath));
    } else if (/\.(vue|ts|tsx)$/.test(entry.name)) {
      files.push(fullPath);
    }
  }
  return files;
}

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

  it("compiles every translation template in both locales without message-compiler syntax errors", () => {
    const keyParams = entries(en);
    const failures: string[] = [];

    for (const locale of ["en", "zh-CN"] as const) {
      const appI18n = createAppI18n(locale);
      for (const [key, params] of Object.entries(keyParams)) {
        const values = Object.fromEntries(params.map((name) => [name, "sample"]));
        try {
          const rendered = appI18n.global.t(key, values);
          if (typeof rendered !== "string" || rendered.length === 0) {
            failures.push(`${locale}:${key} rendered empty`);
          }
        } catch (error) {
          failures.push(`${locale}:${key} -> ${String(error)}`);
        }
      }
    }

    expect(failures).toEqual([]);
  });

  it("resolves every direct t() key referenced in web/src", () => {
    const validKeys = new Set(Object.keys(entries(zhCN)));
    const directKeyPattern =
      /(?:^|[^a-zA-Z0-9_.$])(?:i18n\.global\.t|\$t|t)\(\s*["']([a-zA-Z0-9_.-]+)["']/gm;
    const missing: string[] = [];

    for (const file of listSourceFiles(WEB_SRC_DIR)) {
      const content = readFileSync(file, "utf8");
      for (const match of content.matchAll(directKeyPattern)) {
        const key = match[1]!;
        if (!validKeys.has(key)) {
          missing.push(`${relative(WEB_SRC_DIR, file)}: ${key}`);
        }
      }
    }

    expect(missing).toEqual([]);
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
    expect(
      i18n.global.t("workspace.gitGraph.tabCommitDiff", { name: "main.ts", sha: "12345678" }),
    ).toBe("main.ts @ 12345678");
    expect(
      i18n.global.t("workspace.gitGraph.tabCommitFile", { name: "main.ts", sha: "12345678" }),
    ).toBe("main.ts @ 12345678");
    expect(i18n.global.t("workspace.gitGraph.uncommittedChanges", { count: 3 })).toBe(
      "未提交更改（3）",
    );
    expect(i18n.global.t("workspace.gitGraph.fileMenuViewFileHistory")).toBe("查看此文件历史");
    expect(
      i18n.global.t("workspace.gitGraph.tabStashDiff", {
        name: "app.ts",
        selector: "stash@{0}",
      }),
    ).toBe("app.ts（stash@{0}）");
    expect(i18n.global.t("workspace.gitGraph.pushForceWithLeaseConfirm")).toContain(
      "--force-with-lease",
    );
    expect(i18n.global.t("workspace.gitGraph.worktreeTooltipChannel", { channel: "wt-a" })).toBe(
      "已检出于 Worktree 频道：wt-a",
    );
    expect(i18n.global.t("workspace.gitGraph.menuQuoteCommit")).toBe("引用提交到聊天");
    expect(i18n.global.t("workspace.mobile.toggleHistory")).toBe("查看提交历史");
    expect(
      i18n.global.t("workspace.mobile.commitDiffSubtitle", {
        parent: "bbbb2222",
        commit: "aaaa1111",
      }),
    ).toBe("bbbb2222 → aaaa1111");
    expect(i18n.global.t("workspace.mobile.commitDiffRootSubtitle", { commit: "aaaa1111" })).toBe(
      "初始提交 · aaaa1111",
    );
    expect(i18n.global.t("workspace.changes.amendLabel")).toContain("Amend");
    expect(i18n.global.t("settings.autoReadHint")).not.toContain("朗读按钮");
    expect(i18n.global.t("details.deleteMessageTitle", { seq: 7 })).toBe("删除消息 #7");
    expect(i18n.global.t("tasks.panel")).toBe("流程");
    expect(i18n.global.t("shortcuts.actions.switchTabTasks")).toBe("切换到流程");
    expect(i18n.global.t("tasks.create")).toBe("添加任务");
    expect(i18n.global.t("channel.clearDescription")).toBe("清空频道描述");
    expect(i18n.global.t("channel.navigation")).toBe("聊天频道");
    expect(i18n.global.t("sidebar.unbound")).toBe("未绑定");
    expect(
      i18n.global.t("common.notificationPrefix", { tone: i18n.global.t("common.success") }),
    ).toBe("已完成：");
    i18n.global.locale.value = "en";
    expect(i18n.global.t("validation.worktreeBaseBranch")).toContain("@{");
    expect(
      i18n.global.t("workspace.gitGraph.tabCommitDiff", { name: "main.ts", sha: "12345678" }),
    ).toBe("main.ts @ 12345678");
    expect(
      i18n.global.t("workspace.gitGraph.tabCommitFile", { name: "main.ts", sha: "12345678" }),
    ).toBe("main.ts @ 12345678");
    expect(i18n.global.t("workspace.gitGraph.uncommittedChanges", { count: 3 })).toBe(
      "Uncommitted Changes (3)",
    );
    expect(i18n.global.t("workspace.gitGraph.fileMenuViewFileHistory")).toBe("View file history");
    expect(
      i18n.global.t("workspace.gitGraph.tabStashDiff", {
        name: "app.ts",
        selector: "stash@{0}",
      }),
    ).toBe("app.ts (stash@{0})");
    expect(i18n.global.t("workspace.gitGraph.pushForceWithLeaseConfirm")).toContain(
      "--force-with-lease",
    );
    expect(i18n.global.t("workspace.gitGraph.worktreeTooltipChannel", { channel: "wt-a" })).toBe(
      "Checked out in worktree channel: wt-a",
    );
    expect(i18n.global.t("workspace.gitGraph.menuQuoteCommit")).toBe("Quote commit to chat");
    expect(i18n.global.t("workspace.mobile.toggleHistory")).toBe("Show commit history");
    expect(
      i18n.global.t("workspace.mobile.commitDiffSubtitle", {
        parent: "bbbb2222",
        commit: "aaaa1111",
      }),
    ).toBe("bbbb2222 → aaaa1111");
    expect(i18n.global.t("workspace.mobile.commitDiffRootSubtitle", { commit: "aaaa1111" })).toBe(
      "Initial commit · aaaa1111",
    );
    expect(i18n.global.t("workspace.changes.amendLabel")).toBe("Amend previous commit");
    expect(i18n.global.t("settings.autoReadHint")).not.toContain("speaker action");
    expect(i18n.global.t("details.deleteMessageTitle", { seq: 7 })).toBe("Delete message #7");
    expect(i18n.global.t("tasks.panel")).toBe("Flow");
    expect(i18n.global.t("shortcuts.actions.switchTabTasks")).toBe("Switch to Flow");
    expect(i18n.global.t("tasks.create")).toBe("New task");
    expect(i18n.global.t("channel.clearDescription")).toBe("Clear channel description");
    expect(i18n.global.t("sidebar.unbound")).toBe("Unbound");
    expect(
      i18n.global.t("common.notificationPrefix", { tone: i18n.global.t("common.success") }),
    ).toBe("Completed: ");
    expect(i18n.global.t("alerts.desktopNotification")).toBe("System notifications");
    expect(i18n.global.t("alerts.description")).not.toContain("desktop notifications");
    expect(i18n.global.t("alerts.permissionUnsupportedHint")).not.toContain(
      "Desktop notifications",
    );
    expect(i18n.global.t("navigation.directRoomName")).toBe("Chats");
    expect(i18n.global.t("setup.directRoomPathLocked")).toContain("locked");
    expect(
      translateMessage(
        describeApiError(
          new ApiClientError("protected", "http_error", {
            code: "system_room_protected",
            status: 409,
          }),
          "errors.remove",
        ),
      ),
    ).toBe("The built-in default chat project cannot be edited or deleted.");
    expect(
      translateMessage(
        describeApiError(
          new ApiClientError("unsupported", "http_error", {
            code: "worktree_not_supported",
            status: 409,
          }),
          "errors.channelCreate",
        ),
      ),
    ).toContain("worktree");

    i18n.global.locale.value = "zh-CN";
    expect(i18n.global.t("navigation.directRoomName")).toBe("对话");
    expect(i18n.global.t("setup.directRoomPathLocked")).toContain("锁定");
    expect(
      translateMessage(
        describeApiError(
          new ApiClientError("protected", "http_error", {
            code: "system_room_protected",
            status: 409,
          }),
          "errors.remove",
        ),
      ),
    ).toContain("内置默认对话项目");
    expect(
      translateMessage(
        describeApiError(
          new ApiClientError("unsupported", "http_error", {
            code: "worktree_not_supported",
            status: 409,
          }),
          "errors.channelCreate",
        ),
      ),
    ).toContain("worktree");
  });
});
