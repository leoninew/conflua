import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { TabsRoot } from "reka-ui";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  effectScope,
  h,
  nextTick,
  proxyRefs,
  ref,
  ssrContextKey,
  watch,
  type SetupContext,
} from "vue";
import { renderToString } from "vue/server-renderer";
import { createI18n } from "vue-i18n";

import RoomConversationHeader from "@/domains/room/RoomConversationHeader.vue";
import { normalizeMainTabForViewport, useRoomPanel } from "@/domains/room/useRoomPanel";
import {
  MobileWorkspaceBrowser,
  MobileWorkspaceViewer,
  isPreviewablePath,
  useWorkspaceMultiRoot,
  type MobileViewerEntry,
  type MonacoReadOnlyViewOptions,
} from "@/domains/workspace";
import en from "@/i18n/en";
import zhCN from "@/i18n/zh-CN";
import { handleMobileBack } from "@/services/mobileBack";
import type { WorkspaceFileResponse } from "@/services/workspaceFilesApi";

const fetchWorkspaceRootsMock = vi.hoisted(() => vi.fn());
const fetchWorkspaceGitChangesMock = vi.hoisted(() => vi.fn());
const fetchWorkspaceTreeMock = vi.hoisted(() => vi.fn());
const fetchWorkspaceFileMock = vi.hoisted(() => vi.fn());
const fetchWorkspaceGitDiffMock = vi.hoisted(() => vi.fn());

vi.mock("@/services/workspaceFilesApi", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    fetchWorkspaceRoots: fetchWorkspaceRootsMock,
    fetchWorkspaceGitChanges: fetchWorkspaceGitChangesMock,
    fetchWorkspaceTree: fetchWorkspaceTreeMock,
    fetchWorkspaceFile: fetchWorkspaceFileMock,
    fetchWorkspaceGitDiff: fetchWorkspaceGitDiffMock,
  };
});

vi.mock("@/domains/workspace/WorkspaceMonacoEditor.vue", () => ({
  default: () => h("div", { "data-stub": "monaco" }),
}));

vi.mock("@/domains/workspace/WorkspaceDiffView.vue", () => ({
  default: () => h("div", { "data-stub": "diff" }),
}));

vi.mock("@/domains/workspace/WorkspaceMarkdownView.vue", () => ({
  default: () => h("div", { "data-stub": "markdown" }),
}));

vi.mock("@/components/ImageLightbox.vue", () => ({
  default: () => null,
}));

function makeI18n(locale: "zh-CN" | "en" = "zh-CN") {
  return createI18n({
    legacy: false,
    locale,
    fallbackLocale: "en",
    messages: {
      "zh-CN": zhCN,
      en,
    },
  });
}

function makeFileResponse(overrides: Partial<WorkspaceFileResponse> = {}): WorkspaceFileResponse {
  return {
    rootId: "main",
    path: "docs/guide.md",
    content: "# Guide",
    size: 42,
    mtimeMs: 1000,
    isBinary: false,
    truncated: false,
    encoding: "utf-8",
    lineEnding: "lf",
    languageHint: "markdown",
    ...overrides,
  };
}

interface MockNode {
  tag: string;
  children: MockNode[];
  parent: MockNode | null;
}

function createMockRenderer() {
  return createRenderer<MockNode, MockNode>({
    createElement: (tag) => ({ tag, children: [], parent: null }),
    createText: () => ({ tag: "#text", children: [], parent: null }),
    createComment: () => ({ tag: "#comment", children: [], parent: null }),
    setText: () => {},
    setElementText: () => {},
    patchProp: () => {},
    insert: (child, parent) => {
      child.parent = parent;
      parent.children.push(child);
    },
    remove: (child) => {
      if (!child.parent) {
        return;
      }
      const idx = child.parent.children.indexOf(child);
      if (idx >= 0) {
        child.parent.children.splice(idx, 1);
      }
      child.parent = null;
    },
    parentNode: (node) => node.parent,
    nextSibling: () => null,
  });
}

async function flushAsync(): Promise<void> {
  await Promise.resolve();
  await nextTick();
  await Promise.resolve();
  await nextTick();
  await Promise.resolve();
  await nextTick();
}

