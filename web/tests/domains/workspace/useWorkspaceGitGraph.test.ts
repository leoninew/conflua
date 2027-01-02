import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, ref, type EffectScope } from "vue";

vi.mock("@/services/workspaceFilesApi", () => ({
  fetchWorkspaceGitRefs: vi.fn(),
  fetchWorkspaceGitLog: vi.fn(),
  fetchWorkspaceGitCommitDetail: vi.fn(),
  postWorkspaceGitFetch: vi.fn(),
  postWorkspaceGitPull: vi.fn(),
  postWorkspaceGitPush: vi.fn(),
}));

import {
  fetchWorkspaceGitCommitDetail,
  fetchWorkspaceGitLog,
  fetchWorkspaceGitRefs,
  postWorkspaceGitFetch,
  postWorkspaceGitPull,
  postWorkspaceGitPush,
} from "@/services/workspaceFilesApi";
import type {
  WorkspaceGitCommit,
  WorkspaceGitCommitDetailResponse,
  WorkspaceGitLogResponse,
  WorkspaceGitRefsResponse,
  WorkspaceGitWriteResult,
  WorkspaceRoot,
} from "@/services/workspaceFilesApi";
import { useWorkspaceGitGraph } from "@/domains/workspace/useWorkspaceGitGraph";

const mockedRefs = vi.mocked(fetchWorkspaceGitRefs);
const mockedLog = vi.mocked(fetchWorkspaceGitLog);
const mockedDetail = vi.mocked(fetchWorkspaceGitCommitDetail);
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

function makeDetailResponse(rootId: string, sha: string): WorkspaceGitCommitDetailResponse {
  return {
    rootId,
    sha,
    shortSha: sha.slice(0, 8),
    parents: [],
    subject: `detail ${rootId}:${sha}`,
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
      makeDetailResponse(opts.rootId ?? "main", opts.sha),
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
    expect(store.commitDetail.value?.subject).toBe("detail main:c1");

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
    expect(store.commitDetail.value?.subject).toBe("detail channel:wt:c1");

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
});
