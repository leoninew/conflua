import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, ref, type EffectScope } from "vue";

vi.mock("@/services/workspaceFilesApi", () => ({
  WORKSPACE_GIT_COMPARE_WORKING: "WORKING",
  fetchWorkspaceGitRefs: vi.fn(),
  fetchWorkspaceGitLog: vi.fn(),
  fetchWorkspaceGitCommitDetail: vi.fn(),
  fetchWorkspaceGitCompare: vi.fn(),
  fetchWorkspaceGitRemotes: vi.fn(),
  fetchWorkspaceGitStashes: vi.fn(),
  fetchWorkspaceGitStashDetail: vi.fn(),
  postWorkspaceGitFetch: vi.fn(),
  postWorkspaceGitPull: vi.fn(),
  postWorkspaceGitPush: vi.fn(),
}));

import {
  fetchWorkspaceGitCommitDetail,
  fetchWorkspaceGitCompare,
  fetchWorkspaceGitLog,
  fetchWorkspaceGitRefs,
  fetchWorkspaceGitRemotes,
  fetchWorkspaceGitStashDetail,
  fetchWorkspaceGitStashes,
  postWorkspaceGitFetch,
  postWorkspaceGitPull,
  postWorkspaceGitPush,
} from "@/services/workspaceFilesApi";
import type {
  WorkspaceGitCommit,
  WorkspaceGitCommitDetailResponse,
  WorkspaceGitCompareResponse,
  WorkspaceGitLogResponse,
  WorkspaceGitRefsResponse,
  WorkspaceGitRemotesResponse,
  WorkspaceGitStash,
  WorkspaceGitStashDetailResponse,
  WorkspaceGitStashesResponse,
  WorkspaceGitWriteResult,
  WorkspaceRoot,
} from "@/services/workspaceFilesApi";
import { useWorkspaceGitGraph } from "@/domains/workspace/useWorkspaceGitGraph";

const mockedRefs = vi.mocked(fetchWorkspaceGitRefs);
const mockedLog = vi.mocked(fetchWorkspaceGitLog);
const mockedDetail = vi.mocked(fetchWorkspaceGitCommitDetail);
const mockedCompare = vi.mocked(fetchWorkspaceGitCompare);
const mockedRemotes = vi.mocked(fetchWorkspaceGitRemotes);
const mockedStashes = vi.mocked(fetchWorkspaceGitStashes);
const mockedStashDetail = vi.mocked(fetchWorkspaceGitStashDetail);
const mockedFetch = vi.mocked(postWorkspaceGitFetch);
const mockedPull = vi.mocked(postWorkspaceGitPull);
const mockedPush = vi.mocked(postWorkspaceGitPush);

function createDeferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function makeRoot(overrides: Partial<WorkspaceRoot> & { rootId: string }): WorkspaceRoot {
  return {
    kind: overrides.rootId === "main" ? "main" : "worktree",
    label: overrides.rootId,
    branch: "develop",
    channelId: null,
    channelName: null,
    path: `D:/repo/${overrides.rootId}`,
    isGitRepo: true,
    ...overrides,
  };
}

function makeCommit(sha: string, parents: string[] = [], isHead = false): WorkspaceGitCommit {
  return {
    sha,
    shortSha: sha.slice(0, 8),
    parents,
    subject: `commit ${sha}`,
    authorName: "Leon",
    authorEmail: "leon@example.com",
    authoredAt: "2027-01-01T12:00:00+08:00",
    committerName: "Leon",
    committerEmail: "leon@example.com",
    committedAt: "2027-01-01T12:00:00+08:00",
    refs: [],
    isHead,
  };
}

function makeRefsResponse(rootId: string): WorkspaceGitRefsResponse {
  return {
    rootId,
    headBranch: "develop",
    headSha: "c3",
    isDetached: false,
    refs: [
      {
        name: "develop",
        fullName: "refs/heads/develop",
        kind: "local",
        commitSha: "c3",
        isHead: true,
        upstream: "origin/develop",
        remote: null,
      },
      {
        name: "origin/develop",
        fullName: "refs/remotes/origin/develop",
        kind: "remote",
        commitSha: "c2",
        isHead: false,
        upstream: null,
        remote: "origin",
      },
      {
        name: "v1.0.0",
        fullName: "refs/tags/v1.0.0",
        kind: "tag",
        commitSha: "c1",
        isHead: false,
        upstream: null,
        remote: null,
      },
    ],
  };
}

function makeLogResponse(
  rootId: string,
  commits: WorkspaceGitCommit[],
  hasMore = false,
  nextSkip = commits.length,
): WorkspaceGitLogResponse {
  return {
    rootId,
    headSha: commits[0]?.sha ?? null,
    headBranch: "develop",
    isDetached: false,
    commits,
    hasMore,
    nextSkip,
  };
}

function makeDetailResponse(
  rootId: string,
  sha: string,
  parentIndex = 0,
  parents: string[] = [],
): WorkspaceGitCommitDetailResponse {
  return {
    rootId,
    sha,
    shortSha: sha.slice(0, 8),
    parents,
    parentIndex,
    parentSha: parents[parentIndex] ?? null,
    subject: `detail ${rootId}:${sha}:p${parentIndex}`,
    body: "body",
    authorName: "Leon",
    authorEmail: "leon@example.com",
    authoredAt: "2027-01-01T12:00:00+08:00",
    committerName: "Leon",
    committerEmail: "leon@example.com",
    committedAt: "2027-01-01T12:00:00+08:00",
    refs: [],
    isHead: false,
    files: [
      {
        path: "README.md",
        oldPath: null,
        status: "M",
        insertions: 3,
        deletions: 1,
        isBinary: false,
      },
    ],
    totalFiles: 1,
    truncated: false,
    stats: { insertions: 3, deletions: 1 },
  };
}

function makeCompareResponse(
  rootId: string,
  baseSha: string,
  headSha: string | null,
): WorkspaceGitCompareResponse {
  const headIsWorking = headSha === null;
  return {
    rootId,
    baseSha,
    headSha,
    headIsWorking,
    baseCommit: makeCommit(baseSha),
    headCommit: headIsWorking ? null : makeCommit(headSha),
    files: [
      {
        path: "src/app.ts",
        oldPath: null,
        status: "M",
        insertions: 7,
        deletions: 2,
        isBinary: false,
      },
    ],
    totalFiles: 1,
    truncated: false,
    stats: { insertions: 7, deletions: 2 },
  };
}