describe("RoomPage mobile workspace integration", () => {
  beforeEach(() => {
    fetchWorkspaceRootsMock.mockReset();
    fetchWorkspaceGitChangesMock.mockReset();
    fetchWorkspaceTreeMock.mockReset();
    fetchWorkspaceFileMock.mockReset();
    fetchWorkspaceGitDiffMock.mockReset();

    fetchWorkspaceRootsMock.mockImplementation(async (roomId: string) => ({
      roomId,
      roots: [
        {
          rootId: "main",
          kind: "main",
          label: "Conflua",
          branch: "develop",
          channelId: null,
          channelName: null,
          path: "/repo/conflua",
          isGitRepo: true,
        },
        {
          rootId: "channel:ch-wt",
          kind: "worktree",
          label: "conflua-wt",
          branch: "feat/mobile",
          channelId: "ch-wt",
          channelName: "mobile-wt",
          path: "/repo/conflua-wt",
          isGitRepo: true,
        },
      ],
    }));
    fetchWorkspaceGitChangesMock.mockImplementation(async (roomId: string) => ({
      roomId,
      totalCount: 0,
      roots: [],
    }));
    fetchWorkspaceTreeMock.mockImplementation(
      async (_roomId: string, opts: { rootId?: string }) => ({
        rootId: opts.rootId ?? "main",
        rootPath: "/repo/conflua",
        currentPath: "",
        entries: [],
        truncated: false,
      }),
    );
  });

  it("exports mobile workspace components and types from the workspace barrel", () => {
    expect(MobileWorkspaceBrowser).toBeTruthy();
    expect(MobileWorkspaceViewer).toBeTruthy();
    const viewOptions: MonacoReadOnlyViewOptions = { mobile: true, wordWrap: "on" };
    expect(viewOptions.mobile).toBe(true);
  });

  it("renders all 5 tabs on mobile and keeps desktop header unchanged", async () => {
    const mobileApp = createSSRApp({
      render: () =>
        h(
          TabsRoot,
          { modelValue: "files" },
          {
            default: () =>
              h(RoomConversationHeader, {
                mobile: true,
                activeMainTab: "files",
                searchExpanded: false,
                searchActive: false,
                searchResultsOpen: false,
                searchLoading: false,
                searchResultCount: 0,
                searchHasMore: false,
                searchActiveIndex: -1,
                searchText: "",
                searchDisabled: false,
                drawerOpen: false,
                isArchivedChannel: false,
                taskCreateDisabled: false,
              }),
          },
        ),
    });
    mobileApp.use(makeI18n("zh-CN"));
    const mobileHtml = await renderToString(mobileApp);
    for (const label of ["频道", "成员", "聊天室", "流程", "文件"]) {
      expect(mobileHtml).toContain(label);
    }

    const desktopApp = createSSRApp({
      render: () =>
        h(
          TabsRoot,
          { modelValue: "chat" },
          {
            default: () =>
              h(RoomConversationHeader, {
                mobile: false,
                activeMainTab: "chat",
                searchExpanded: false,
                searchActive: false,
                searchResultsOpen: false,
                searchLoading: false,
                searchResultCount: 0,
                searchHasMore: false,
                searchActiveIndex: -1,
                searchText: "",
                searchDisabled: false,
                drawerOpen: false,
                isArchivedChannel: false,
                taskCreateDisabled: false,
              }),
          },
        ),
    });
    desktopApp.use(makeI18n("zh-CN"));
    const desktopHtml = await renderToString(desktopApp);
    expect(desktopHtml).toContain("trigger-chat");
    expect(desktopHtml).toContain("trigger-tasks");
    expect(desktopHtml).not.toContain("trigger-channels");
    expect(desktopHtml).not.toContain("trigger-members");
    expect(desktopHtml).not.toContain("trigger-files");
  });

  it("wires RoomPage.vue with lazy loading, keep-alive guards, channel/share cleanup, and fullscreen viewer", () => {
    const roomPageSource = readFileSync(
      resolve(process.cwd(), "src/domains/room/RoomPage.vue"),
      "utf-8",
    );

    expect(roomPageSource).toContain(':workspace-links-enabled="true"');
    expect(roomPageSource).toContain('<TabsContent v-if="mobile" value="files"');
    expect(roomPageSource).toContain(
      ":active=\"active && mobile && activeMainTab === 'files' && !mobileViewerOpen\"",
    );
    expect(roomPageSource).toContain("<MobileWorkspaceViewer");
    expect(roomPageSource).toContain(':open="active && mobile && mobileViewerOpen"');
    expect(roomPageSource).toContain("mobileWorkspaceActivatedRoomId");
    expect(roomPageSource).toContain("if (!mobile.value && mobileViewerOpen.value)");

    // Ensure KeepAlive deactivation, same-room channel switch, and Android share close viewer
    expect(roomPageSource).toMatch(
      /onBeforeOpenChannel:\s*\(\)\s*=>\s*\{\s*closeMobileViewer\(\);/,
    );
    expect(roomPageSource).toMatch(/onPauseReads:\s*\(\)\s*=>\s*\{\s*closeMobileViewer\(\);/);
    expect(roomPageSource).toMatch(
      /tryApplyPendingShare[\s\S]{0,600}if \(mobile\.value\)\s*\{\s*closeMobileViewer\(\);/,
    );
  });

  it("releases MobileWorkspaceViewer back handler when RoomPage becomes inactive", async () => {
    const scope = effectScope();
    const active = ref(true);
    const mobile = ref(true);
    const mobileViewerOpen = ref(true);
    const roomIdRef = ref("room-1");
    const workspaceStore = scope.run(() =>
      useWorkspaceMultiRoot({
        roomId: () => roomIdRef.value,
        autoLoad: false,
      }),
    )!;
    fetchWorkspaceFileMock.mockResolvedValueOnce(makeFileResponse());

    const originalSetup = (
      MobileWorkspaceViewer as unknown as {
        setup: (props: Record<string, unknown>, ctx: SetupContext) => Record<string, unknown>;
      }
    ).setup;
    const wrapped = {
      props: (MobileWorkspaceViewer as unknown as { props: unknown }).props,
      emits: (MobileWorkspaceViewer as unknown as { emits: unknown }).emits,
      setup(props: Record<string, unknown>, ctx: SetupContext) {
        originalSetup(props, ctx);
        return () => h("div");
      },
    };
    const closeSpy = vi.fn(() => {
      mobileViewerOpen.value = false;
    });

    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", children: [], parent: null };
    const app = renderer.createApp({
      render: () =>
        h(wrapped, {
          open: active.value && mobile.value && mobileViewerOpen.value,
          workspace: workspaceStore,
          initialEntry: {
            rootId: "main",
            path: "docs/guide.md",
            viewKind: "preview",
            source: "chat",
          },
          onClose: closeSpy,
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(makeI18n("zh-CN"));
    app.mount(container);

    await flushAsync();
    // Deactivating RoomPage closes viewer open prop and stops hijacking hardware back
    active.value = false;
    await flushAsync();
    expect(handleMobileBack()).toBe(false);
    expect(closeSpy).not.toHaveBeenCalled();

    app.unmount();
    scope.stop();
  });

  it("lazy-loads workspace data on mobile, opens viewer without switching chat tab, and normalizes on desktop resize", async () => {
    const scope = effectScope();
    const mobile = ref(true);
    const currentRoomId = ref<string | undefined>("room-1");
    const activeChannel = ref({
      id: "ch-wt",
      status: "active",
      workspaceKind: "worktree",
    });
    const mobileWorkspaceActivatedRoomId = ref("");
    const mobileViewerOpen = ref(false);
    const mobileViewerEntry = ref<MobileViewerEntry | null>(null);

    const panel = useRoomPanel(
      () => [],
      () => activeChannel.value.id,
      "chat",
    );

    const workspaceStore = scope.run(() =>
      useWorkspaceMultiRoot({
        roomId: () => {
          const roomId = currentRoomId.value ?? "";
          if (!mobile.value) {
            return roomId;
          }
          return roomId && mobileWorkspaceActivatedRoomId.value === roomId ? roomId : "";
        },
        activeChannelId: () => activeChannel.value.id,
        autoLoad: true,
      }),
    )!;

    scope.run(() => {
      watch(
        currentRoomId,
        (nextRoomId, prevRoomId) => {
          if (nextRoomId !== prevRoomId) {
            mobileWorkspaceActivatedRoomId.value = "";
            mobileViewerOpen.value = false;
            mobileViewerEntry.value = null;
          }
        },
        { flush: "sync" },
      );

      watch(
        [mobile, panel.mainTab, currentRoomId],
        ([isMobile, tab, roomId]) => {
          if (isMobile && tab === "files" && roomId) {
            mobileWorkspaceActivatedRoomId.value = roomId;
          }
        },
        { immediate: true, flush: "sync" },
      );

      watch(
        mobile,
        (isMobile) => {
          if (!isMobile && mobileViewerOpen.value) {
            mobileViewerOpen.value = false;
            mobileViewerEntry.value = null;
          }
          const normalized = normalizeMainTabForViewport(panel.mainTab.value, isMobile);
          if (normalized !== panel.mainTab.value) {
            panel.mainTab.value = normalized;
          }
        },
        { flush: "sync" },
      );
    });

    await flushAsync();
    // Entering a room on mobile chat triggers zero workspace requests
    expect(fetchWorkspaceRootsMock).not.toHaveBeenCalled();
    expect(fetchWorkspaceGitChangesMock).not.toHaveBeenCalled();

    // Switching to files tab activates lazy loading once
    panel.mainTab.value = "files";
    await flushAsync();
    expect(mobileWorkspaceActivatedRoomId.value).toBe("room-1");
    expect(fetchWorkspaceRootsMock).toHaveBeenCalledTimes(1);
    expect(fetchWorkspaceGitChangesMock).toHaveBeenCalledTimes(1);

    // Switching back to chat keeps cache alive without refetching
    panel.mainTab.value = "chat";
    await flushAsync();
    expect(fetchWorkspaceRootsMock).toHaveBeenCalledTimes(1);

    // Clicking a chat file path with line opens viewer in source mode on worktree root without switching tab
    const resolveRootId = () =>
      activeChannel.value.status === "active" && activeChannel.value.workspaceKind === "worktree"
        ? `channel:${activeChannel.value.id}`
        : "main";

    const openChatPath = (path: string, line?: number) => {
      mobileWorkspaceActivatedRoomId.value = currentRoomId.value ?? "";
      mobileViewerEntry.value = {
        rootId: resolveRootId(),
        path,
        viewKind: line !== undefined ? "source" : isPreviewablePath(path) ? "preview" : "source",
        ...(line !== undefined ? { line } : {}),
        source: "chat",
      };
      mobileViewerOpen.value = true;
    };

    openChatPath("src/app.ts", 18);
    expect(panel.mainTab.value).toBe("chat");
    expect(mobileViewerOpen.value).toBe(true);
    expect(mobileViewerEntry.value).toEqual({
      rootId: "channel:ch-wt",
      path: "src/app.ts",
      viewKind: "source",
      line: 18,
      source: "chat",
    });

    // Switching room resets lazy activation and closes viewer
    currentRoomId.value = "room-2";
    await flushAsync();
    expect(mobileWorkspaceActivatedRoomId.value).toBe("");
    expect(mobileViewerOpen.value).toBe(false);
    expect(fetchWorkspaceRootsMock).toHaveBeenCalledTimes(1);

    // Opening a markdown link without line from chat in room-2 on regular channel targets main root + preview
    activeChannel.value = { id: "ch-main", status: "active", workspaceKind: "main" };
    openChatPath("docs/guide.md");
    await flushAsync();
    expect(mobileWorkspaceActivatedRoomId.value).toBe("room-2");
    expect(fetchWorkspaceRootsMock).toHaveBeenCalledTimes(2);
    expect(mobileViewerEntry.value).toEqual({
      rootId: "main",
      path: "docs/guide.md",
      viewKind: "preview",
      source: "chat",
    });

    // Expanding viewport to desktop closes mobile viewer and normalizes files tab back to chat
    panel.mainTab.value = "files";
    mobile.value = false;
    await flushAsync();
    expect(mobileViewerOpen.value).toBe(false);
    expect(panel.mainTab.value).toBe("chat");

    // Desktop room switch eagerly loads workspace roots & changes (zero regression)
    currentRoomId.value = "room-3";
    await flushAsync();
    expect(fetchWorkspaceRootsMock).toHaveBeenCalledTimes(3);
    expect(fetchWorkspaceRootsMock).toHaveBeenLastCalledWith("room-3", expect.anything());
    expect(workspaceStore.roomId.value).toBe("room-3");

    scope.stop();
  });

  it("loads MobileWorkspaceViewer when roomId transitions from empty to real roomId", async () => {
    const scope = effectScope();
    const roomIdRef = ref("");
    const workspaceStore = scope.run(() =>
      useWorkspaceMultiRoot({
        roomId: () => roomIdRef.value,
        autoLoad: false,
      }),
    )!;

    fetchWorkspaceFileMock.mockResolvedValueOnce(makeFileResponse());

    const originalSetup = (
      MobileWorkspaceViewer as unknown as {
        setup: (props: Record<string, unknown>, ctx: SetupContext) => Record<string, unknown>;
      }
    ).setup;
    let captured:
      | {
          fileData: WorkspaceFileResponse | null;
        }
      | undefined;

    const wrapped = {
      props: (MobileWorkspaceViewer as unknown as { props: unknown }).props,
      emits: (MobileWorkspaceViewer as unknown as { emits: unknown }).emits,
      setup(props: Record<string, unknown>, ctx: SetupContext) {
        captured = proxyRefs(originalSetup(props, ctx)) as unknown as {
          fileData: WorkspaceFileResponse | null;
        };
        return () => h("div");
      },
    };

    const closeSpy = vi.fn();
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", children: [], parent: null };
    const app = renderer.createApp({
      render: () =>
        h(wrapped, {
          open: true,
          workspace: workspaceStore,
          initialEntry: {
            rootId: "main",
            path: "docs/guide.md",
            viewKind: "preview",
            source: "chat",
          },
          onClose: closeSpy,
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(makeI18n("zh-CN"));
    app.mount(container);

    await flushAsync();
    expect(fetchWorkspaceFileMock).not.toHaveBeenCalled();

    // Activate roomId after viewer is already mounted -> watcher must trigger load
    roomIdRef.value = "room-1";
    await flushAsync();
    expect(fetchWorkspaceFileMock).toHaveBeenCalledTimes(1);
    expect(captured?.fileData?.content).toBe("# Guide");

    // Hardware back closes viewer cleanly
    expect(handleMobileBack()).toBe(true);
    expect(closeSpy).toHaveBeenCalledTimes(1);

    app.unmount();
    scope.stop();
  });
});
