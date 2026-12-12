package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;
import org.junit.Test;

public final class DeviceConnectionControllerTest {

    private static final class MemoryStore implements ServerProfiles.Store {
        final Map<String, String> data = new HashMap<>();

        @Override
        public String getString(String key, String fallback) {
            return data.getOrDefault(key, fallback);
        }

        @Override
        public void save(Map<String, String> values, String... removals) {
            data.putAll(values);
            for (String removal : removals) {
                data.remove(removal);
            }
        }
    }

    private static final class StartupFailure {
        final String deviceId;
        final String deviceLabel;
        final String origin;
        final String errorCode;
        final String message;
        final boolean permissionDenied;

        StartupFailure(
            String deviceId,
            String deviceLabel,
            String origin,
            String errorCode,
            String message,
            boolean permissionDenied
        ) {
            this.deviceId = deviceId;
            this.deviceLabel = deviceLabel;
            this.origin = origin;
            this.errorCode = errorCode;
            this.message = message;
            this.permissionDenied = permissionDenied;
        }
    }

    private static final class FakeHost implements DeviceConnectionController.Host {
        final ServerProfiles profiles;
        boolean alive = true;
        boolean failedPage = false;
        boolean networkReady = true;
        boolean permissionNeeded = false;
        int permissionRequests = 0;
        final List<ServerProfiles.DeviceSelection> activations = new CopyOnWriteArrayList<>();
        final List<DeviceConnectionController.ProvisionalEndpoint> provisionalActivations =
            new CopyOnWriteArrayList<>();
        final List<DeviceConnectionController.ProvisionalEndpoint> provisionalPendings =
            new CopyOnWriteArrayList<>();
        final List<String> dispatchedDetails = new CopyOnWriteArrayList<>();
        final List<StartupFailure> startupFailures = new CopyOnWriteArrayList<>();
        final CountDownLatch resultLatch;

        FakeHost(ServerProfiles profiles, int expectedEvents) {
            this.profiles = profiles;
            this.resultLatch = new CountDownLatch(expectedEvents);
        }

        @Override
        public boolean isUiAlive() {
            return alive;
        }

        @Override
        public boolean hasFailedPage() {
            return failedPage;
        }

        @Override
        public boolean isNetworkReady() {
            return networkReady;
        }

        @Override
        public boolean needsLocalNetworkPermission(String origin) {
            return permissionNeeded && GateUrlPolicy.isLocalNetworkOrigin(origin);
        }

        @Override
        public void requestLocalNetworkPermission() {
            permissionRequests++;
        }

        @Override
        public void runOnUiThread(Runnable task) {
            task.run();
        }

        @Override
        public void refreshOfflineProfiles() {}

        @Override
        public void setOfflinePanelPending(String deviceId) {}

        @Override
        public void applyActivation(ServerProfiles.DeviceSelection selection) {
            activations.add(selection);
            resultLatch.countDown();
        }

        @Override
        public void applyProvisionalActivation(DeviceConnectionController.ProvisionalEndpoint provisional) {
            provisionalActivations.add(provisional);
            resultLatch.countDown();
        }

        @Override
        public void recordProvisionalPending(DeviceConnectionController.ProvisionalEndpoint provisional) {
            provisionalPendings.add(provisional);
        }

        @Override
        public void dispatchActionResult(String detailJson) {
            dispatchedDetails.add(detailJson);
            resultLatch.countDown();
        }

        @Override
        public void onStartupProbeFailed(
            String deviceId,
            String deviceLabel,
            String origin,
            String errorCode,
            String message,
            boolean permissionDenied
        ) {
            startupFailures.add(new StartupFailure(
                deviceId, deviceLabel, origin, errorCode, message, permissionDenied
            ));
            resultLatch.countDown();
        }

        @Override
        public String shellInfoJson() {
            return profiles.buildShellInfoJson("test", "Android");
        }

        @Override
        public String permissionRequiredMessage() {
            return "Local network permission required";
        }

