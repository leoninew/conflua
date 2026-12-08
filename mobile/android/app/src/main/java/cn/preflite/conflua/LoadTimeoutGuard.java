package cn.preflite.conflua;

import java.util.function.Consumer;

final class LoadTimeoutGuard {

    static final long DEFAULT_TIMEOUT_MS = 10_000L;

    interface Scheduler {
        void schedule(Runnable task, long delayMs);
        void cancel(Runnable task);
    }

    private final Scheduler scheduler;
    private final long timeoutMs;
    private final Consumer<String> onTimeout;

    private long generation;
    private boolean armed;
    private boolean pageStarted;
    private String activeUrl;
    private Runnable pendingTask;

    LoadTimeoutGuard(Scheduler scheduler, long timeoutMs, Consumer<String> onTimeout) {
        if (scheduler == null) {
            throw new IllegalArgumentException("scheduler is required");
        }
        if (timeoutMs <= 0) {
            throw new IllegalArgumentException("timeoutMs must be positive");
        }
        if (onTimeout == null) {
            throw new IllegalArgumentException("onTimeout is required");
        }
        this.scheduler = scheduler;
        this.timeoutMs = timeoutMs;
        this.onTimeout = onTimeout;
    }

    void start(String url) {
        cancel();
        if (isBlank(url)) {
            return;
        }
        long expectedGeneration = ++generation;
        armed = true;
        pageStarted = false;
        activeUrl = url;
        Runnable task = () -> {
            if (!armed || generation != expectedGeneration) {
                return;
            }
            String timedOutUrl = activeUrl;
            armed = false;
            pageStarted = false;
            activeUrl = null;
            pendingTask = null;
            onTimeout.accept(timedOutUrl);
        };
        pendingTask = task;
        scheduler.schedule(task, timeoutMs);
    }

    void onPageStarted(String url) {
        if (isBlank(url) || isAboutBlank(url)) {
            return;
        }
        if (!armed) {
            start(url);
        }
        if (armed) {
            pageStarted = true;
            activeUrl = url;
        }
    }

    void onPageFinished(String url) {
        if (!armed || isAboutBlank(url)) {
            return;
        }
        if (!pageStarted && activeUrl != null && !activeUrl.equals(url)) {
            return;
        }
        cancel();
    }

    void cancel() {
        generation++;
        armed = false;
        pageStarted = false;
        activeUrl = null;
        if (pendingTask != null) {
            scheduler.cancel(pendingTask);
            pendingTask = null;
        }
    }

    boolean isArmed() {
        return armed;
    }

    String activeUrl() {
        return activeUrl;
    }

    private static boolean isBlank(String value) {
        return value == null || value.trim().isEmpty();
    }

    private static boolean isAboutBlank(String url) {
        return url != null && "about:blank".equalsIgnoreCase(url.trim());
    }
}