function makeRemotesResponse(rootId: string): WorkspaceGitRemotesResponse {
  return {
    rootId,
    remotes: [
      {
        name: "origin",
        fetchUrl: `https://example.com/${rootId}.git`,
        pushUrl: `https://example.com/${rootId}.git`,
      },
    ],
  };
}

function makeStash(index: number, parentSha = "c3"): WorkspaceGitStash {
  return {
    index,
    selector: `stash@{${index}}`,
    sha: `stashsha${index}000000000000000000000000000000`,
    shortSha: `stash${index}00`,
    parentSha,
    branchName: "develop",
    createdAt: "2027-01-02T16:30:00+08:00",
    message: `On develop: wip ${index}`,
  };
}

function makeStashesResponse(
  rootId: string,
  stashes: WorkspaceGitStash[] = [makeStash(0)],
): WorkspaceGitStashesResponse {
  return {
    rootId,
    stashes,
  };
}

function makeStashDetailResponse(rootId: string, index: number): WorkspaceGitStashDetailResponse {
  return {
    rootId,
    ...makeStash(index),
    files: [
      {
        path: `src/stash-${index}.ts`,
        oldPath: null,
        status: "M",
        insertions: 4,
        deletions: 1,
        isBinary: false,
      },
    ],
    totalFiles: 1,
    truncated: false,
    stats: { insertions: 4, deletions: 1 },
  };
}

