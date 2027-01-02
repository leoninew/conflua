import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, effectScope, h, type EffectScope } from "vue";
import { renderToString } from "vue/server-renderer";

import type {
  UseWorkspaceGitGraphOptions,
  WorkspaceGitGraphStore,
} from "@/domains/workspace/useWorkspaceGitGraph";

let injectedGitGraphStore: WorkspaceGitGraphStore | null = null;

vi.mock("@/services/workspaceFilesApi", () => ({
  fetchWorkspaceGitRefs: vi.fn(),
  fetchWorkspaceGitLog: vi.fn(),
  fetchWorkspaceGitCommitDetail: vi.fn(),
  fetchWorkspaceGitCommitDiff: vi.fn(),
  postWorkspaceGitFetch: vi.fn(),
  postWorkspaceGitPull: vi.fn(),
  postWorkspaceGitPush: vi.fn(),
  postWorkspaceGitCheckout: vi.fn(),
  postWorkspaceGitCreateBranch: vi.fn(),
  postWorkspaceGitDeleteBranch: vi.fn(),
  postWorkspaceGitMerge: vi.fn(),
  postWorkspaceGitCherryPick: vi.fn(),
  postWorkspaceGitAbort: vi.fn(),
}));

vi.mock("@/domains/workspace/useWorkspaceGitGraph", async (importOriginal) => {
  const actual = (await importOriginal()) as {
    useWorkspaceGitGraph: (options: UseWorkspaceGitGraphOptions) => WorkspaceGitGraphStore;
  };
  return {
    ...actual,
    useWorkspaceGitGraph: (options: UseWorkspaceGitGraphOptions) =>
      injectedGitGraphStore ?? actual.useWorkspaceGitGraph(options),
  };
});

import { createAppI18n } from "@/i18n";
import {
  fetchWorkspaceGitCommitDetail,
  fetchWorkspaceGitLog,
  fetchWorkspaceGitRefs,
} from "@/services/workspaceFilesApi";
import type { WorkspaceGitCommitDetailResponse, WorkspaceRoot } from "@/services/workspaceFilesApi";
import { useWorkspaceGitGraph } from "@/domains/workspace/useWorkspaceGitGraph";
import { useWorkspaceMultiRoot } from "@/domains/workspace/useWorkspaceMultiRoot";
import WorkspaceGitCommitDetail from "@/domains/workspace/WorkspaceGitCommitDetail.vue";
import WorkspaceGitGraphView from "@/domains/workspace/WorkspaceGitGraphView.vue";

const mockedRefs = vi.mocked(fetchWorkspaceGitRefs);
const mockedLog = vi.mocked(fetchWorkspaceGitLog);
const mockedDetail = vi.mocked(fetchWorkspaceGitCommitDetail);

const SAMPLE_ROOT: WorkspaceRoot = {
  rootId: "main",
  kind: "main",
  label: "Conflua",
  branch: "develop",
  channelId: null,
  channelName: null,
  path: "D:/repo/conflua",
  isGitRepo: true,
};

const SAMPLE_DETAIL: WorkspaceGitCommitDetailResponse = {
  rootId: "main",
  sha: "aaaa1111bbbb2222cccc3333dddd4444eeee5555",
  shortSha: "aaaa1111",
  parents: ["bbbb2222cccc3333dddd4444eeee5555ffff6666", "cccc3333dddd4444eeee5555ffff666600001111"],
  subject: "feat(workspace): commit detail panel",
  body: "Line one of body\nLine two of body",
  authorName: "Alice",
  authorEmail: "alice@example.com",
  authoredAt: "2027-01-01T10:00:00+08:00",
  committerName: "Bob",
  committerEmail: "bob@example.com",
  committedAt: "2027-01-01T11:00:00+08:00",
  refs: [
    {
      name: "develop",
      fullName: "refs/heads/develop",
      kind: "local",
      isHead: true,
      remote: null,
    },
  ],
  isHead: true,
  files: [
    {
      path: "web/src/domains/workspace/WorkspaceGitCommitDetail.vue",
      oldPath: null,
      status: "A",
      insertions: 120,
      deletions: 0,
      isBinary: false,
    },
    {
      path: "web/src/domains/workspace/newName.ts",
      oldPath: "web/src/domains/workspace/oldName.ts",
      status: "R",
      insertions: 5,
      deletions: 2,
      isBinary: false,
    },
    {
      path: "assets/banner.png",
      oldPath: null,
      status: "M",
      insertions: null,
      deletions: null,
      isBinary: true,
    },
  ],
  totalFiles: 5,
  truncated: true,
  stats: {
    insertions: 125,
    deletions: 2,
  },
};

