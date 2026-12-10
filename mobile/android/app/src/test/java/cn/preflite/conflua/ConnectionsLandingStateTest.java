package cn.preflite.conflua;

import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public final class ConnectionsLandingStateTest {

    @Test
    public void coldLaunchDoesNotRequestConnectionsLanding() {
        MainActivity.ConnectionsLandingState state = new MainActivity.ConnectionsLandingState();

        state.restore(true, false);
        assertFalse(state.save());
        assertFalse(state.consume());

        // Even if a stale boolean is passed during cold launch, cold launch never lands on /connections.
        state.restore(true, true);
        assertFalse(state.save());
        assertFalse(state.consume());
    }

    @Test
    public void preservesLandingAcrossRecreateAndConsumesAtomicallyOnce() {
        MainActivity.ConnectionsLandingState beforeRecreate = new MainActivity.ConnectionsLandingState();
        beforeRecreate.restore(true, false);
        beforeRecreate.onSwitchStarted();
        beforeRecreate.onActivation(true, true);

        boolean saved = beforeRecreate.save();
        assertTrue(saved);

        MainActivity.ConnectionsLandingState afterRecreate = new MainActivity.ConnectionsLandingState();
        afterRecreate.restore(false, saved);

        assertTrue(afterRecreate.consume());
        assertFalse(afterRecreate.consume());
        assertFalse(afterRecreate.save());
    }

    @Test
    public void clearsLandingOnPreflightFailureRegularSwitchOrNoOpActivation() {
        MainActivity.ConnectionsLandingState state = new MainActivity.ConnectionsLandingState();

        // Preflight failure keeps flag false.
        state.onSwitchStarted();
        state.onSwitchFailed();
        assertFalse(state.save());
        assertFalse(state.consume());

        // Regular selectGateway / addGateway / offline panel activation clears flag even across recreate.
        state.onActivation(true, true);
        assertTrue(state.save());
        state.onActivation(false, true);
        assertFalse(state.save());
        assertFalse(state.consume());

        // Already on active origin without reload/recreate does not leave a stale pending flag.
        state.onActivation(true, false);
        assertFalse(state.save());
        assertFalse(state.consume());

        // Starting a new switch resets any unconsumed pending flag.
        state.onActivation(true, true);
        assertTrue(state.save());
        state.onSwitchStarted();
        assertFalse(state.save());
        assertFalse(state.consume());
    }

    @Test
    public void addGatewayAndStayOnConnectionsSemanticsMatchConnectNowAndPreflightRules() {
        String activeOrigin = "https://conflua.preflite.cn";
        String newLanOrigin = "http://192.168.1.20:9082";

        // Adding any non-active gateway always requires preflight before persistence, even when connectNow == false.
        assertTrue(MainActivity.shouldAddPreflight(newLanOrigin, activeOrigin, false));
        assertTrue(MainActivity.shouldAddPreflight(newLanOrigin, activeOrigin, true));
        assertFalse(MainActivity.shouldAddPreflight(activeOrigin, activeOrigin, false));
        assertTrue(MainActivity.shouldAddPreflight(activeOrigin, activeOrigin, true));

        // connectNow == false: neither connect preflight nor connectionsLanding is triggered.
        assertFalse(MainActivity.shouldConnectPreflight(false, newLanOrigin, activeOrigin, false));
        assertFalse(MainActivity.shouldConnectPreflight(false, newLanOrigin, activeOrigin, true));

        MainActivity.ConnectionsLandingState state = new MainActivity.ConnectionsLandingState();
        state.restore(true, false);
        assertFalse(state.save());
        assertFalse(state.consume());

        // connectNow == true with a new origin triggers preflight and preserves landing across recreate.
        assertTrue(MainActivity.shouldConnectPreflight(true, newLanOrigin, activeOrigin, false));
        state.onSwitchStarted();
        state.onActivation(true, true);
        assertTrue(state.save());
        MainActivity.ConnectionsLandingState recreated = new MainActivity.ConnectionsLandingState();
        recreated.restore(false, state.save());
        assertTrue(recreated.consume());
        assertFalse(recreated.consume());

        // connectNow == true with same healthy origin does not require preflight and does not arm stale flag.
        assertFalse(MainActivity.shouldConnectPreflight(true, activeOrigin, activeOrigin, false));
        state.onActivation(true, false);
        assertFalse(state.save());
        assertFalse(state.consume());

        // connectNow == true with same origin while recovering from offline error triggers preflight and lands back.
        assertTrue(MainActivity.shouldConnectPreflight(true, activeOrigin, activeOrigin, true));
        state.onSwitchStarted();
        state.onActivation(true, true);
        assertTrue(state.consume());
        assertFalse(state.consume());
    }
}
