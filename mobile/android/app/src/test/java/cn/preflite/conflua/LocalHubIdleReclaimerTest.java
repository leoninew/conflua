package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import java.util.ArrayList;
import java.util.List;
import org.junit.Test;

public final class LocalHubIdleReclaimerTest {

    private static final class FakeScheduler implements LocalHubCoordinator.Scheduler {
        static final class ScheduledTask {
            final Runnable task;
            final long delayMs;
            boolean cancelled;

            ScheduledTask(Runnable task, long delayMs) {
                this.task = task;
                this.delayMs = delayMs;
            }
        }

        final List<ScheduledTask> tasks = new ArrayList<>();

        @Override
        public void schedule(Runnable task, long delayMs) {
            tasks.add(new ScheduledTask(task, delayMs));
        }

        @Override
        public void cancel(Runnable task) {
            for (ScheduledTask scheduled : tasks) {
                if (scheduled.task == task) {
                    scheduled.cancelled = true;
                }
            }
        }

        ScheduledTask latest() {
            return tasks.isEmpty() ? null : tasks.get(tasks.size() - 1);
        }
    }

    @Test
    public void schedulesAndExecutesReclaimAfterIdleDelay() {
        FakeScheduler scheduler = new FakeScheduler();
        LocalHubCoordinator.IdleReclaimer reclaimer = new LocalHubCoordinator.IdleReclaimer(
            scheduler, LocalHubCoordinator.IDLE_RECLAIM_DELAY_MS
        );
        int[] reclaimCount = new int[] { 0 };

        assertFalse(reclaimer.isScheduled());
        assertEquals(60_000L, reclaimer.delayMs());

        reclaimer.schedule(() -> reclaimCount[0]++);
        assertTrue(reclaimer.isScheduled());
        assertEquals(1, scheduler.tasks.size());
        assertEquals(60_000L, scheduler.latest().delayMs);

        scheduler.latest().task.run();
        assertFalse(reclaimer.isScheduled());
        assertEquals(1, reclaimCount[0]);
    }

    @Test
    public void cancelsPendingReclaimOnReshowOrDestroyAndIgnoresStaleCallbacks() {
        FakeScheduler scheduler = new FakeScheduler();
        LocalHubCoordinator.IdleReclaimer reclaimer = new LocalHubCoordinator.IdleReclaimer(
            scheduler, LocalHubCoordinator.IDLE_RECLAIM_DELAY_MS
        );
        int[] reclaimCount = new int[] { 0 };

        reclaimer.schedule(() -> reclaimCount[0]++);
        FakeScheduler.ScheduledTask first = scheduler.latest();
        reclaimer.cancel();
        assertFalse(reclaimer.isScheduled());
        assertTrue(first.cancelled);

        // Even if a cancelled runnable still executes late, generation guard must ignore it.
        first.task.run();
        assertEquals(0, reclaimCount[0]);

        // Re-scheduling supersedes prior task cleanly.
        reclaimer.schedule(() -> reclaimCount[0]++);
        FakeScheduler.ScheduledTask second = scheduler.latest();
        reclaimer.schedule(() -> reclaimCount[0] += 10);
        FakeScheduler.ScheduledTask third = scheduler.latest();
        assertTrue(second.cancelled);
        second.task.run();
        assertEquals(0, reclaimCount[0]);
        third.task.run();
        assertEquals(10, reclaimCount[0]);
    }
}