describe("WorkspaceGitCommitDetail and Git Graph integration", () => {
  const scopes: EffectScope[] = [];

  beforeEach(() => {
    vi.resetAllMocks();
    injectedGitGraphStore = null;
    mockedRefs.mockResolvedValue({
      rootId: "main",
      headBranch: "develop",
      headSha: SAMPLE_DETAIL.sha,
      isDetached: false,
      refs: [],
    });
    mockedLog.mockResolvedValue({
      rootId: "main",
      headSha: SAMPLE_DETAIL.sha,
      headBranch: "develop",
      isDetached: false,
      commits: [
        {
          sha: SAMPLE_DETAIL.sha,
          shortSha: SAMPLE_DETAIL.shortSha,
          parents: SAMPLE_DETAIL.parents,
          subject: SAMPLE_DETAIL.subject,
          authorName: SAMPLE_DETAIL.authorName,
          authorEmail: SAMPLE_DETAIL.authorEmail,
          authoredAt: SAMPLE_DETAIL.authoredAt,
          committerName: SAMPLE_DETAIL.committerName,
          committerEmail: SAMPLE_DETAIL.committerEmail,
          committedAt: SAMPLE_DETAIL.committedAt,
          refs: SAMPLE_DETAIL.refs,
          isHead: true,
        },
      ],
      hasMore: false,
      nextSkip: 1,
    });
    mockedDetail.mockResolvedValue(SAMPLE_DETAIL);
  });

  afterEach(() => {
    injectedGitGraphStore = null;
    while (scopes.length > 0) {
      scopes.pop()?.stop();
    }
  });

  it("renders loading and error-retry states", async () => {
    const loadingHtml = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceGitCommitDetail, {
            detail: null,
            loading: true,
            error: null,
            selectedSha: SAMPLE_DETAIL.sha,
          }),
      }),
    );
    expect(loadingHtml).toContain('data-testid="ws-gg-detail-loading"');
    expect(loadingHtml).toContain("Loading commit details...");

    const errorHtml = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceGitCommitDetail, {
            detail: null,
            loading: false,
            error: new Error("detail boom"),
            selectedSha: SAMPLE_DETAIL.sha,
          }),
      }),
    );
    expect(errorHtml).toContain('data-testid="ws-gg-detail-error"');
    expect(errorHtml).toContain('data-testid="ws-gg-detail-retry"');
    expect(errorHtml).toContain("Failed to load commit details.");
  });

  it("renders full metadata, committer when distinct, parents, body, truncated file list, renames, and binary badges", async () => {
    const html = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceGitCommitDetail, {
            detail: SAMPLE_DETAIL,
            loading: false,
            error: null,
            selectedSha: SAMPLE_DETAIL.sha,
            parentOutOfViewHint: true,
          }),
      }),
    );

    expect(html).toContain('data-testid="ws-gg-detail-panel"');
    expect(html).toContain("feat(workspace): commit detail panel");
    expect(html).toContain(SAMPLE_DETAIL.sha);
    expect(html).toContain("Alice &lt;alice@example.com&gt;");
    expect(html).toContain("Committer");
    expect(html).toContain("Bob &lt;bob@example.com&gt;");
    expect(html).toContain("bbbb2222");
    expect(html).toContain("cccc3333");
    expect(html).toContain('data-testid="ws-gg-parent-out-of-view"');
    expect(html).toContain('data-testid="ws-gg-detail-body"');
    expect(html).toContain("Line one of body");
    expect(html).toContain("5 files changed");
    expect(html).toContain("+125");
    expect(html).toContain("-2");
    expect(html).toContain('data-testid="ws-gg-detail-truncated"');
    expect(html).toContain("Showing first 3 of 5 files.");
    expect(html).toContain("WorkspaceGitCommitDetail.vue");
    expect(html).toContain(
      "web/src/domains/workspace/oldName.ts → web/src/domains/workspace/newName.ts",
    );
    expect(html).toContain("Binary");
    expect(html).toContain("is-added");
    expect(html).toContain("is-renamed");
    expect(html).toContain('data-testid="ws-gg-detail-copy-sha"');
    expect(html).toContain('data-testid="ws-gg-detail-close"');

    // Root commit with identical author/committer and no changed files
    const rootHtml = await renderToString(
      createSSRApp({
        render: () =>
          h(WorkspaceGitCommitDetail, {
            detail: {
              ...SAMPLE_DETAIL,
              parents: [],
              body: "",
              committerName: SAMPLE_DETAIL.authorName,
              committerEmail: SAMPLE_DETAIL.authorEmail,
              committedAt: SAMPLE_DETAIL.authoredAt,
              files: [],
              totalFiles: 0,
              truncated: false,
              stats: { insertions: 0, deletions: 0 },
            },
            loading: false,
            error: null,
            selectedSha: SAMPLE_DETAIL.sha,
          }),
      }),
    );
    expect(rootHtml).toContain('data-testid="ws-gg-detail-root"');
    expect(rootHtml).not.toContain("Committer");
    expect(rootHtml).not.toContain('data-testid="ws-gg-detail-body"');
    expect(rootHtml).toContain("No changed files in this commit.");
  });

  it("mounts docked detail panel inside WorkspaceGitGraphView only when a commit is selected", async () => {
    const scope = effectScope();
    scopes.push(scope);
    const workspace = scope.run(() =>
      useWorkspaceMultiRoot({ roomId: "room-1", autoLoad: false }),
    )!;
    workspace.roots.value = [SAMPLE_ROOT];
    const gitGraph = scope.run(() =>
      useWorkspaceGitGraph({
        roomId: () => workspace.roomId.value,
        roots: () => workspace.roots.value,
        autoLoad: false,
      }),
    )!;
    await Promise.all([gitGraph.loadRefs(), gitGraph.loadLog()]);

    injectedGitGraphStore = gitGraph;
    const unselectedApp = createSSRApp({
      render: () => h(WorkspaceGitGraphView, { workspace }),
    });
    unselectedApp.use(createAppI18n());
    const unselectedHtml = await renderToString(unselectedApp);
    expect(unselectedHtml).not.toContain('data-testid="ws-gg-detail-panel"');

    await gitGraph.selectCommit(SAMPLE_DETAIL.sha);
    const selectedApp = createSSRApp({ render: () => h(WorkspaceGitGraphView, { workspace }) });
    selectedApp.use(createAppI18n());
    const selectedHtml = await renderToString(selectedApp);
    expect(selectedHtml).toContain('data-testid="ws-gg-detail-panel"');
    expect(selectedHtml).toContain("WorkspaceGitCommitDetail.vue");
  });
});
