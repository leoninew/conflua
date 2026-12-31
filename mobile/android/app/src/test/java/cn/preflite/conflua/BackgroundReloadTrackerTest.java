package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.Test;

public final class BackgroundReloadTrackerTest {

    private static final class FakeScheduler implements BackgroundReloadTracker.Scheduler {
        final List<Runnable> scheduled = new ArrayList<>();
        final List<Long> delays = new ArrayList<>();
        final List<Runnable> cancelled = new ArrayList<>();

        @Override
        public void schedule(Runnable task, long delayMs) {
            scheduled.add(task);
            delays.add(delayMs);
        }

        @Override
        public void cancel(Runnable task) {
            cancelled.add(task);
        }

        Runnable latestTask() {
            return scheduled.get(scheduled.size() - 1);
        }

        long latestDelay() {
            return delays.get(delays.size() - 1);
        }
    }

    @Test
    public void ignoresAppReadyBeforeNavigationStarts() {
        FakeScheduler scheduler = new FakeScheduler();
        BackgroundReloadTracker tracker = new BackgroundReloadTracker(scheduler);

        long gen = tracker.begin("dev-1", "ep-1");
        assertTrue(tracker.isActive());
        assertEquals(gen, tracker.generation());
        assertEquals("dev-1", tracker.deviceId());
        assertEquals("ep-1", tracker.endpointId());

        // Stray notifyAppReady from the old document before onPageStarted must be ignored.
        assertEquals(-1L, tracker.consumeAppReadyForVisualCommit(ignored -> {}));
        assertTrue(tracker.isActive());
        assertFalse(tracker.isWaitingVisualCommit());
        assertTrue(scheduler.scheduled.isEmpty());
    }

    @Test
    public void completesHappyPathOnVisualCommitAndCancelsFallbackTimers() {
        FakeScheduler scheduler = new FakeScheduler();
        BackgroundReloadTracker tracker = new BackgroundReloadTracker(scheduler);
        AtomicInteger pageFallbackCount = new AtomicInteger();
        AtomicInteger visualFallbackCount = new AtomicInteger();

        long gen = tracker.begin(" dev-1 ", " ep-1 ");
        assertEquals("dev-1", tracker.deviceId());
        assertEquals("ep-1", tracker.endpointId());

        tracker.onPageStarted();
        tracker.onPageFinished(pageFallbackCount::incrementAndGet);
        assertEquals(1, scheduler.scheduled.size());
        assertEquals(BackgroundReloadTracker.PAGE_FINISHED_FALLBACK_MS, scheduler.latestDelay());
        Runnable pageFallbackTask = scheduler.latestTask();

        long commitGen = tracker.consumeAppReadyForVisualCommit(
            ignored -> visualFallbackCount.incrementAndGet()
        );
        assertEquals(gen, commitGen);
        assertTrue(tracker.isWaitingVisualCommit());
        assertTrue(scheduler.cancelled.contains(pageFallbackTask));
        assertEquals(2, scheduler.scheduled.size());
        assertEquals(BackgroundReloadTracker.VISUAL_COMMIT_FALLBACK_MS, scheduler.latestDelay());
        Runnable visualFallbackTask = scheduler.latestTask();

        // Duplicate notifyAppReady during visual commit wait must be ignored.
        assertEquals(-1L, tracker.consumeAppReadyForVisualCommit(
            ignored -> visualFallbackCount.incrementAndGet()
        ));

        // Visual state callback completes first.
        assertTrue(tracker.completeVisualCommit(commitGen));
        assertFalse(tracker.isActive());
        assertFalse(tracker.isWaitingVisualCommit());
        assertNull(tracker.deviceId());
        assertNull(tracker.endpointId());
        assertTrue(scheduler.cancelled.contains(visualFallbackTask));

        // Duplicate visual commit and already-dispatched timer runnables are ignored.
        assertFalse(tracker.completeVisualCommit(commitGen));
        pageFallbackTask.run();
        visualFallbackTask.run();
        assertEquals(0, pageFallbackCount.get());
        assertEquals(0, visualFallbackCount.get());
    }

    @Test
    public void acceptsAppReadyAfterPageStartedBeforePageFinished() {
        FakeScheduler scheduler = new FakeScheduler();
        BackgroundReloadTracker tracker = new BackgroundReloadTracker(scheduler);
        AtomicInteger pageFallbackCount = new AtomicInteger();

        long gen = tracker.begin("dev-1", "ep-1");
        tracker.onPageStarted();
        long commitGen = tracker.consumeAppReadyForVisualCommit(ignored -> {});
        assertEquals(gen, commitGen);

        // Late onPageFinished after appReady must not schedule a fallback timer.
        int scheduledBefore = scheduler.scheduled.size();
        tracker.onPageFinished(pageFallbackCount::incrementAndGet);
        assertEquals(scheduledBefore, scheduler.scheduled.size());
        assertEquals(0, pageFallbackCount.get());
    }