describe("useWorkspaceGitGraph", () => {
  const scopes: EffectScope[] = [];

  function createStore(options: Parameters<typeof useWorkspaceGitGraph>[0]) {
    const scope = effectScope();
    scopes.push(scope);
    return scope.run(() => useWorkspaceGitGraph(options))!;
  }

  afterEach(() => {
    while (scopes.length > 0) {
      scopes.pop()?.stop();
    }
    vi.useRealTimers();
  });

  beforeEach(() => {
    vi.resetAllMocks();
    mockedRefs.mockImplementation(async (_roomId, opts) =>
      makeRefsResponse(opts?.rootId ?? "main"),
    );
    mockedLog.mockImplementation(async (_roomId, opts) =>
      makeLogResponse(opts?.rootId ?? "main", [makeCommit("c3", ["c2"], true), makeCommit("c2")]),
    );
    mockedDetail.mockImplementation(async (_roomId, opts) =>
      makeDetailResponse(opts.rootId ?? "main", opts.sha, opts.parentIndex ?? 0),
    );
    mockedCompare.mockImplementation(async (_roomId, opts) =>
      makeCompareResponse(
        opts.rootId ?? "main",
        opts.base,
        opts.head === "WORKING" ? null : opts.head,
      ),
    );
    mockedRemotes.mockImplementation(async (_roomId, opts) =>
      makeRemotesResponse(opts?.rootId ?? "main"),
    );
    mockedStashes.mockImplementation(async (_roomId, opts) =>
      makeStashesResponse(opts?.rootId ?? "main", []),
    );
    mockedStashDetail.mockImplementation(async (_roomId, opts) =>
      makeStashDetailResponse(opts.rootId ?? "main", opts.index),
    );
  });

  it("prefers active channel worktree over main, handles non-git roots, and falls back when root disappears", async () => {
    const main = makeRoot({ rootId: "main", kind: "main" });
    const wtA = makeRoot({ rootId: "channel:ch-a", channelId: "ch-a", channelName: "feat-a" });
    const plain = makeRoot({ rootId: "extra:plain", kind: "extra", isGitRepo: false });
    const roots = ref<WorkspaceRoot[]>([main, wtA, plain]);
    const activeChannelId = ref<string | null>("ch-a");

    const store = createStore({
      roomId: "room-1",
      roots,
      activeChannelId,
      autoLoad: false,
    });

    expect(store.selectedRootId.value).toBe("channel:ch-a");
    expect(store.isSelectedRootGitRepo.value).toBe(true);

    // Switching to non-git root clears data and avoids calling git APIs
    await store.loadRefs();
    await store.selectRoot("extra:plain");
    expect(store.selectedRootId.value).toBe("extra:plain");
    expect(store.isSelectedRootGitRepo.value).toBe(false);
    expect(store.refs.value).toEqual([]);
    expect(mockedRefs).toHaveBeenCalledTimes(1);
    expect(mockedLog).toHaveBeenCalledTimes(0);

    // Removing the selected root falls back to active channel worktree, then main
    roots.value = [main, wtA];
    await nextTick();
    expect(store.selectedRootId.value).toBe("channel:ch-a");

    // Manual root pin stays put when activeChannelId changes
    const wtB = makeRoot({ rootId: "channel:ch-b", channelId: "ch-b", channelName: "feat-b" });
    roots.value = [main, wtA, wtB];
    await nextTick();
    await store.selectRoot("main");
    activeChannelId.value = "ch-b";
    await nextTick();
    expect(store.selectedRootId.value).toBe("main");

    roots.value = [main];
    await nextTick();
    expect(store.selectedRootId.value).toBe("main");
  });

  it("loads categorized refs and filters by branch, includeRemotes, and debounced search", async () => {
    vi.useFakeTimers();

    const store = createStore({
      roomId: "room-1",
      roots: [makeRoot({ rootId: "main" })],
      searchDebounceMs: 200,
      autoLoad: false,
    });

    await Promise.all([store.loadRefs(), store.loadLog()]);
    expect(store.localBranches.value.map((r) => r.name)).toEqual(["develop"]);
    expect(store.remoteBranches.value.map((r) => r.name)).toEqual(["origin/develop"]);
    expect(store.tags.value.map((r) => r.name)).toEqual(["v1.0.0"]);

    mockedLog.mockClear();
    await store.setBranch("refs/heads/develop");
    expect(mockedLog).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({
        rootId: "main",
        branch: "refs/heads/develop",
        includeRemotes: true,
        skip: 0,
      }),
    );

    // Toggling includeRemotes reloads log even when a branch is selected (for remote ref badges)
    mockedLog.mockClear();
    await store.setIncludeRemotes(false);
    expect(mockedLog).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({
        branch: "refs/heads/develop",
        includeRemotes: false,
        skip: 0,
      }),
    );

    // Debounced search cancels prior timer and fires only for the final query
    mockedLog.mockClear();
    store.setSearchQuery("fi");
    await vi.advanceTimersByTimeAsync(100);
    expect(mockedLog).not.toHaveBeenCalled();
    store.setSearchQuery("final");
    await vi.advanceTimersByTimeAsync(199);
    expect(mockedLog).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(mockedLog).toHaveBeenCalledTimes(1);
    expect(mockedLog).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({ query: "final", skip: 0 }),
    );

    // Clearing search triggers reload immediately
    mockedLog.mockClear();
    store.clearSearch();
    await Promise.resolve();
    expect(store.activeSearchQuery.value).toBe("");
    expect(mockedLog).toHaveBeenCalledTimes(1);
    expect(mockedLog.mock.calls[0]?.[1]?.query).toBeUndefined();
  });

  it("paginates incrementally, deduplicates commits, keeps existing row refs, and recovers from loadMore errors", async () => {
    const page2Deferred = createDeferred<WorkspaceGitLogResponse>();
    mockedLog
      .mockResolvedValueOnce(
        makeLogResponse(
          "main",
          [makeCommit("c3", ["c2"], true), makeCommit("c2", ["c1"])],
          true,
          2,
        ),
      )
      .mockImplementationOnce(() => page2Deferred.promise)
      .mockResolvedValueOnce(
        makeLogResponse("main", [makeCommit("c2", ["c1"]), makeCommit("c1", [])], false, 3),
      );

    const store = createStore({
      roomId: "room-1",
      roots: [makeRoot({ rootId: "main" })],
      pageSize: 2,
      autoLoad: false,
    });

    await store.loadLog();
    expect(store.commits.value.map((c) => c.sha)).toEqual(["c3", "c2"]);
    expect(store.hasMore.value).toBe(true);
    const firstRowRef = store.layoutRows.value[0];
    const secondRowRef = store.layoutRows.value[1];

    // Duplicate concurrent loadMore call is ignored while first is in-flight
    const loadMorePromise = store.loadMore();
    await store.loadMore();
    expect(mockedLog).toHaveBeenCalledTimes(2);

    page2Deferred.reject(new Error("transient failure"));
    await loadMorePromise;
    expect(store.commits.value.map((c) => c.sha)).toEqual(["c3", "c2"]);
    expect(store.logError.value).toBeInstanceOf(Error);
    expect(store.hasMore.value).toBe(true);

    // Retry appends only unseen commit "c1" and preserves previous row object identities
    await store.loadMore();
    expect(store.commits.value.map((c) => c.sha)).toEqual(["c3", "c2", "c1"]);
    expect(store.layoutRows.value[0]).toBe(firstRowRef);
    expect(store.layoutRows.value[1]).toBe(secondRowRef);
    expect(store.layoutRows.value[2]!.isRoot).toBe(true);
    expect(store.hasMore.value).toBe(false);

    // No further fetch once hasMore is false
    await store.loadMore();
    expect(mockedLog).toHaveBeenCalledTimes(3);
  });

  it("caches commit detail per (room, root, sha), invalidates on refresh, and prevents stale detail races", async () => {
    const main = makeRoot({ rootId: "main", kind: "main" });
    const wt = makeRoot({ rootId: "channel:wt", channelId: "wt" });
    const store = createStore({
      roomId: "room-1",
      roots: [main, wt],
      autoLoad: false,
    });

    await store.selectCommit("c1");
    expect(mockedDetail).toHaveBeenCalledTimes(1);
    expect(store.commitDetail.value?.subject).toBe("detail main:c1:p0");

    // Re-selecting cached commit hits cache with zero extra API calls
    await store.selectCommit("c2");
    expect(mockedDetail).toHaveBeenCalledTimes(2);
    await store.selectCommit("c1");
    expect(mockedDetail).toHaveBeenCalledTimes(2);
    expect(store.commitDetail.value?.sha).toBe("c1");

    // Race: slow request for c3 is aborted & ignored when switching back to cached c1
    const slowC3 = createDeferred<WorkspaceGitCommitDetailResponse>();
    let c3Signal: AbortSignal | undefined;
    mockedDetail.mockImplementationOnce(async (_roomId, opts) => {
      c3Signal = opts.signal;
      return slowC3.promise;
    });
    const c3Promise = store.selectCommit("c3");
    await store.selectCommit("c1");
    expect(c3Signal?.aborted).toBe(true);
    expect(store.commitDetail.value?.sha).toBe("c1");
    slowC3.resolve(makeDetailResponse("main", "c3"));
    await c3Promise;
    expect(store.commitDetail.value?.sha).toBe("c1");

    // Switching root isolates cache
    await store.selectRoot("channel:wt");
    await store.selectCommit("c1");
    expect(store.commitDetail.value?.subject).toBe("detail channel:wt:c1:p0");

    // Refresh clears cache and reloads selected commit detail
    mockedDetail.mockClear();
    await store.refresh();
    expect(mockedDetail).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({ rootId: "channel:wt", sha: "c1" }),
    );
  });

  it("aborts in-flight requests and clears timers on room change, fresh reload, and scope disposal", async () => {
    vi.useFakeTimers();

    const roomId = ref("room-1");
    const logDeferred1 = createDeferred<WorkspaceGitLogResponse>();
    const logDeferred2 = createDeferred<WorkspaceGitLogResponse>();
    const signals: Array<AbortSignal | undefined> = [];

    mockedLog
      .mockImplementationOnce(async (_roomId, opts) => {
        signals.push(opts?.signal);
        return logDeferred1.promise;
      })
      .mockImplementationOnce(async (_roomId, opts) => {
        signals.push(opts?.signal);
        return logDeferred2.promise;
      });

    const scope = effectScope();
    const store = scope.run(() =>
      useWorkspaceGitGraph({
        roomId,
        roots: [makeRoot({ rootId: "main" })],
        searchDebounceMs: 300,
        autoLoad: false,
      }),
    )!;

    // Fresh loadLog in room-1
    const staleLoad = store.loadLog();
    store.setSearchQuery("pending");

    // Switching room cancels room-1 request and clears pending search timer
    roomId.value = "room-2";
    await nextTick();
    expect(signals[0]?.aborted).toBe(true);
    expect(store.searchQuery.value).toBe("");

    logDeferred1.resolve(makeLogResponse("main", [makeCommit("stale")]));
    await staleLoad;
    expect(store.commits.value).toEqual([]);

    // Disposing scope aborts in-flight requests and pending timers
    const disposedLoad = store.loadLog();
    store.setSearchQuery("after-dispose");
    scope.stop();
    expect(signals[1]?.aborted).toBe(true);

    logDeferred2.resolve(makeLogResponse("main", [makeCommit("after-dispose")]));
    await disposedLoad;
    await vi.advanceTimersByTimeAsync(500);
    expect(mockedLog).toHaveBeenCalledTimes(2);
    expect(store.commits.value).toEqual([]);
  });

  it("aborts in-flight loadMore when a fresh loadLog starts and drops stale page rows", async () => {
    const stalePage2 = createDeferred<WorkspaceGitLogResponse>();
    let page2Signal: AbortSignal | undefined;
    mockedLog
      .mockResolvedValueOnce(
        makeLogResponse(
          "main",
          [makeCommit("c3", ["c2"], true), makeCommit("c2", ["c1"])],
          true,
          2,
        ),
      )
      .mockImplementationOnce(async (_roomId, opts) => {
        page2Signal = opts?.signal;
        return stalePage2.promise;
      })
      .mockResolvedValueOnce(makeLogResponse("main", [makeCommit("fresh", [], true)], false, 1));

    const store = createStore({
      roomId: "room-1",
      roots: [makeRoot({ rootId: "main" })],
      pageSize: 2,
      autoLoad: false,
    });

    await store.loadLog();
    const pendingMore = store.loadMore();
    expect(store.logLoadingMore.value).toBe(true);

    await store.loadLog();
    expect(page2Signal?.aborted).toBe(true);
    expect(store.logLoadingMore.value).toBe(false);
    expect(store.commits.value.map((c) => c.sha)).toEqual(["fresh"]);

    stalePage2.resolve(makeLogResponse("main", [makeCommit("c1")], false, 3));
    await pendingMore;
    expect(store.commits.value.map((c) => c.sha)).toEqual(["fresh"]);
  });

  it("flushes pending debounced search on refresh and auto root switch, and skips equivalent queries", async () => {
    vi.useFakeTimers();

    const main = makeRoot({ rootId: "main", kind: "main" });
    const wtB = makeRoot({ rootId: "channel:ch-b", channelId: "ch-b", channelName: "feat-b" });
    const roots = ref<WorkspaceRoot[]>([main, wtB]);
    const activeChannelId = ref<string | null>(null);

    const store = createStore({
      roomId: "room-1",
      roots,
      activeChannelId,
      searchDebounceMs: 250,
      autoLoad: true,
    });
    await Promise.resolve();
    mockedLog.mockClear();

    // Refresh inside debounce window uses the latest query immediately and cancels the timer
    store.setSearchQuery("  latest  ");
    await store.refresh();
    expect(store.activeSearchQuery.value).toBe("latest");
    expect(mockedLog).toHaveBeenCalledTimes(1);
    expect(mockedLog).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({ rootId: "main", query: "latest", skip: 0 }),
    );
    await vi.advanceTimersByTimeAsync(500);
    expect(mockedLog).toHaveBeenCalledTimes(1);

    // Equivalent trimmed query skips redundant request
    store.setSearchQuery("latest");
    store.setSearchQuery("  latest");
    await vi.advanceTimersByTimeAsync(500);
    expect(mockedLog).toHaveBeenCalledTimes(1);

    // Auto root switch via activeChannelId flushes pending debounced search and drops timer
    mockedLog.mockClear();
    store.setSearchQuery("worktree-q");
    activeChannelId.value = "ch-b";
    await nextTick();
    expect(store.selectedRootId.value).toBe("channel:ch-b");
    expect(store.activeSearchQuery.value).toBe("worktree-q");
    expect(mockedLog).toHaveBeenCalledTimes(1);
    expect(mockedLog).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({ rootId: "channel:ch-b", query: "worktree-q", skip: 0 }),
    );
    await vi.advanceTimersByTimeAsync(500);
    expect(mockedLog).toHaveBeenCalledTimes(1);
  });

  it("clears stale data when same rootId turns non-git and reloads when it becomes git or changes path", async () => {
    const roots = ref<WorkspaceRoot[]>([
      makeRoot({ rootId: "main", kind: "main", isGitRepo: true, path: "D:/repo/one" }),
    ]);

    const store = createStore({
      roomId: "room-1",
      roots,
      autoLoad: true,
    });
    await Promise.resolve();
    await store.selectCommit("c3");
    expect(store.refs.value.length).toBeGreaterThan(0);
    expect(store.commits.value.length).toBeGreaterThan(0);
    expect(store.commitDetail.value?.sha).toBe("c3");

    // Same rootId becomes non-git: immediately clears refs, commits, and detail with no API calls
    mockedRefs.mockClear();
    mockedLog.mockClear();
    roots.value = [
      makeRoot({ rootId: "main", kind: "main", isGitRepo: false, path: "D:/repo/one" }),
    ];
    await nextTick();
    expect(store.isSelectedRootGitRepo.value).toBe(false);
    expect(store.refs.value).toEqual([]);
    expect(store.commits.value).toEqual([]);
    expect(store.commitDetail.value).toBeNull();
    expect(mockedRefs).not.toHaveBeenCalled();
    expect(mockedLog).not.toHaveBeenCalled();

    // Same rootId recovers to git repo: autoLoad triggers reload
    roots.value = [
      makeRoot({ rootId: "main", kind: "main", isGitRepo: true, path: "D:/repo/one" }),
    ];
    await nextTick();
    await Promise.resolve();
    expect(store.isSelectedRootGitRepo.value).toBe(true);
    expect(mockedRefs).toHaveBeenCalledTimes(1);
    expect(mockedLog).toHaveBeenCalledTimes(1);
    expect(store.commits.value.length).toBeGreaterThan(0);

    // Same rootId changes path: clears stale data and reloads
    mockedRefs.mockClear();
    mockedLog.mockClear();
    roots.value = [
      makeRoot({ rootId: "main", kind: "main", isGitRepo: true, path: "D:/repo/two" }),
    ];
    await nextTick();
    await Promise.resolve();
    expect(mockedRefs).toHaveBeenCalledTimes(1);
    expect(mockedLog).toHaveBeenCalledTimes(1);
  });

  it("tracks upstream/ahead/behind/inProgressOp/busyAgents and manages remote sync operations", async () => {
    mockedRefs.mockResolvedValueOnce({
      ...makeRefsResponse("main"),
      upstream: "origin/develop",
      ahead: 3,
      behind: 2,
      inProgressOp: "merge",
      busyAgents: [
        { memberId: "m-1", name: "Backend", channelId: "ch-1", channelName: "git-graph" },
      ],
    });
    const fetchDeferred = createDeferred<WorkspaceGitWriteResult>();
    let fetchSignal: AbortSignal | undefined;
    mockedFetch.mockImplementationOnce(async (_roomId, opts) => {
      fetchSignal = opts?.signal;
      return fetchDeferred.promise;
    });
    mockedPull.mockResolvedValueOnce({
      rootId: "main",
      operation: "pull",
      summary: "Fast-forwarded",
      output: "",
      headBranch: "develop",
      headSha: "c4",
      upstream: "origin/develop",
      ahead: 3,
      behind: 0,
      inProgressOp: null,
      conflictedFiles: [],
    });
    mockedPush.mockResolvedValueOnce({
      rootId: "main",
      operation: "push",
      summary: "Pushed",
      output: "",
      headBranch: "develop",
      headSha: "c4",
      upstream: "origin/develop",
      ahead: 0,
      behind: 0,
      inProgressOp: null,
      conflictedFiles: [],
    });

    const store = createStore({
      roomId: "room-1",
      roots: [makeRoot({ rootId: "main" })],
      autoLoad: false,
    });
    await store.loadRefs();
    expect(store.upstream.value).toBe("origin/develop");
    expect(store.ahead.value).toBe(3);
    expect(store.behind.value).toBe(2);
    expect(store.inProgressOp.value).toBe("merge");
    expect(store.busyAgents.value).toHaveLength(1);

    const fetchPromise = store.fetchRemote({ prune: true });
    expect(store.isSyncing.value).toBe(true);
    expect(store.syncOperation.value).toBe("fetch");
    await expect(store.pullRemote()).rejects.toThrow();

    fetchDeferred.resolve({
      rootId: "main",
      operation: "fetch",
      summary: "Fetched",
      output: "",
      headBranch: "develop",
      headSha: "c3",
      upstream: "origin/develop",
      ahead: 3,
      behind: 1,
      inProgressOp: null,
      conflictedFiles: [],
    });
    await fetchPromise;
    expect(fetchSignal?.aborted).toBe(false);
    expect(store.isSyncing.value).toBe(false);
    expect(store.behind.value).toBe(1);
    expect(store.inProgressOp.value).toBeNull();

    await store.pullRemote({ mode: "merge" });
    expect(mockedPull).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({ rootId: "main", mode: "merge" }),
    );
    expect(store.behind.value).toBe(0);

    await store.pushRemote({ setUpstream: true });
    expect(mockedPush).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({ rootId: "main", setUpstream: true }),
    );
    expect(store.ahead.value).toBe(0);
  });

  it("aborts in-flight sync operations on channel auto-switch, root disappearance, non-git downgrade, room switch, and dispose", async () => {
    const roomId = ref("room-1");
    const activeChannelId = ref<string | null>("ch-a");
    const roots = ref<WorkspaceRoot[]>([
      makeRoot({ rootId: "main", kind: "main" }),
      makeRoot({ rootId: "channel:ch-a", kind: "worktree", channelId: "ch-a" }),
      makeRoot({ rootId: "channel:ch-b", kind: "worktree", channelId: "ch-b" }),
    ]);
    const signals: Array<AbortSignal | undefined> = [];
    mockedFetch.mockImplementation(async (_roomId, opts) => {
      signals.push(opts?.signal);
      return new Promise<WorkspaceGitWriteResult>(() => {});
    });

    const scope = effectScope();
    scopes.push(scope);
    const store = scope.run(() =>
      useWorkspaceGitGraph({
        roomId: () => roomId.value,
        roots: () => roots.value,
        activeChannelId: () => activeChannelId.value,
        autoLoad: false,
      }),
    )!;

    // 1. Auto-switch channel aborts in-flight sync and unlocks buttons for new root
    expect(store.selectedRootId.value).toBe("channel:ch-a");
    void store.fetchRemote().catch(() => {});
    expect(store.isSyncing.value).toBe(true);
    activeChannelId.value = "ch-b";
    await nextTick();
    expect(signals[0]?.aborted).toBe(true);
    expect(store.isSyncing.value).toBe(false);
    expect(store.selectedRootId.value).toBe("channel:ch-b");

    // 2. Root disappearance aborts in-flight sync
    void store.fetchRemote().catch(() => {});
    expect(store.isSyncing.value).toBe(true);
    roots.value = [makeRoot({ rootId: "main", kind: "main" })];
    await nextTick();
    expect(signals[1]?.aborted).toBe(true);
    expect(store.isSyncing.value).toBe(false);
    expect(store.selectedRootId.value).toBe("main");

    // 3. Same rootId downgrading to non-git aborts in-flight sync
    void store.fetchRemote().catch(() => {});
    expect(store.isSyncing.value).toBe(true);
    roots.value = [makeRoot({ rootId: "main", kind: "main", isGitRepo: false })];
    await nextTick();
    expect(signals[2]?.aborted).toBe(true);
    expect(store.isSyncing.value).toBe(false);

    // Restore git repo and verify room switch + dispose abort in-flight sync
    roots.value = [makeRoot({ rootId: "main", kind: "main", isGitRepo: true })];
    await nextTick();
    void store.fetchRemote().catch(() => {});
    expect(store.isSyncing.value).toBe(true);
    roomId.value = "room-2";
    await nextTick();
    expect(signals[3]?.aborted).toBe(true);
    expect(store.isSyncing.value).toBe(false);

    void store.fetchRemote().catch(() => {});
    expect(store.isSyncing.value).toBe(true);
    scope.stop();
    expect(signals[4]?.aborted).toBe(true);
    expect(store.isSyncing.value).toBe(false);
  });

  it("supports multi-branch selection, order, firstParent, debounced author, path filter, and cross-root file history", async () => {
    vi.useFakeTimers();

    const main = makeRoot({ rootId: "main", kind: "main" });
    const wt = makeRoot({ rootId: "channel:wt", channelId: "wt", channelName: "feat" });
    const store = createStore({
      roomId: "room-1",
      roots: [main, wt],
      searchDebounceMs: 150,
      autoLoad: false,
    });

    // Multi-branch selection with backward-compatible selectedBranch
    await store.setBranches([" refs/heads/develop ", "refs/heads/main", "refs/heads/develop", " "]);
    expect(store.selectedBranches.value).toEqual(["refs/heads/develop", "refs/heads/main"]);
    expect(store.selectedBranch.value).toBeNull();
    expect(store.hasActiveFilters.value).toBe(true);
    expect(mockedLog).toHaveBeenLastCalledWith(
      "room-1",
      expect.objectContaining({
        rootId: "main",
        branches: ["refs/heads/develop", "refs/heads/main"],
        order: "topo",
        firstParent: false,
      }),
    );
    expect(mockedLog.mock.calls[0]?.[1]?.branch).toBeUndefined();

    // Toggling off one branch leaves single branch (sent via backward-compatible `branch`)
    await store.toggleBranch("refs/heads/main");
    expect(store.selectedBranches.value).toEqual(["refs/heads/develop"]);
    expect(store.selectedBranch.value).toBe("refs/heads/develop");
    expect(mockedLog).toHaveBeenLastCalledWith(
      "room-1",
      expect.objectContaining({ branch: "refs/heads/develop" }),
    );
    expect(mockedLog.mock.calls[1]?.[1]?.branches).toBeUndefined();

    await store.clearBranches();
    expect(store.selectedBranches.value).toEqual([]);
    expect(store.selectedBranch.value).toBeNull();

    // Order & firstParent toggles
    await store.setCommitOrder("author-date");
    expect(mockedLog).toHaveBeenLastCalledWith(
      "room-1",
      expect.objectContaining({ order: "author-date", firstParent: false }),
    );
    await store.toggleFirstParent();
    expect(store.firstParent.value).toBe(true);
    expect(mockedLog).toHaveBeenLastCalledWith(
      "room-1",
      expect.objectContaining({ order: "author-date", firstParent: true }),
    );

    // Debounced author query
    mockedLog.mockClear();
    store.setAuthorQuery("Le");
    await vi.advanceTimersByTimeAsync(100);
    expect(mockedLog).not.toHaveBeenCalled();
    store.setAuthorQuery("Leon");
    await vi.advanceTimersByTimeAsync(150);
    expect(mockedLog).toHaveBeenCalledTimes(1);
    expect(mockedLog).toHaveBeenLastCalledWith(
      "room-1",
      expect.objectContaining({ author: "Leon" }),
    );

    store.clearAuthorQuery();
    await Promise.resolve();
    expect(store.activeAuthorQuery.value).toBe("");
    expect(mockedLog.mock.calls[1]?.[1]?.author).toBeUndefined();

    // Path filter normalization & clearing
    mockedLog.mockClear();
    await store.setPathFilter("./web\\src\\app.ts/");
    expect(store.pathFilter.value).toBe("web/src/app.ts");
    expect(store.activePathFilter.value).toBe("web/src/app.ts");
    expect(mockedLog).toHaveBeenCalledTimes(1);
    expect(mockedLog).toHaveBeenLastCalledWith(
      "room-1",
      expect.objectContaining({ path: "web/src/app.ts" }),
    );

    // Repeating same normalized path is a no-op
    await store.setPathFilter("web/src/app.ts");
    expect(mockedLog).toHaveBeenCalledTimes(1);

    await store.clearPathFilter();
    expect(store.activePathFilter.value).toBe("");

    // Atomic cross-root file history switch issues only one log request with path filter
    mockedLog.mockClear();
    await store.applyFileHistoryFilter("channel:wt", "./crates/lib.rs");
    expect(store.selectedRootId.value).toBe("channel:wt");
    expect(store.activePathFilter.value).toBe("crates/lib.rs");
    expect(mockedLog).toHaveBeenCalledTimes(1);
    expect(mockedLog).toHaveBeenLastCalledWith(
      "room-1",
      expect.objectContaining({ rootId: "channel:wt", path: "crates/lib.rs" }),
    );
  });

  it("switches merge commit parentIndex with separate cache entries, bounds guards, and race protection", async () => {
    const mergeParents = ["p0sha", "p1sha"];
    mockedDetail.mockImplementation(async (_roomId, opts) =>
      makeDetailResponse(opts.rootId ?? "main", opts.sha, opts.parentIndex ?? 0, mergeParents),
    );

    const store = createStore({
      roomId: "room-1",
      roots: [makeRoot({ rootId: "main" })],
      autoLoad: false,
    });

    await store.selectCommit("merge-sha");
    expect(store.selectedParentIndex.value).toBe(0);
    expect(store.commitDetail.value?.parentSha).toBe("p0sha");
    expect(mockedDetail).toHaveBeenCalledTimes(1);

    // Switching to parent 1 fetches with parentIndex=1 and caches separately
    await store.selectCommitParentIndex(1);
    expect(store.selectedParentIndex.value).toBe(1);
    expect(store.commitDetail.value?.parentIndex).toBe(1);
    expect(store.commitDetail.value?.parentSha).toBe("p1sha");
    expect(mockedDetail).toHaveBeenCalledTimes(2);
    expect(mockedDetail).toHaveBeenLastCalledWith(
      "room-1",
      expect.objectContaining({ sha: "merge-sha", parentIndex: 1 }),
    );

    // Out-of-bounds parentIndex is ignored without firing an API request
    await store.selectCommitParentIndex(2);
    await store.selectCommitParentIndex(-1);
    expect(store.selectedParentIndex.value).toBe(1);
    expect(mockedDetail).toHaveBeenCalledTimes(2);

    // Switching back to cached parent 0 hits cache
    await store.selectCommitParentIndex(0);
    expect(store.commitDetail.value?.parentSha).toBe("p0sha");
    expect(mockedDetail).toHaveBeenCalledTimes(2);

    // Race: slow parent 1 refresh is aborted when user switches back to cached parent 0
    store.clearDetailCache();
    await store.selectCommitParentIndex(0);
    const slowP1 = createDeferred<WorkspaceGitCommitDetailResponse>();
    let p1Signal: AbortSignal | undefined;
    mockedDetail.mockImplementationOnce(async (_roomId, opts) => {
      p1Signal = opts.signal;
      return slowP1.promise;
    });
    const pendingP1 = store.selectCommitParentIndex(1);
    await store.selectCommitParentIndex(0);
    expect(p1Signal?.aborted).toBe(true);
    expect(store.selectedParentIndex.value).toBe(0);
    slowP1.resolve(makeDetailResponse("main", "merge-sha", 1, mergeParents));
    await pendingP1;
    expect(store.commitDetail.value?.parentIndex).toBe(0);

    // Refresh preserves selectedParentIndex when reloading active commit detail
    await store.selectCommitParentIndex(1);
    mockedDetail.mockClear();
    await store.refresh();
    expect(mockedDetail).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({ sha: "merge-sha", parentIndex: 1 }),
    );
  });

  it("manages commit/working compare state machine, uncommitted mutual exclusion, and compare race aborts", async () => {
    const main = makeRoot({ rootId: "main", kind: "main" });
    const wt = makeRoot({ rootId: "channel:wt", channelId: "wt" });
    const roomId = ref("room-1");

    const store = createStore({
      roomId,
      roots: [main, wt],
      autoLoad: false,
    });

    // toggleCompareCommit sets anchor first, toggles off on repeat, then starts compare on second sha
    await store.toggleCompareCommit("c1");
    expect(store.compareAnchorSha.value).toBe("c1");
    expect(store.compareTarget.value).toBeNull();

    await store.toggleCompareCommit("c1");
    expect(store.compareAnchorSha.value).toBeNull();

    await store.toggleCompareCommit("c1");
    await store.toggleCompareCommit("c2");
    expect(store.isComparing.value).toBe(true);
    expect(store.compareAnchorSha.value).toBeNull();
    expect(store.compareTarget.value).toEqual({
      baseSha: "c1",
      headSha: "c2",
      headIsWorking: false,
    });
    expect(store.compareDetail.value?.baseSha).toBe("c1");
    expect(store.compareDetail.value?.headSha).toBe("c2");
    expect(mockedCompare).toHaveBeenLastCalledWith(
      "room-1",
      expect.objectContaining({ rootId: "main", base: "c1", head: "c2" }),
    );

    // Exiting compare via normal commit selection leaves no stale compare anchor
    await store.selectCommit("c3");
    expect(store.isComparing.value).toBe(false);
    expect(store.compareAnchorSha.value).toBeNull();
    expect(store.selectedCommitSha.value).toBe("c3");

    // Re-enter compare c1 <-> c2 to test swap and single-endpoint toggle
    await store.startCompare("c1", "c2");
    expect(store.compareAnchorSha.value).toBeNull();

    // Swapping direction flips base and head
    await store.swapCompareDirection();
    expect(store.compareTarget.value).toEqual({
      baseSha: "c2",
      headSha: "c1",
      headIsWorking: false,
    });
    expect(mockedCompare).toHaveBeenLastCalledWith(
      "room-1",
      expect.objectContaining({ base: "c2", head: "c1" }),
    );

    // Toggling one endpoint in compare exits compare and keeps remaining commit as anchor
    await store.toggleCompareCommit("c1");
    expect(store.compareTarget.value).toBeNull();
    expect(store.compareAnchorSha.value).toBe("c2");

    // Selecting uncommitted row is mutually exclusive with commit detail and compare
    await store.selectCommit("c3");
    expect(store.selectedCommitSha.value).toBe("c3");
    store.selectUncommitted(true);
    expect(store.uncommittedSelected.value).toBe(true);
    expect(store.selectedCommitSha.value).toBeNull();
    expect(store.compareTarget.value).toBeNull();

    // Ctrl+clicking a commit while uncommitted is selected compares that commit with WORKING
    await store.toggleCompareCommit("c3");
    expect(store.uncommittedSelected.value).toBe(false);
    expect(store.compareTarget.value).toEqual({
      baseSha: "c3",
      headSha: null,
      headIsWorking: true,
    });
    expect(store.compareDetail.value?.headIsWorking).toBe(true);
    expect(mockedCompare).toHaveBeenLastCalledWith(
      "room-1",
      expect.objectContaining({ base: "c3", head: "WORKING" }),
    );

    // swapCompareDirection is a no-op when comparing against WORKING
    mockedCompare.mockClear();
    await store.swapCompareDirection();
    expect(mockedCompare).not.toHaveBeenCalled();

    // Refresh reloads active compare target
    await store.refresh();
    expect(mockedCompare).toHaveBeenCalledWith(
      "room-1",
      expect.objectContaining({ base: "c3", head: "WORKING" }),
    );

    // Stale compare request is aborted when starting another compare or switching root/room
    const slowCompare = createDeferred<WorkspaceGitCompareResponse>();
    let slowSignal: AbortSignal | undefined;
    mockedCompare.mockImplementationOnce(async (_roomId, opts) => {
      slowSignal = opts.signal;
      return slowCompare.promise;
    });
    const pendingCompare = store.startCompare("c1", "c4");
    await store.selectRoot("channel:wt");
    expect(slowSignal?.aborted).toBe(true);
    expect(store.compareTarget.value).toBeNull();
    expect(store.compareAnchorSha.value).toBeNull();
    expect(store.compareDetail.value).toBeNull();
    slowCompare.resolve(makeCompareResponse("main", "c1", "c4"));
    await pendingCompare;
    expect(store.compareDetail.value).toBeNull();

    // Direct compareWithWorking + room switch cleanup
    await store.compareWithWorking("c5");
    expect(store.compareTarget.value?.headIsWorking).toBe(true);
    roomId.value = "room-2";
    await nextTick();
    expect(store.compareTarget.value).toBeNull();
    expect(store.compareDetail.value).toBeNull();
    expect(store.uncommittedSelected.value).toBe(false);
  });

  it("cancels pending debounced search and author timers when clearAllFilters runs", async () => {
    vi.useFakeTimers();
    try {
      const store = createStore({
        roomId: "room-1",
        roots: [makeRoot({ rootId: "main", kind: "main" })],
        autoLoad: false,
        searchDebounceMs: 220,
      });
      await store.loadLog();
      mockedLog.mockClear();

      store.setSearchQuery("pending-msg");
      store.setAuthorQuery("pending-author");
      await store.clearAllFilters();

      expect(store.searchQuery.value).toBe("");
      expect(store.activeSearchQuery.value).toBe("");
      expect(store.authorQuery.value).toBe("");
      expect(store.activeAuthorQuery.value).toBe("");
      expect(mockedLog).toHaveBeenCalledTimes(1);

      await vi.advanceTimersByTimeAsync(300);
      expect(mockedLog).toHaveBeenCalledTimes(1);
      expect(store.activeSearchQuery.value).toBe("");
      expect(store.activeAuthorQuery.value).toBe("");
    } finally {
      vi.useRealTimers();
    }
  });

  it("loads remotes and stashes alongside graph without blocking log on secondary failures", async () => {
    const main = makeRoot({ rootId: "main", kind: "main" });
    mockedRemotes.mockRejectedValueOnce(new Error("remotes unavailable"));
    mockedStashes.mockRejectedValueOnce(new Error("stashes unavailable"));

    const store = createStore({
      roomId: "room-1",
      roots: [main],
      autoLoad: true,
    });

    await vi.waitFor(() => {
      expect(store.refsLoading.value).toBe(false);
      expect(store.logLoading.value).toBe(false);
      expect(store.remotesLoading.value).toBe(false);
      expect(store.stashesLoading.value).toBe(false);
      expect(store.commits.value).toHaveLength(2);
    });

    // Main log and refs still load cleanly even when remotes / stashes fail
    expect(store.commits.value.map((c) => c.sha)).toEqual(["c3", "c2"]);
    expect(store.refs.value).toHaveLength(3);
    expect(store.logError.value).toBeNull();
    expect(store.remotes.value).toEqual([]);
    expect(store.remotesError.value).toBeInstanceOf(Error);
    expect((store.remotesError.value as Error).message).toContain("remotes unavailable");
    expect(store.stashes.value).toEqual([]);
    expect(store.stashesError.value).toBeInstanceOf(Error);
    expect((store.stashesError.value as Error).message).toContain("stashes unavailable");

    // Subsequent refresh recovers remotes and stashes
    mockedRemotes.mockResolvedValueOnce(makeRemotesResponse("main"));
    mockedStashes.mockResolvedValueOnce(makeStashesResponse("main", [makeStash(0), makeStash(1)]));

    await store.refresh();
    expect(store.remotes.value.map((r) => r.name)).toEqual(["origin"]);
    expect(store.remotesError.value).toBeNull();
    expect(store.stashes.value.map((s) => s.selector)).toEqual(["stash@{0}", "stash@{1}"]);
    expect(store.stashesError.value).toBeNull();
    expect(store.showStashes.value).toBe(true);
  });

  it("manages stash selection mutual exclusion, race aborts, visibility toggle, and refresh/root/room cleanup", async () => {
    const main = makeRoot({ rootId: "main", kind: "main" });
    const wt = makeRoot({ rootId: "channel:wt", channelId: "wt" });
    const roomId = ref("room-1");

    mockedStashes.mockResolvedValue(makeStashesResponse("main", [makeStash(0), makeStash(1)]));

    const store = createStore({
      roomId,
      roots: [main, wt],
      autoLoad: false,
    });

    await store.refresh();

    // Mutual exclusion: selecting stash clears selectedCommitSha / compareTarget / uncommittedSelected
    await store.selectCommit("c3");
    expect(store.selectedCommitSha.value).toBe("c3");

    await store.selectStash(0);
    expect(store.selectedCommitSha.value).toBeNull();
    expect(store.compareTarget.value).toBeNull();
    expect(store.uncommittedSelected.value).toBe(false);
    expect(store.selectedStashIndex.value).toBe(0);
    expect(store.selectedStash.value?.selector).toBe("stash@{0}");
    expect(store.stashDetail.value?.files[0]?.path).toBe("src/stash-0.ts");
    expect(mockedStashDetail).toHaveBeenCalledTimes(1);

    // Re-selecting same already-loaded stash skips duplicate fetch
    await store.selectStash(0);
    expect(mockedStashDetail).toHaveBeenCalledTimes(1);

    // Race protection: slow stash@{1} fetch is aborted when switching rapidly to stash@{0}
    const slowDetail = createDeferred<WorkspaceGitStashDetailResponse>();
    let slowSignal: AbortSignal | undefined;
    mockedStashDetail.mockImplementationOnce(async (_roomId, opts) => {
      slowSignal = opts.signal;
      return slowDetail.promise;
    });
    const pendingStash1 = store.selectStash(1);
    const fastStash0 = store.selectStash(0);
    expect(slowSignal?.aborted).toBe(true);
    await fastStash0;
    slowDetail.resolve(makeStashDetailResponse("main", 1));
    await pendingStash1;
    expect(store.selectedStashIndex.value).toBe(0);
    expect(store.stashDetail.value?.index).toBe(0);

    // Selecting a commit, compare target, or uncommitted row clears stash selection
    await store.selectCommit("c2");
    expect(store.selectedStashIndex.value).toBeNull();
    expect(store.stashDetail.value).toBeNull();

    await store.selectStash(1);
    await store.startCompare("c2", "c3");
    expect(store.selectedStashIndex.value).toBeNull();
    expect(store.stashDetail.value).toBeNull();

    await store.selectStash(0);
    store.selectUncommitted(true);
    expect(store.selectedStashIndex.value).toBeNull();
    expect(store.stashDetail.value).toBeNull();

    // Hiding stashes clears active stash selection & detail
    await store.selectStash(0);
    expect(store.selectedStashIndex.value).toBe(0);
    store.setShowStashes(false);
    expect(store.showStashes.value).toBe(false);
    expect(store.selectedStashIndex.value).toBeNull();
    expect(store.stashDetail.value).toBeNull();

    // Refresh clears active stash selection if that stash was dropped/popped without fetching stale detail (no 404 race)
    store.setShowStashes(true);
    await store.selectStash(1);
    mockedStashDetail.mockClear();
    mockedStashes.mockResolvedValueOnce(makeStashesResponse("main", [makeStash(0)]));
    await store.refresh();
    expect(store.selectedStashIndex.value).toBeNull();
    expect(store.stashDetail.value).toBeNull();
    expect(mockedStashDetail).not.toHaveBeenCalled();

    // Refresh reloads stash detail after stashes list confirms selected stash still exists
    await store.selectStash(0);
    mockedStashDetail.mockClear();
    mockedStashes.mockResolvedValueOnce(makeStashesResponse("main", [makeStash(0)]));
    await store.refresh();
    expect(store.selectedStashIndex.value).toBe(0);
    expect(mockedStashDetail).toHaveBeenCalledTimes(1);

    // Root switch clears remotes/stashes/stashDetail and reloads for new root
    await store.selectStash(0);
    mockedRemotes.mockResolvedValueOnce(makeRemotesResponse("channel:wt"));
    mockedStashes.mockResolvedValueOnce(makeStashesResponse("channel:wt", []));
    await store.selectRoot("channel:wt");
    expect(store.selectedStashIndex.value).toBeNull();
    expect(store.stashDetail.value).toBeNull();
    expect(store.stashes.value).toEqual([]);
    expect(store.remotes.value[0]?.fetchUrl).toContain("channel:wt");

    // Room switch aborts & wipes remotes/stashes/stashDetail
    roomId.value = "room-2";
    await nextTick();
    expect(store.remotes.value).toEqual([]);
    expect(store.stashes.value).toEqual([]);
    expect(store.selectedStashIndex.value).toBeNull();
    expect(store.stashDetail.value).toBeNull();
  });
});