        @Override
        public String deviceOfflineMessage() {
            return "Device offline";
        }

        @Override
        public String sslErrorMessage() {
            return "SSL error";
        }

        @Override
        public String timeoutErrorMessage() {
            return "Timeout";
        }

        @Override
        public String httpErrorMessage(int statusCode) {
            return "HTTP " + statusCode;
        }
    }

    @Test
    public void ranksRoutesAndResolvesFailureCodes() {
        ServerProfiles.EndpointRecord lan = new ServerProfiles.EndpointRecord(
            "lan-id", "lan", "http://192.168.1.20:9082", "desk_01", 1, "unknown"
        );
        ServerProfiles.EndpointRecord gate = new ServerProfiles.EndpointRecord(
            "gate-id", "gate", "https://gate.example", "desk_01", 1, "unknown"
        );
        assertEquals(0, DeviceConnectionController.endpointRouteRank("lan", true, "authorized"));
        assertEquals(1, DeviceConnectionController.endpointRouteRank("gate", true, "authorized"));
        assertEquals(2, DeviceConnectionController.endpointRouteRank("lan", true, "unpaired"));
        assertEquals(3, DeviceConnectionController.endpointRouteRank("gate", true, "revoked"));
        assertEquals(4, DeviceConnectionController.endpointRouteRank("lan", false, "authorized"));
        assertNull(DeviceConnectionController.chooseEndpoint(Arrays.asList(gate, lan), Collections.emptyMap()));

        Map<String, GatewayReachabilityProbe.Result> sslFailure = Collections.singletonMap(
            gate.id,
            GatewayReachabilityProbe.Result.accessFailure(GatewayReachabilityProbe.ERROR_SSL, 0, "tls", false)
        );
        assertEquals(
            GatewayReachabilityProbe.ERROR_SSL,
            DeviceConnectionController.resolveDeviceFailureError(Collections.singletonList(gate), sslFailure)
        );

        Map<String, GatewayReachabilityProbe.Result> permFailure = Collections.singletonMap(
            lan.id,
            GatewayReachabilityProbe.Result.accessFailure(
                GatewayReachabilityProbe.ERROR_PERMISSION_DENIED, 0, "denied", false
            )
        );
        assertEquals(
            GatewayReachabilityProbe.ERROR_PERMISSION_DENIED,
            DeviceConnectionController.resolveDeviceFailureError(Collections.singletonList(lan), permFailure)
        );
    }

