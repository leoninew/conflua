package cn.preflite.conflua;

import java.util.function.LongConsumer;

/**
 * Tracks an in-place background reload triggered from LocalHub so stale callbacks
 * from cancelled or superseded generations cannot dismiss the overlay or clear a
 * newer refresh state.
 */
final class BackgroundReloadTracker {

    static final long PAGE_FINISHED_FALLBACK_MS = 3_000L;
    static final long VISUAL_COMMIT_FALLBACK_MS = 350L;

    interface Scheduler {
        void schedule(Runnable task, long delayMs);
        void cancel(Runnable task);
    }

    private final Scheduler scheduler;
    private final long pageFinishedFallbackMs;
    private final long visualCommitFallbackMs;

    private long generation;
    private long fallbackToken;
    private boolean active;
    private boolean pageStarted;
    private boolean pageFinished;
    private boolean appReadyReceived;
    private boolean waitingVisualCommit;
    private String deviceId;
    private String endpointId;
    private Runnable pendingFallbackTask;
    private Runnable pendingVisualCommitTask;

    BackgroundReloadTracker(Scheduler scheduler) {
        this(scheduler, PAGE_FINISHED_FALLBACK_MS, VISUAL_COMMIT_FALLBACK_MS);
    }

    BackgroundReloadTracker(
        Scheduler scheduler,
        long pageFinishedFallbackMs,
        long visualCommitFallbackMs
    ) {
        if (scheduler == null) {
            throw new IllegalArgumentException("scheduler is required");
        }
        if (pageFinishedFallbackMs <= 0L) {
            throw new IllegalArgumentException("pageFinishedFallbackMs must be positive");
        }
        if (visualCommitFallbackMs <= 0L) {
            throw new IllegalArgumentException("visualCommitFallbackMs must be positive");
        }
        this.scheduler = scheduler;
        this.pageFinishedFallbackMs = pageFinishedFallbackMs;
        this.visualCommitFallbackMs = visualCommitFallbackMs;
    }

    long begin(String deviceId, String endpointId) {
        cancelTimers();
        long nextGeneration = ++generation;
        active = true;
        pageStarted = false;
        pageFinished = false;
        appReadyReceived = false;
        waitingVisualCommit = false;
        this.deviceId = normalizeId(deviceId);
        this.endpointId = normalizeId(endpointId);
        return nextGeneration;
    }

    void onPageStarted() {
        if (!active || appReadyReceived || waitingVisualCommit) {
            return;
        }
        pageStarted = true;
        pageFinished = false;
        cancelFallbackTimer();
    }

    void markSoftRefreshStarted() {
        if (!active || appReadyReceived || waitingVisualCommit) {
            return;
        }
        pageStarted = true;
        pageFinished = true;
        cancelFallbackTimer();
    }

    void onPageFinished(Runnable onFallbackReady) {
        if (!active || appReadyReceived || waitingVisualCommit) {
            return;
        }
        pageStarted = true;
        pageFinished = true;
        cancelFallbackTimer();
        if (onFallbackReady == null) {
            return;
        }
        long expectedGeneration = generation;
        long expectedFallbackToken = ++fallbackToken;
        Runnable task = () -> {
            if (!active
                || generation != expectedGeneration
                || fallbackToken != expectedFallbackToken
                || appReadyReceived
                || waitingVisualCommit) {
                return;
            }
            pendingFallbackTask = null;
            onFallbackReady.run();
        };
        pendingFallbackTask = task;
        scheduler.schedule(task, pageFinishedFallbackMs);
    }

    long consumeAppReadyForVisualCommit(LongConsumer onCommitFallback) {
        if (!active || appReadyReceived || (!pageStarted && !pageFinished)) {
            return -1L;
        }
        appReadyReceived = true;
        waitingVisualCommit = true;
        cancelTimers();
        long expectedGeneration = generation;
        if (onCommitFallback != null) {
            Runnable task = () -> {
                if (completeVisualCommit(expectedGeneration)) {
                    onCommitFallback.accept(expectedGeneration);
                }
            };
            pendingVisualCommitTask = task;
            scheduler.schedule(task, visualCommitFallbackMs);
        }
        return expectedGeneration;
    }

    boolean completeVisualCommit(long expectedGeneration) {
        if (!active || !waitingVisualCommit || generation != expectedGeneration) {
            return false;
        }
        generation++;
        resetState();
        return true;
    }

    boolean cancel() {
        boolean wasActive = active;
        generation++;
        resetState();
        return wasActive;
    }

    boolean isActive() {
        return active;
    }

    boolean isWaitingVisualCommit() {
        return active && waitingVisualCommit;
    }

    long generation() {
        return generation;
    }

    String deviceId() {
        return deviceId;
    }

    String endpointId() {
        return endpointId;
    }

    private void resetState() {
        cancelTimers();
        active = false;
        pageStarted = false;
        pageFinished = false;
        appReadyReceived = false;
        waitingVisualCommit = false;
        deviceId = null;
        endpointId = null;
    }

    private void cancelTimers() {
        cancelFallbackTimer();
        cancelVisualCommitTimer();
    }

    private void cancelFallbackTimer() {
        fallbackToken++;
        if (pendingFallbackTask != null) {
            scheduler.cancel(pendingFallbackTask);
            pendingFallbackTask = null;
        }
    }

    private void cancelVisualCommitTimer() {
        if (pendingVisualCommitTask != null) {
            scheduler.cancel(pendingVisualCommitTask);
            pendingVisualCommitTask = null;
        }
    }

    private static String normalizeId(String value) {
        if (value == null) {
            return null;
        }
        String trimmed = value.trim();
        return trimmed.isEmpty() ? null : trimmed;
    }
}
