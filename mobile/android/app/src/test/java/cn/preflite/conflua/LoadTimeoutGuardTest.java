package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.util.ArrayList;
import java.util.List;
import org.junit.Test;

public final class LoadTimeoutGuardTest {

    private static final class FakeScheduler implements LoadTimeoutGuard.Scheduler {
        final List<Runnable> scheduled = new ArrayList<>();
        final List<Runnable> cancelled = new ArrayList<>();
        long lastDelayMs = -1;

        @Override
        public void schedule(Runnable task, long delayMs) {
            scheduled.add(task);
            lastDelayMs = delayMs;
        }

        @Override
        public void cancel(Runnable task) {
            cancelled.add(task);
        }

        Runnable latest() {
            return scheduled.get(scheduled.size() - 1);
        }
    }

    @Test
    public void firesTimeoutWhenPageNeverFinishes() {
        FakeScheduler scheduler = new FakeScheduler();
        List<String> timedOut = new ArrayList<>();
        LoadTimeoutGuard guard = new LoadTimeoutGuard(scheduler, LoadTimeoutGuard.DEFAULT_TIMEOUT_MS, timedOut::add);

        guard.start("http://192.168.1.20:9082");
        assertTrue(guard.isArmed());
        assertEquals(10_000L, scheduler.lastDelayMs);

        scheduler.latest().run();
        assertFalse(guard.isArmed());
        assertEquals(List.of("http://192.168.1.20:9082"), timedOut);
    }

    @Test
    public void cancelsOnNormalPageFinishIncludingSpaReplaceState() {
        FakeScheduler scheduler = new FakeScheduler();
        List<String> timedOut = new ArrayList<>();
        LoadTimeoutGuard guard = new LoadTimeoutGuard(scheduler, 10_000L, timedOut::add);

        guard.start("https://conflua.preflite.cn/?instance=work01");
        guard.onPageStarted("https://conflua.preflite.cn/?instance=work01");
        guard.onPageFinished("https://conflua.preflite.cn/rooms/r1/channels/c1?instance=work01");

        assertFalse(guard.isArmed());
        assertEquals(1, scheduler.cancelled.size());
        scheduler.latest().run();
        assertTrue(timedOut.isEmpty());
    }

    @Test
    public void ignoresStaleFinishFromPreviousNavigationAndAboutBlank() {
        FakeScheduler scheduler = new FakeScheduler();
        List<String> timedOut = new ArrayList<>();
        LoadTimeoutGuard guard = new LoadTimeoutGuard(scheduler, 10_000L, timedOut::add);

        guard.start("https://conflua.preflite.cn/?instance=hostB");
        guard.onPageFinished("about:blank");
        assertTrue(guard.isArmed());

        // Aborted previous host emits a stale onPageFinished before new onPageStarted.
        guard.onPageFinished("https://conflua.preflite.cn/?instance=hostA");
        assertTrue(guard.isArmed());

        guard.onPageStarted("https://conflua.preflite.cn/?instance=hostB");
        scheduler.latest().run();
        assertEquals(List.of("https://conflua.preflite.cn/?instance=hostB"), timedOut);
    }

    @Test
    public void updatesRedirectedUrlWithoutResettingDeadline() {
        FakeScheduler scheduler = new FakeScheduler();
        List<String> timedOut = new ArrayList<>();
        LoadTimeoutGuard guard = new LoadTimeoutGuard(scheduler, 10_000L, timedOut::add);

        guard.start("http://192.168.1.20:9082");
        assertEquals(1, scheduler.scheduled.size());

        guard.onPageStarted("http://192.168.1.20:9082/");
        assertEquals(1, scheduler.scheduled.size());
        assertEquals("http://192.168.1.20:9082/", guard.activeUrl());

        scheduler.latest().run();
        assertEquals(List.of("http://192.168.1.20:9082/"), timedOut);
    }

    @Test
    public void cancelAndRestartInvalidateOlderTasks() {
        FakeScheduler scheduler = new FakeScheduler();
        List<String> timedOut = new ArrayList<>();
        LoadTimeoutGuard guard = new LoadTimeoutGuard(scheduler, 10_000L, timedOut::add);

        guard.start("http://192.168.1.20:9082");
        Runnable firstTask = scheduler.latest();

        guard.start("https://conflua.preflite.cn/?instance=host2");
        Runnable secondTask = scheduler.latest();
        assertEquals(1, scheduler.cancelled.size());

        // Even if the first task was already dispatched by Looper, generation guard drops it.
        firstTask.run();
        assertTrue(timedOut.isEmpty());
        assertTrue(guard.isArmed());

        guard.cancel();
        assertFalse(guard.isArmed());
        assertNull(guard.activeUrl());
        secondTask.run();
        assertTrue(timedOut.isEmpty());
    }

    @Test
    public void armsOnWebViewInitiatedNavigation() {
        FakeScheduler scheduler = new FakeScheduler();
        List<String> timedOut = new ArrayList<>();
        LoadTimeoutGuard guard = new LoadTimeoutGuard(scheduler, 10_000L, timedOut::add);

        guard.onPageStarted("about:blank");
        assertFalse(guard.isArmed());

        guard.onPageStarted("https://conflua.preflite.cn/?instance=direct");
        assertTrue(guard.isArmed());
        assertEquals(1, scheduler.scheduled.size());

        guard.onPageFinished("https://conflua.preflite.cn/?instance=direct");
        assertFalse(guard.isArmed());
    }
}
