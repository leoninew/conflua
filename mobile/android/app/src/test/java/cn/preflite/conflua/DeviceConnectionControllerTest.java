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
        boolean permissionNeeded = false;
        int permissionRequests = 0;
        final List<DeviceRecords.DeviceSelection> activations = new CopyOnWriteArrayList<>();
        final List<DeviceConnectionController.ProvisionalEndpoint> provisionalActivations =
            new CopyOnWriteArrayList<>();
        final List<String> dispatchedDetails = new CopyOnWriteArrayList<>();
        final List<String> projectSwitchResults = new CopyOnWriteArrayList<>();
        final List<StartupFailure> startupFailures = new CopyOnWriteArrayList<>();
        int offlinePanelPendingCalls = 0;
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
        public void setOfflinePanelPending(String deviceId) {
            offlinePanelPendingCalls++;
        }

        @Override
        public void applyActivation(DeviceRecords.DeviceSelection selection) {
            activations.add(selection);
            resultLatch.countDown();
        }

        @Override
        public void applyProvisionalActivation(DeviceConnectionController.ProvisionalEndpoint provisional) {
            provisionalActivations.add(provisional);
            resultLatch.countDown();
        }

        @Override
        public void dispatchActionResult(String detailJson) {
            dispatchedDetails.add(detailJson);
            resultLatch.countDown();
        }

        @Override
        public void dispatchProjectSwitchResult(String detailJson) {
            projectSwitchResults.add(detailJson);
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
        DeviceRecords.EndpointRecord lan = new DeviceRecords.EndpointRecord(
            "lan-id", "lan", "http://192.168.1.20:9082", "desk_01", 1, "unknown"
        );
        DeviceRecords.EndpointRecord gate = new DeviceRecords.EndpointRecord(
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
        DeviceRecords.DeviceSelection dev1 = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.10:9082", "pc-1", "PC 1", true, false
        );
        DeviceRecords.DeviceSelection dev2 = profiles.addOrMergeDeviceEndpoint(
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
            controller.connectDevice(dev1.device.id, null);
            assertTrue(slowStarted.await(2, TimeUnit.SECONDS));
            controller.connectDevice(dev2.device.id, null);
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
        DeviceRecords.DeviceSelection gate = profiles.addOrMergeDeviceEndpoint(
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
            String pending = controller.connectDevice(gate.device.id, null);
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
            assertTrue(controller.addDeviceAddress("https://gate.example", "", true)
                .contains("\"error\":\"missing_server_device_id\""));
            String addReply = controller.addDeviceAddress("http://192.168.1.88:9082", "Garage PC", true);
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
                null,
                Collections.emptyMap()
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
            String reply = controller.addDeviceAddress("http://192.168.1.88:9082", "LAN PC", true);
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
            controller.addDeviceAddress("http://192.168.1.88:9082", "My Custom Desk", true);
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
            DeviceRecords.DeviceSelection saved = profiles.addOrMergeDeviceEndpoint(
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
    public void sameOriginGateProvisionalAddUsesProvisionalActivationWithoutPersisting() throws Exception {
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
                "https://conflua.preflite.cn/?device=pc-2", "Second PC", true
            );
            assertTrue(host.resultLatch.await(2, TimeUnit.SECONDS));

            assertEquals(1, profiles.deviceCount());
            assertEquals(0, host.activations.size());
            assertEquals(0, host.dispatchedDetails.size());
            assertEquals(1, host.provisionalActivations.size());
            assertEquals("pc-2", host.provisionalActivations.get(0).serverDeviceId);
            assertEquals("Second PC", host.provisionalActivations.get(0).label);
            assertTrue(host.provisionalActivations.get(0).explicitLabel);
            assertEquals("https://conflua.preflite.cn/?device=pc-2", host.provisionalActivations.get(0).entryUrl());
        } finally {
            controller.shutdown();
        }
    }

    @Test
    public void reachableAlreadyAuthorizedEndpointUpdatesLabelAndActivatesDirectly() throws Exception {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        DeviceRecords.DeviceSelection existing = profiles.addOrMergeDeviceEndpoint(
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
            controller.addDeviceAddress("http://192.168.1.20:9082", "Renamed Desk", true);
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
        DeviceRecords.DeviceSelection lan = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.20:9082", "desk_01", "Desk", true, true
        );
        profiles.addOrMergeDeviceEndpoint(
            "gate", "https://gate.example", "desk_01", "", false, false
        );
        assertEquals("lan", profiles.activeEndpoint().mode);

        FakeHost host = new FakeHost(profiles, 1);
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
        DeviceRecords.DeviceSelection lan = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.20:9082", "desk_01", "Desk PC", true, true
        );
        FakeHost host = new FakeHost(profiles, 1);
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
        DeviceRecords.DeviceSelection lan = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.20:9082", "", "Lan Desk", true, true
        );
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

    @Test
    public void connectDeviceProjectSelectsSmartRouteWithSafeTargetPathWithoutLocalHub() throws Exception {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        DeviceRecords.DeviceSelection current = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://conflua.preflite.cn", "pc-01", "Office PC", true, true
        );
        DeviceRecords.DeviceSelection targetGate = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://conflua.preflite.cn", "pc-02", "Home PC", true, false
        );
        DeviceRecords.DeviceSelection targetLan = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.30:9082", "pc-02", "", false, false
        );
        profiles.syncEndpointState("gate", targetGate.endpoint.origin, "pc-02", "Home PC", "authorized");
        profiles.syncEndpointState("lan", targetLan.endpoint.origin, "pc-02", "Home PC", "authorized");

        FakeHost host = new FakeHost(profiles, 1);
        DeviceConnectionController controller = new DeviceConnectionController(
            profiles,
            host,
            endpoint -> new GatewayReachabilityProbe.Result(
                true, null, 200, null, "pc-02", "Home PC", "authorized", true, true
            ),
            Executors.newCachedThreadPool()
        );
        try {
            assertTrue(controller.connectDeviceProject("missing-id", "room_01", "github.com/a/b")
                .contains("\"error\":\"not_found\""));
            assertTrue(controller.connectDeviceProject(targetGate.device.id, "../bad", "github.com/a/b")
                .contains("\"error\":\"invalid_room_id\""));
            assertTrue(controller.connectDeviceProject(targetGate.device.id, "room_01", "")
                .contains("\"error\":\"invalid_repository_key\""));
            assertTrue(controller.connectDeviceProject(targetGate.device.id, "room_01", "github.com/a/b\n")
                .contains("\"error\":\"invalid_repository_key\""));

            String pending = controller.connectDeviceProject(
                targetGate.device.id, "0SROOM_02", "github.com/preflite/conflua"
            );
            Map<String, Object> pendingMap = SimpleJson.parseObject(pending);
            assertNotNull(pendingMap);
            assertEquals(Boolean.TRUE, pendingMap.get("ok"));
            assertEquals(Boolean.TRUE, pendingMap.get("pending"));
            assertTrue(((String) pendingMap.get("requestId")).startsWith("device-"));

            assertTrue(host.resultLatch.await(2, TimeUnit.SECONDS));
            assertEquals(0, host.offlinePanelPendingCalls);
            assertEquals(0, host.dispatchedDetails.size());
            assertEquals(0, host.projectSwitchResults.size());
            assertEquals(1, host.activations.size());

            DeviceRecords.DeviceSelection selection = host.activations.get(0);
            assertEquals("lan", selection.endpoint.mode);
            assertTrue(selection.originChanged);
            assertEquals(
                "/room/0SROOM_02?repo=github.com%2Fpreflite%2Fconflua",
                selection.targetEntryPath
            );
            assertEquals(
                "http://192.168.1.30:9082/room/0SROOM_02?repo=github.com%2Fpreflite%2Fconflua",
                DeviceTargetRoutePolicy.buildEntryUrl(selection.endpoint, selection.targetEntryPath)
            );
            assertFalse(current.device.id.equals(profiles.activeDeviceId()));
        } finally {
            controller.shutdown();
        }
    }

    @Test
    public void connectDeviceProjectDispatchesFailureEventWithoutLeavingCurrentDeviceWhenOffline()
        throws Exception {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        DeviceRecords.DeviceSelection current = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://conflua.preflite.cn", "pc-01", "Office PC", true, true
        );
        DeviceRecords.DeviceSelection target = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://conflua.preflite.cn", "pc-02", "Home PC", true, false
        );
        profiles.addOrMergeDeviceEndpoint("lan", "http://192.168.1.30:9082", "pc-02", "", false, false);

        FakeHost host = new FakeHost(profiles, 1);
        DeviceConnectionController controller = new DeviceConnectionController(
            profiles,
            host,
            endpoint -> GatewayReachabilityProbe.Result.accessFailure(
                GatewayReachabilityProbe.ERROR_TIMEOUT, 0, "Timed out", false
            ),
            Executors.newCachedThreadPool()
        );
        try {
            String pending = controller.connectDeviceProject(
                target.device.id, "0SROOM_02", "github.com/preflite/conflua"
            );
            Map<String, Object> pendingMap = SimpleJson.parseObject(pending);
            assertNotNull(pendingMap);
            String requestId = (String) pendingMap.get("requestId");

            assertTrue(host.resultLatch.await(2, TimeUnit.SECONDS));
            assertEquals(0, host.activations.size());
            assertEquals(0, host.startupFailures.size());
            assertEquals(0, host.dispatchedDetails.size());
            assertEquals(0, host.offlinePanelPendingCalls);
            assertEquals(current.device.id, profiles.activeDeviceId());
            assertEquals(1, host.projectSwitchResults.size());

            Map<String, Object> detail = SimpleJson.parseObject(host.projectSwitchResults.get(0));
            assertNotNull(detail);
            assertEquals(requestId, detail.get("requestId"));
            assertEquals(Boolean.FALSE, detail.get("ok"));
            assertEquals(target.device.id, detail.get("deviceId"));
            assertEquals("device_offline", detail.get("error"));
            assertEquals("Device offline", detail.get("message"));
        } finally {
            controller.shutdown();
        }
    }

    @Test
    public void connectDeviceProjectFallsBackToGateSameOriginWhenLanOffline() throws Exception {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        profiles.addOrMergeDeviceEndpoint(
            "gate", "https://conflua.preflite.cn", "pc-01", "Office PC", true, true
        );
        DeviceRecords.DeviceSelection target = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://conflua.preflite.cn", "pc-02", "Home PC", true, false
        );
        profiles.addOrMergeDeviceEndpoint("lan", "http://192.168.1.30:9082", "pc-02", "", false, false);

        FakeHost host = new FakeHost(profiles, 1);
        DeviceConnectionController controller = new DeviceConnectionController(
            profiles,
            host,
            endpoint -> "lan".equals(endpoint.mode)
                ? GatewayReachabilityProbe.Result.accessFailure(
                    GatewayReachabilityProbe.ERROR_UNREACHABLE, 0, "Refused", false
                )
                : new GatewayReachabilityProbe.Result(
                    true, null, 200, null, "pc-02", "Home PC", "authorized", true, true
                ),
            Executors.newCachedThreadPool()
        );
        try {
            controller.connectDeviceProject(
                target.device.id, "room_home", "github.com/preflite/conflua"
            );
            assertTrue(host.resultLatch.await(2, TimeUnit.SECONDS));
            assertEquals(1, host.activations.size());
            DeviceRecords.DeviceSelection selection = host.activations.get(0);
            assertEquals("gate", selection.endpoint.mode);
            assertFalse(selection.originChanged);
            assertEquals(
                "https://conflua.preflite.cn/room/room_home?repo=github.com%2Fpreflite%2Fconflua&device=pc-02",
                DeviceTargetRoutePolicy.buildEntryUrl(selection.endpoint, selection.targetEntryPath)
            );
        } finally {
            controller.shutdown();
        }
    }

    @Test
    public void connectDeviceProjectPermissionDeniedDispatchesFailureEventOnLanOnlyDevice() throws Exception {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        DeviceRecords.DeviceSelection current = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://conflua.preflite.cn", "pc-01", "Office PC", true, true
        );
        DeviceRecords.DeviceSelection lanOnly = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.40:9082", "", "Studio LAN", true, false
        );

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
            String pending = controller.connectDeviceProject(
                lanOnly.device.id, "room_lan", "github.com/preflite/conflua"
            );
            assertTrue(pending.contains("\"pending\":true"));
            assertEquals(1, host.permissionRequests);
            assertTrue(controller.onLocalNetworkPermissionResult(false));
            assertTrue(host.resultLatch.await(2, TimeUnit.SECONDS));

            assertEquals(0, host.activations.size());
            assertEquals(0, host.startupFailures.size());
            assertEquals(0, host.dispatchedDetails.size());
            assertEquals(0, host.offlinePanelPendingCalls);
            assertEquals(current.device.id, profiles.activeDeviceId());
            assertEquals(1, host.projectSwitchResults.size());

            Map<String, Object> detail = SimpleJson.parseObject(host.projectSwitchResults.get(0));
            assertNotNull(detail);
            assertEquals(Boolean.FALSE, detail.get("ok"));
            assertEquals(lanOnly.device.id, detail.get("deviceId"));
            assertEquals(GatewayReachabilityProbe.ERROR_PERMISSION_DENIED, detail.get("error"));
            assertEquals("Local network permission required", detail.get("message"));
        } finally {
            controller.shutdown();
        }
    }

    @Test
    public void happyEyeballsSelectsFastAuthorizedLanWithoutWaitingForHungGate() throws Exception {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        DeviceRecords.DeviceSelection lan = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.20:9082", "desk_fast_lan", "Desk", true, false
        );
        DeviceRecords.DeviceSelection gate = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://gate.example", "desk_fast_lan", "", false, true
        );
        profiles.syncEndpointState("lan", lan.endpoint.origin, "desk_fast_lan", "Desk", "authorized");
        profiles.syncEndpointState("gate", gate.endpoint.origin, "desk_fast_lan", "Desk", "authorized");

        FakeHost host = new FakeHost(profiles, 1);
        CountDownLatch releaseGate = new CountDownLatch(1);
        DeviceConnectionController controller = new DeviceConnectionController(
            profiles,
            host,
            endpoint -> {
                if ("gate".equals(endpoint.mode)) {
                    try {
                        releaseGate.await(5, TimeUnit.SECONDS);
                    } catch (InterruptedException ignored) {
                        Thread.currentThread().interrupt();
                    }
                }
                return new GatewayReachabilityProbe.Result(
                    true, null, 200, null, "desk_fast_lan", "Desk", "authorized", true, true
                );
            },
            Executors.newCachedThreadPool()
        );
        try {
            long started = System.nanoTime();
            controller.connectDeviceForStartup(lan.device.id);
            assertTrue(host.resultLatch.await(1, TimeUnit.SECONDS));
            long elapsedMs = TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - started);

            assertEquals(1, host.activations.size());
            assertEquals("lan", host.activations.get(0).endpoint.mode);
            assertTrue("Expected immediate LAN short-circuit, took " + elapsedMs + "ms", elapsedMs < 800L);
        } finally {
            releaseGate.countDown();
            controller.shutdown();
        }
    }

    @Test
    public void happyEyeballsSelectsAuthorizedGateAfterLanGraceWithoutWaitingForHungLan()
        throws Exception {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        DeviceRecords.DeviceSelection lan = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.21:9082", "desk_slow_lan", "Desk", true, true
        );
        DeviceRecords.DeviceSelection gate = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://gate.example", "desk_slow_lan", "", false, false
        );
        profiles.syncEndpointState("lan", lan.endpoint.origin, "desk_slow_lan", "Desk", "authorized");
        profiles.syncEndpointState("gate", gate.endpoint.origin, "desk_slow_lan", "Desk", "authorized");

        FakeHost host = new FakeHost(profiles, 1);
        CountDownLatch releaseLan = new CountDownLatch(1);
        DeviceConnectionController controller = new DeviceConnectionController(
            profiles,
            host,
            endpoint -> {
                if ("lan".equals(endpoint.mode)) {
                    try {
                        releaseLan.await(5, TimeUnit.SECONDS);
                    } catch (InterruptedException ignored) {
                        Thread.currentThread().interrupt();
                    }
                    return GatewayReachabilityProbe.Result.accessFailure(
                        GatewayReachabilityProbe.ERROR_TIMEOUT, 0, "LAN hung", false
                    );
                }
                return new GatewayReachabilityProbe.Result(
                    true, null, 200, null, "desk_slow_lan", "Desk", "authorized", true, true
                );
            },
            Executors.newCachedThreadPool(),
            120L
        );
        try {
            long started = System.nanoTime();
            controller.connectDeviceForStartup(lan.device.id);
            assertTrue(host.resultLatch.await(1, TimeUnit.SECONDS));
            long elapsedMs = TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - started);

            assertEquals(1, host.activations.size());
            assertEquals("gate", host.activations.get(0).endpoint.mode);
            assertTrue("Expected Gate after short grace, took " + elapsedMs + "ms", elapsedMs < 900L);
        } finally {
            releaseLan.countDown();
            controller.shutdown();
        }
    }

    @Test
    public void happyEyeballsPrefersAuthorizedLanFinishingWithinGateGraceWindow() throws Exception {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        DeviceRecords.DeviceSelection lan = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.22:9082", "desk_grace_lan", "Desk", true, false
        );
        DeviceRecords.DeviceSelection gate = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://gate.example", "desk_grace_lan", "", false, true
        );
        profiles.syncEndpointState("lan", lan.endpoint.origin, "desk_grace_lan", "Desk", "authorized");
        profiles.syncEndpointState("gate", gate.endpoint.origin, "desk_grace_lan", "Desk", "authorized");

        FakeHost host = new FakeHost(profiles, 1);
        DeviceConnectionController controller = new DeviceConnectionController(
            profiles,
            host,
            endpoint -> {
                if ("lan".equals(endpoint.mode)) {
                    try {
                        Thread.sleep(60L);
                    } catch (InterruptedException ignored) {
                        Thread.currentThread().interrupt();
                    }
                }
                return new GatewayReachabilityProbe.Result(
                    true, null, 200, null, "desk_grace_lan", "Desk", "authorized", true, true
                );
            },
            Executors.newCachedThreadPool(),
            400L
        );
        try {
            controller.connectDeviceForStartup(lan.device.id);
            assertTrue(host.resultLatch.await(2, TimeUnit.SECONDS));

            assertEquals(1, host.activations.size());
            assertEquals("lan", host.activations.get(0).endpoint.mode);
        } finally {
            controller.shutdown();
        }
    }

    @Test
    public void aggregatesDeviceLiveStatusAcrossMultipleEndpoints() {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        DeviceRecords.DeviceSelection lan = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.30:9082", "pc-agg", "Desk", true, false
        );
        DeviceRecords.DeviceSelection gate = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://gate.example", "pc-agg", "", false, false
        );
        DeviceRecords.DeviceRecord device = profiles.getDevice(lan.device.id);
        assertNotNull(device);
        assertEquals(2, device.endpoints.size());

        assertEquals(
            "unknown",
            DeviceConnectionController.aggregateDeviceLiveStatus(device, Collections.emptyMap())
        );

        Map<String, String> onlineWins = new HashMap<>();
        onlineWins.put(lan.endpoint.id, "offline");
        onlineWins.put(gate.endpoint.id, "online");
        assertEquals(
            "online",
            DeviceConnectionController.aggregateDeviceLiveStatus(device, onlineWins)
        );

        Map<String, String> checkingWins = new HashMap<>();
        checkingWins.put(lan.endpoint.id, "offline");
        checkingWins.put(gate.endpoint.id, "checking");
        assertEquals(
            "checking",
            DeviceConnectionController.aggregateDeviceLiveStatus(device, checkingWins)
        );

        Map<String, String> partialOffline = Collections.singletonMap(lan.endpoint.id, "offline");
        assertEquals(
            "unknown",
            DeviceConnectionController.aggregateDeviceLiveStatus(device, partialOffline)
        );

        Map<String, String> allOffline = new HashMap<>();
        allOffline.put(lan.endpoint.id, "offline");
        allOffline.put(gate.endpoint.id, "offline");
        assertEquals(
            "offline",
            DeviceConnectionController.aggregateDeviceLiveStatus(device, allOffline)
        );

        String indexJson = profiles.buildDeviceProjectsIndexJson(
            Collections.singletonMap(device.id, "offline")
        );
        Map<String, Object> parsed = SimpleJson.parseObject(indexJson);
        assertNotNull(parsed);
        List<?> devices = (List<?>) parsed.get("devices");
        Map<?, ?> entry = (Map<?, ?>) devices.get(0);
        assertEquals("offline", entry.get("liveStatus"));
    }
}