    @Test
    public void triggersPageFinishedFallbackAndVisualCommitFallback() {
        FakeScheduler scheduler = new FakeScheduler();
        BackgroundReloadTracker tracker = new BackgroundReloadTracker(scheduler);
        AtomicInteger fallbackDismissed = new AtomicInteger();

        long gen = tracker.begin("dev-1", "ep-1");
        tracker.onPageFinished(() -> {
            long commitGen = tracker.consumeAppReadyForVisualCommit(
                ignored -> fallbackDismissed.incrementAndGet()
            );
            assertEquals(gen, commitGen);
        });
        assertEquals(3_000L, scheduler.latestDelay());
        scheduler.latestTask().run();

        assertTrue(tracker.isWaitingVisualCommit());
        assertEquals(BackgroundReloadTracker.VISUAL_COMMIT_FALLBACK_MS, scheduler.latestDelay());

        // Simulate visual state callback never arriving; fallback finishes once.
        scheduler.latestTask().run();
        assertFalse(tracker.isActive());
        assertEquals(1, fallbackDismissed.get());
        assertFalse(tracker.completeVisualCommit(gen));
    }

    @Test
    public void cancelAndSupersedeInvalidateOlderGenerations() {
        FakeScheduler scheduler = new FakeScheduler();
        BackgroundReloadTracker tracker = new BackgroundReloadTracker(scheduler);
        AtomicInteger staleFallback = new AtomicInteger();
        AtomicInteger staleVisualFallback = new AtomicInteger();

        long gen1 = tracker.begin("dev-1", "ep-1");
        tracker.onPageStarted();
        tracker.onPageFinished(staleFallback::incrementAndGet);
        Runnable gen1PageFallback = scheduler.latestTask();

        // Cancel stops active reload and invalidates gen1.
        assertTrue(tracker.cancel());
        assertFalse(tracker.isActive());
        assertFalse(tracker.cancel());
        assertTrue(scheduler.cancelled.contains(gen1PageFallback));
        gen1PageFallback.run();
        assertEquals(0, staleFallback.get());

        // New reload generation supersedes previous pending visual commit.
        long gen2 = tracker.begin("dev-2", "ep-2");
        assertTrue(gen2 > gen1);
        tracker.onPageStarted();
        long commitGen2 = tracker.consumeAppReadyForVisualCommit(
            ignored -> staleVisualFallback.incrementAndGet()
        );
        Runnable gen2VisualFallback = scheduler.latestTask();

        long gen3 = tracker.begin("dev-3", "ep-3");
        assertTrue(gen3 > gen2);
        assertEquals("dev-3", tracker.deviceId());
        assertFalse(tracker.completeVisualCommit(commitGen2));
        gen2VisualFallback.run();
        assertEquals(0, staleVisualFallback.get());
        assertTrue(tracker.isActive());
        assertEquals("dev-3", tracker.deviceId());
    }

    @Test
    public void redirectPageStartedCancelsPreviousPageFinishedFallback() {
        FakeScheduler scheduler = new FakeScheduler();
        BackgroundReloadTracker tracker = new BackgroundReloadTracker(scheduler);
        AtomicInteger fallbackCount = new AtomicInteger();

        tracker.begin("dev-1", "ep-1");
        tracker.onPageFinished(fallbackCount::incrementAndGet);
        Runnable firstFallback = scheduler.latestTask();

        tracker.onPageStarted();
        assertTrue(scheduler.cancelled.contains(firstFallback));
        firstFallback.run();
        assertEquals(0, fallbackCount.get());
    }

    @Test
    public void normalizesBlankIdsToNull() {
        FakeScheduler scheduler = new FakeScheduler();
        BackgroundReloadTracker tracker = new BackgroundReloadTracker(scheduler);

        tracker.begin("   ", "");
        assertNull(tracker.deviceId());
        assertNull(tracker.endpointId());
    }

    @Test
    public void softRefreshAllowsImmediateVisualCommitWithoutPageLifecycleCallbacks() {
        FakeScheduler scheduler = new FakeScheduler();
        BackgroundReloadTracker tracker = new BackgroundReloadTracker(scheduler);
        AtomicInteger fallbackCount = new AtomicInteger();

        long gen = tracker.begin("dev-soft", "ep-soft");
        assertEquals(-1L, tracker.consumeAppReadyForVisualCommit(ignored -> fallbackCount.incrementAndGet()));

        tracker.markSoftRefreshStarted();
        long commitGen = tracker.consumeAppReadyForVisualCommit(
            ignored -> fallbackCount.incrementAndGet()
        );
        assertEquals(gen, commitGen);
        assertTrue(tracker.isWaitingVisualCommit());
        assertTrue(tracker.completeVisualCommit(commitGen));
        assertFalse(tracker.isActive());
        assertEquals(0, fallbackCount.get());
    }

    @Test(expected = IllegalArgumentException.class)
    public void rejectsNullScheduler() {
        new BackgroundReloadTracker(null);
    }

    @Test(expected = IllegalArgumentException.class)
    public void rejectsNonPositivePageFinishedFallback() {
        new BackgroundReloadTracker(new FakeScheduler(), 0L, 100L);
    }

    @Test(expected = IllegalArgumentException.class)
    public void rejectsNonPositiveVisualCommitFallback() {
        new BackgroundReloadTracker(new FakeScheduler(), 100L, -1L);
    }
}