    @Test
    public void cancelsSupersededRequestGenerationWhenSecondRequestStarts() throws Exception {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        ServerProfiles.DeviceSelection dev1 = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.10:9082", "pc-1", "PC 1", true, false
        );
        ServerProfiles.DeviceSelection dev2 = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.20:9082", "pc-2", "PC 2", true, false
        );
        FakeHost host = new FakeHost(profiles, 1);
        CountDownLatch slowStarted = new CountDownLatch(1);
        CountDownLatch releaseSlow = new CountDownLatch(1);

        DeviceConnectionController controller = new DeviceConnectionController(
            profiles,
            host,
            endpoint -> {
                if (endpoint.origin.endsWith(".10:9082")) {
                    slowStarted.countDown();
                    try {
                        releaseSlow.await(2, TimeUnit.SECONDS);
                    } catch (InterruptedException ignored) {
                        Thread.currentThread().interrupt();
                    }
                    return new GatewayReachabilityProbe.Result(
                        true, null, 200, null, "pc-1", "PC 1", "unpaired", true, true
                    );
                }
                return new GatewayReachabilityProbe.Result(
                    true, null, 200, null, "pc-2", "PC 2", "unpaired", true, true
                );
            },
            Executors.newCachedThreadPool()
        );
        try {
            controller.connectDevice(dev1.device.id, null, false);
            assertTrue(slowStarted.await(2, TimeUnit.SECONDS));
            controller.connectDevice(dev2.device.id, null, false);
            assertTrue(host.resultLatch.await(2, TimeUnit.SECONDS));
            releaseSlow.countDown();
            Thread.sleep(50);

            assertEquals(1, host.activations.size());
            assertEquals("pc-2", host.activations.get(0).device.serverDeviceId);
            assertEquals(dev2.device.id, profiles.activeDeviceId());
        } finally {
            controller.shutdown();
        }
    }

    @Test
    public void fallsBackToGateEndpointWhenAndroid37LocalNetworkPermissionIsDenied() throws Exception {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        ServerProfiles.DeviceSelection gate = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://gate.example", "desk_01", "Desk", true, false
        );
        profiles.addOrMergeDeviceEndpoint("lan", "http://192.168.1.20:9082", "desk_01", "", false, false);
        FakeHost host = new FakeHost(profiles, 1);
        host.permissionNeeded = true;
        List<String> probedOrigins = new CopyOnWriteArrayList<>();

        DeviceConnectionController controller = new DeviceConnectionController(
            profiles,
            host,
            endpoint -> {
                probedOrigins.add(endpoint.origin);
                return new GatewayReachabilityProbe.Result(
                    true, null, 200, null, "desk_01", "Desk", "unpaired", true, true
                );
            },
            Executors.newCachedThreadPool()
        );
        try {
            String pending = controller.connectDevice(gate.device.id, null, false);
            assertTrue(pending.contains("\"pending\":true"));
            assertEquals(1, host.permissionRequests);
            assertTrue(controller.onLocalNetworkPermissionResult(false));
            assertTrue(host.resultLatch.await(2, TimeUnit.SECONDS));

            assertEquals(Collections.singletonList("https://gate.example"), probedOrigins);
            assertEquals(1, host.activations.size());
            assertEquals("gate", host.activations.get(0).endpoint.mode);
        } finally {
            controller.shutdown();
        }
    }

    @Test
    public void rejectsUnreachableAddWithoutPersistingAndEmitsPureV4HubPayload() throws Exception {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        FakeHost host = new FakeHost(profiles, 1);
        DeviceConnectionController controller = new DeviceConnectionController(
            profiles,
            host,
            endpoint -> GatewayReachabilityProbe.Result.accessFailure(
                GatewayReachabilityProbe.ERROR_UNREACHABLE, 0, "Connection refused", false
            ),
            Executors.newCachedThreadPool()
        );
        try {
            assertTrue(controller.addDeviceAddress("https://gate.example", "", true, false)
                .contains("\"error\":\"missing_server_device_id\""));
            String addReply = controller.addDeviceAddress("http://192.168.1.88:9082", "Garage PC", true, false);
            assertTrue(addReply.contains("\"pending\":true"));
            assertTrue(addReply.contains("\"device\":null"));
            assertTrue(addReply.contains("\"endpoint\":null"));
            assertTrue(host.resultLatch.await(2, TimeUnit.SECONDS));

            assertEquals(0, profiles.deviceCount());
            assertEquals(0, host.activations.size());
            assertEquals(0, host.provisionalActivations.size());
            assertEquals(1, host.dispatchedDetails.size());
            String detail = host.dispatchedDetails.get(0);
            assertTrue(detail.contains("\"action\":\"add\""));
            assertTrue(detail.contains("\"ok\":false"));
            assertTrue(detail.contains("\"reachable\":false"));
            assertTrue(detail.contains("\"error\":\"device_offline\""));
            assertTrue(detail.contains("\"device\":null"));
            assertTrue(detail.contains("\"endpoint\":null"));

            String payload = LocalHubPage.buildShowHubPayload(
                profiles,
                "connections",
                false,
                new LocalHubPage.Notice(
                    "",
                    "",
                    "http://192.168.1.88:9082",
                    "device_offline",
                    "Offline",
                    false,
                    true
                ),
                "0.136.0",
                "Conflua Android from Pixel",
                null
            );
            assertTrue(payload.contains("\"view\":\"connections\""));
            assertTrue(payload.contains("\"canReturn\":false"));
            assertTrue(payload.contains("\"notice\":{"));
            assertTrue(payload.contains("\"devices\":["));
            assertTrue(payload.contains("\"activeDeviceId\":"));
            assertTrue(payload.contains("\"activeEndpointId\":"));
            assertTrue(payload.contains("\"defaultDeviceLabel\":\"Conflua Android from Pixel\""));
            assertFalse(payload.contains("\"gateways\""));
            assertFalse(payload.contains("\"activeGatewayId\""));
            assertFalse(payload.contains("\"defaultGatewayOrigin\""));
        } finally {
            controller.shutdown();
        }
    }

    @Test
    public void addDevicePermissionDeniedDoesNotPersist() throws Exception {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        FakeHost host = new FakeHost(profiles, 1);
        host.permissionNeeded = true;
        DeviceConnectionController controller = new DeviceConnectionController(
            profiles,
            host,
            endpoint -> {
                throw new AssertionError("Should not probe when permission denied");
            },
            Executors.newCachedThreadPool()
        );
        try {
            String reply = controller.addDeviceAddress("http://192.168.1.88:9082", "LAN PC", true, true);
            assertTrue(reply.contains("\"pending\":true"));
            assertEquals(1, host.permissionRequests);
            assertTrue(controller.onLocalNetworkPermissionResult(false));
            assertTrue(host.resultLatch.await(2, TimeUnit.SECONDS));

            assertEquals(0, profiles.deviceCount());
            assertEquals(1, host.dispatchedDetails.size());
            String detail = host.dispatchedDetails.get(0);
            assertTrue(detail.contains("\"action\":\"add\""));
            assertTrue(detail.contains("\"ok\":false"));
            assertTrue(detail.contains("\"reachable\":false"));
            assertTrue(detail.contains("\"error\":\"local_network_permission_denied\""));
            assertTrue(detail.contains("\"device\":null"));
            assertTrue(detail.contains("\"endpoint\":null"));
        } finally {
            controller.shutdown();
        }
    }

    @Test
    public void reachableUnpairedAddUsesProvisionalActivationWithoutPersistingAndPreservesExplicitLabel()
        throws Exception {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        FakeHost host = new FakeHost(profiles, 1);
        DeviceConnectionController controller = new DeviceConnectionController(
            profiles,
            host,
            endpoint -> new GatewayReachabilityProbe.Result(
                true, null, 200, null, "desk_99", "Remote Host", "unpaired", true, true
            ),
            Executors.newCachedThreadPool()
        );
        try {
            controller.addDeviceAddress("http://192.168.1.88:9082", "My Custom Desk", true, true);
            assertTrue(host.resultLatch.await(2, TimeUnit.SECONDS));

            assertEquals(0, profiles.deviceCount());
            assertEquals(0, host.activations.size());
            assertEquals(1, host.provisionalActivations.size());
            DeviceConnectionController.ProvisionalEndpoint provisional = host.provisionalActivations.get(0);
            assertEquals("lan", provisional.mode);
            assertEquals("http://192.168.1.88:9082", provisional.origin);
            assertEquals("desk_99", provisional.serverDeviceId);
            assertEquals("My Custom Desk", provisional.label);
            assertTrue(provisional.explicitLabel);
            assertEquals("http://192.168.1.88:9082", provisional.entryUrl());
            assertTrue(provisional.matches("lan", "http://192.168.1.88:9082", "desk_99"));

            // Simulates ShellActions.syncDeviceEndpointState persisting upon "authorized".
            ServerProfiles.DeviceSelection saved = profiles.addOrMergeDeviceEndpoint(
                provisional.mode,
                provisional.origin,
                provisional.serverDeviceId,
                provisional.label,
                provisional.explicitLabel,
                true
            );
            profiles.syncEndpointState(
                provisional.mode,
                provisional.origin,
                provisional.serverDeviceId,
                provisional.label,
                "authorized"
            );
            assertNotNull(saved);
            assertEquals(1, profiles.deviceCount());
            assertEquals("My Custom Desk", profiles.activeLabel());
            assertTrue(profiles.activeDevice().labelCustomized);
            assertEquals("authorized", profiles.activeEndpoint().authState);
        } finally {
            controller.shutdown();
        }
    }

    @Test
    public void sameOriginGateProvisionalAddDispatchesSameOriginWithoutPersisting() throws Exception {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        profiles.addOrMergeDeviceEndpoint(
            "gate", "https://conflua.preflite.cn", "pc-1", "First PC", true, true
        );
        FakeHost host = new FakeHost(profiles, 1);
        DeviceConnectionController controller = new DeviceConnectionController(
            profiles,
            host,
            endpoint -> new GatewayReachabilityProbe.Result(
                true, null, 200, null, "pc-2", "Remote PC 2", "unpaired", true, true
            ),
            Executors.newCachedThreadPool()
        );
        try {
            controller.addDeviceAddress(
                "https://conflua.preflite.cn/?device=pc-2", "Second PC", true, false
            );
            assertTrue(host.resultLatch.await(2, TimeUnit.SECONDS));

            assertEquals(1, profiles.deviceCount());
            assertEquals(0, host.activations.size());
            assertEquals(0, host.provisionalActivations.size());
            assertEquals(1, host.provisionalPendings.size());
            assertEquals("pc-2", host.provisionalPendings.get(0).serverDeviceId);
            assertEquals("Second PC", host.provisionalPendings.get(0).label);
            assertTrue(host.provisionalPendings.get(0).explicitLabel);

            assertEquals(1, host.dispatchedDetails.size());
            String detail = host.dispatchedDetails.get(0);
            assertTrue(detail.contains("\"action\":\"add\""));
            assertTrue(detail.contains("\"ok\":true"));
            assertTrue(detail.contains("\"reachable\":true"));
            assertTrue(detail.contains("\"sameOrigin\":true"));
            assertTrue(detail.contains("\"serverDeviceId\":\"pc-2\""));
        } finally {
            controller.shutdown();
        }
    }

    @Test
    public void reachableAlreadyAuthorizedEndpointUpdatesLabelAndActivatesDirectly() throws Exception {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        ServerProfiles.DeviceSelection existing = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.20:9082", "desk-01", "Old Desk", true, false
        );
        profiles.syncEndpointState("lan", existing.endpoint.origin, "desk-01", "Old Desk", "authorized");
        FakeHost host = new FakeHost(profiles, 1);
        DeviceConnectionController controller = new DeviceConnectionController(
            profiles,
            host,
            endpoint -> new GatewayReachabilityProbe.Result(
                true, null, 200, null, "desk-01", "Host Name", "unpaired", true, true
            ),
            Executors.newCachedThreadPool()
        );
        try {
            controller.addDeviceAddress("http://192.168.1.20:9082", "Renamed Desk", true, true);
            assertTrue(host.resultLatch.await(2, TimeUnit.SECONDS));

            assertEquals(1, profiles.deviceCount());
            assertEquals(0, host.provisionalActivations.size());
            assertEquals(1, host.activations.size());
            assertEquals("Renamed Desk", profiles.activeLabel());
            assertEquals("authorized", profiles.activeEndpoint().authState);
        } finally {
            controller.shutdown();
        }
    }

    @Test
    public void startupProbeFallsBackFromUnreachableLanToReachableGate() throws Exception {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        ServerProfiles.DeviceSelection lan = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.20:9082", "desk_01", "Desk", true, true
        );
        profiles.addOrMergeDeviceEndpoint(
            "gate", "https://gate.example", "desk_01", "", false, false
        );
        assertEquals("lan", profiles.activeEndpoint().mode);

        FakeHost host = new FakeHost(profiles, 1);
        host.networkReady = false;
        DeviceConnectionController controller = new DeviceConnectionController(
            profiles,
            host,
            endpoint -> "lan".equals(endpoint.mode)
                ? GatewayReachabilityProbe.Result.accessFailure(
                    GatewayReachabilityProbe.ERROR_TIMEOUT, 0, "LAN timeout", false
                )
                : new GatewayReachabilityProbe.Result(
                    true, null, 200, null, "desk_01", "Desk", "authorized", true, true
                ),
            Executors.newCachedThreadPool()
        );
        try {
            String reply = controller.connectDeviceForStartup(lan.device.id);
            assertTrue(reply.contains("\"pending\":true"));
            assertTrue(host.resultLatch.await(2, TimeUnit.SECONDS));

            assertEquals(0, host.startupFailures.size());
            assertEquals(1, host.activations.size());
            assertEquals("gate", host.activations.get(0).endpoint.mode);
            assertTrue(host.activations.get(0).originChanged);
            assertEquals("https://gate.example", profiles.activeOrigin());
        } finally {
            controller.shutdown();
        }
    }

    @Test
    public void startupProbeNotifiesFailureNoticeWhenAllChannelsOfflineOrTimeout() throws Exception {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        ServerProfiles.DeviceSelection lan = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.20:9082", "desk_01", "Desk PC", true, true
        );
        FakeHost host = new FakeHost(profiles, 1);
        host.networkReady = false;
        DeviceConnectionController controller = new DeviceConnectionController(
            profiles,
            host,
            endpoint -> GatewayReachabilityProbe.Result.accessFailure(
                GatewayReachabilityProbe.ERROR_TIMEOUT, 0, "Timed out", false
            ),
            Executors.newCachedThreadPool()
        );
        try {
            controller.connectDeviceForStartup(lan.device.id);
            assertTrue(host.resultLatch.await(2, TimeUnit.SECONDS));

            assertEquals(0, host.activations.size());
            assertEquals(1, host.startupFailures.size());
            StartupFailure failure = host.startupFailures.get(0);
            assertEquals(lan.device.id, failure.deviceId);
            assertEquals("Desk PC", failure.deviceLabel);
            assertEquals("http://192.168.1.20:9082", failure.origin);
            assertEquals(GatewayReachabilityProbe.ERROR_TIMEOUT, failure.errorCode);
            assertEquals("Timeout", failure.message);
            assertFalse(failure.permissionDenied);
        } finally {
            controller.shutdown();
        }
    }

    @Test
    public void startupProbeReportsPermissionDeniedWhenLanOnlyAndDenied() throws Exception {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        ServerProfiles.DeviceSelection lan = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.20:9082", "", "Lan Desk", true, true
        );
        FakeHost host = new FakeHost(profiles, 1);
        host.permissionNeeded = true;
        host.networkReady = false;
        DeviceConnectionController controller = new DeviceConnectionController(
            profiles,
            host,
            endpoint -> {
                throw new AssertionError("Should not probe when permission denied");
            },
            Executors.newCachedThreadPool()
        );
        try {
            controller.connectDeviceForStartup(lan.device.id);
            assertEquals(1, host.permissionRequests);
            assertTrue(controller.onLocalNetworkPermissionResult(false));
            assertTrue(host.resultLatch.await(2, TimeUnit.SECONDS));

            assertEquals(1, host.startupFailures.size());
            StartupFailure failure = host.startupFailures.get(0);
            assertEquals(lan.device.id, failure.deviceId);
            assertEquals("Lan Desk", failure.deviceLabel);
            assertEquals("http://192.168.1.20:9082", failure.origin);
            assertEquals(GatewayReachabilityProbe.ERROR_PERMISSION_DENIED, failure.errorCode);
            assertEquals("Local network permission required", failure.message);
            assertTrue(failure.permissionDenied);
        } finally {
            controller.shutdown();
        }
    }
}
