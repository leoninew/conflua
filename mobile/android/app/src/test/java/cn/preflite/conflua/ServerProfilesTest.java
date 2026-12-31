package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.stream.Collectors;
import org.junit.Test;

public class ServerProfilesTest {

    private static final class MemoryStore implements ServerProfiles.Store {
        final Map<String, String> data = new HashMap<>();
        int saveCount = 0;

        @Override
        public String getString(String key, String fallback) {
            return data.getOrDefault(key, fallback);
        }

        @Override
        public void save(Map<String, String> values, String... removals) {
            saveCount++;
            data.putAll(values);
            for (String removal : removals) {
                data.remove(removal);
            }
        }
    }

    @Test
    public void migratesLegacyLanGatewaysOncePreservesCustomHttpsBootstrapAndClearsAllLegacyKeys() {
        MemoryStore store = new MemoryStore();
        store.data.put("gate_origin", "https://legacy.example");
        store.data.put("hosts", "[{\"origin\":\"http://192.168.1.20:9082\"}]");
        store.data.put("active_host_id", "old-id");
        store.data.put(
            "gateways",
            "[{\"id\":\"custom-gate\",\"origin\":\"https://team.example:8443\",\"label\":\"Team Gate\",\"labelCustomized\":true},"
                + "{\"id\":\"lan-1\",\"origin\":\"http://192.168.1.20:9082\",\"label\":\"Desk\",\"labelCustomized\":true},"
                + "{\"id\":\"lan-stale\",\"origin\":\"http://10.12.34.56:9082\",\"label\":\"STALE-NAME\",\"labelCustomized\":false}]"
        );
        store.data.put("active_gateway_id", "custom-gate");

        ServerProfiles profiles = new ServerProfiles(store);
        assertEquals(2, profiles.deviceCount());
        assertNull(profiles.activeDeviceId());
        assertEquals("https://team.example:8443", profiles.bootstrapOrigin());
        assertEquals("https://team.example:8443", profiles.activeOrigin());
        assertEquals("https://team.example:8443/connections", profiles.activeEntryUrl());
        assertEquals("team.example:8443", profiles.activeLabel());

        List<DeviceRecords.DeviceRecord> migratedDevices = profiles.listDevices();
        assertEquals("Desk", migratedDevices.get(0).label);
        assertTrue(migratedDevices.get(0).labelCustomized);
        assertEquals("10.12.34.56:9082", migratedDevices.get(1).label);
        assertFalse(migratedDevices.get(1).labelCustomized);

        // Legacy keys must all be removed once migrated.
        assertNull(store.data.get("gateways"));
        assertNull(store.data.get("active_gateway_id"));
        assertNull(store.data.get("gate_origin"));
        assertNull(store.data.get("hosts"));
        assertNull(store.data.get("active_host_id"));

        ServerProfiles reloaded = new ServerProfiles(store);
        assertEquals(2, reloaded.deviceCount());
        assertNull(reloaded.activeDeviceId());
        assertEquals("https://team.example:8443/connections", reloaded.activeEntryUrl());
    }

    @Test
    public void preservesActiveLegacyLanGatewayDuringMigration() {
        MemoryStore store = new MemoryStore();
        String lan1Id = ServerProfiles.uuidOf("http://192.168.1.10:9082");
        String lan2Id = ServerProfiles.uuidOf("http://192.168.1.20:9082");
        store.data.put(
            "gateways",
            "[{\"id\":\"" + lan1Id + "\",\"origin\":\"http://192.168.1.10:9082\",\"label\":\"LAN 1\",\"labelCustomized\":true},"
                + "{\"id\":\"" + lan2Id + "\",\"origin\":\"http://192.168.1.20:9082\",\"label\":\"LAN 2\",\"labelCustomized\":true}]"
        );
        store.data.put("active_gateway_id", lan2Id);
        ServerProfiles profiles = new ServerProfiles(store);
        assertEquals(2, profiles.deviceCount());
        assertEquals("http://192.168.1.20:9082", profiles.activeOrigin());
        assertEquals("LAN 2", profiles.activeLabel());
    }

    @Test
    public void mergesEndpointsByIdentityAndBuildsPureV4ShellInfoJson() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);
        assertFalse(profiles.hasDevices());
        assertFalse(profiles.hasActiveEndpoint());
        assertEquals(GateUrlPolicy.DEFAULT_ORIGIN + "/connections", profiles.activeEntryUrl());
        DeviceRecords.DeviceSelection gate = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://gate.example", "desk_01", "My Desk", true, true
        );
        assertTrue(profiles.hasDevices());
        assertTrue(profiles.hasActiveEndpoint());
        assertEquals("https://gate.example/?device=desk_01", profiles.activeEntryUrl());
        DeviceRecords.DeviceSelection lan = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.20:9082", "", "", false, false
        );
        assertEquals(2, profiles.deviceCount());
        profiles.syncEndpointState("lan", lan.endpoint.origin, "desk_01", "Detected Desk", "authorized");
        assertEquals(1, profiles.deviceCount());
        DeviceRecords.DeviceRecord merged = profiles.getDevice(profiles.activeDeviceId());
        assertEquals(2, merged.endpoints.size());
        assertEquals("My Desk", merged.label);
        assertEquals(gate.endpoint.id, profiles.activeEndpointId());
        assertTrue(profiles.renameDevice(merged.id, "Renamed Desk"));

        ServerProfiles reloaded = new ServerProfiles(store);
        assertEquals("Renamed Desk", reloaded.activeLabel());
        String reloadedDeviceId = reloaded.activeDeviceId();
        assertEquals("authorized", reloaded.getDevice(reloadedDeviceId).endpoint(lan.endpoint.id).authState);
        assertEquals("cannot_remove_active", reloaded.removeDeviceEndpoint(reloadedDeviceId, gate.endpoint.id));
        assertNull(reloaded.removeDeviceEndpoint(reloadedDeviceId, lan.endpoint.id));
        assertEquals(1, reloaded.getDevice(reloadedDeviceId).endpoints.size());
        assertEquals("cannot_remove_active", reloaded.removeDevice(reloadedDeviceId));

        String json = reloaded.buildShellInfoJson("0.136.0", DeviceLabelResolver.formatDeviceLabel("Leon 的手机"));
        assertTrue(json.contains("\"apiVersion\":6"));
        assertTrue(json.contains("\"platform\":\"android\""));
        assertTrue(json.contains("\"deviceLabel\":\"Conflua Android from Leon 的手机\""));
        assertTrue(json.contains("\"defaultBootstrapOrigin\":\"https://conflua.preflite.cn\""));
        assertTrue(json.contains("\"activeDeviceId\":"));
        assertTrue(json.contains("\"activeEndpointId\":"));
        assertTrue(json.contains("\"devices\":[{"));
        assertTrue(json.contains("\"serverDeviceId\":\"desk_01\""));
        assertTrue(json.contains("\"deviceCount\":1"));
        assertTrue(json.contains("\"canScanQr\":false"));
        assertTrue(json.contains("\"clientPreferences\":"));
        // Zero legacy V3 gateway fields must be emitted in pure V4 JSON.
        assertFalse(json.contains("\"defaultGatewayOrigin\""));
        assertFalse(json.contains("\"activeGateway\""));
        assertFalse(json.contains("\"gateways\""));
        assertFalse(json.contains("\"gatewayCount\""));
    }

    @Test
    public void syncsClientPreferencesAcrossReloads() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);

        assertFalse(profiles.clientPrefsSynced());
        assertEquals("system", profiles.theme());
        assertEquals("system", profiles.language());
        assertFalse(profiles.autoReadAloud());
        assertEquals("", profiles.clientDeviceLabel());

        assertTrue(
            profiles.syncClientPreferences(
                "light",
                "en-US",
                "en-US",
                true,
                "  Pixel\u0007 9 Pro  "
            )
        );
        assertTrue(profiles.clientPrefsSynced());
        assertEquals("light", profiles.theme());
        assertEquals("en", profiles.language());
        assertEquals("en", profiles.locale());
        assertTrue(profiles.autoReadAloud());
        assertEquals("Pixel 9 Pro", profiles.clientDeviceLabel());
        assertFalse(profiles.syncClientPreferences("light", "en", "en", true, "Pixel 9 Pro"));

        String json = profiles.buildShellInfoJson("0.136.0", "Conflua Android");
        assertTrue(json.contains("\"clientPreferences\":{"));
        assertTrue(json.contains("\"synced\":true"));
        assertTrue(json.contains("\"theme\":\"light\""));
        assertTrue(json.contains("\"language\":\"en\""));
        assertTrue(json.contains("\"autoReadAloud\":true"));
        assertTrue(json.contains("\"deviceLabel\":\"Pixel 9 Pro\""));
        assertTrue(json.contains("\"devices\":[]"));

        ServerProfiles reloaded = new ServerProfiles(store);
        assertTrue(reloaded.clientPrefsSynced());
        assertEquals("light", reloaded.theme());
        assertEquals("en", reloaded.language());
        assertEquals("en", reloaded.locale());
        assertTrue(reloaded.autoReadAloud());
        assertEquals("Pixel 9 Pro", reloaded.clientDeviceLabel());

        assertEquals(64, ServerProfiles.sanitizeClientDeviceLabel("A".repeat(80)).length());
        assertEquals("system", ServerProfiles.normalizeLanguage("fr-FR"));

        String eventJson = reloaded.buildClientPreferencesEventJson();
        Map<String, Object> parsedEvent = SimpleJson.parseObject(eventJson);
        assertNotNull(parsedEvent);
        assertEquals("light", parsedEvent.get("theme"));
        assertEquals("en", parsedEvent.get("language"));
        assertEquals("en", parsedEvent.get("locale"));
        assertEquals(Boolean.TRUE, parsedEvent.get("autoReadAloud"));
        assertEquals("Pixel 9 Pro", parsedEvent.get("deviceLabel"));

        assertEquals("en", ServerProfiles.resolveLocaleForLanguage("en", null));
        assertEquals("zh-CN", ServerProfiles.resolveLocaleForLanguage("zh-CN", ""));
        assertEquals("en", ServerProfiles.resolveLocaleForLanguage("system", "en-US"));
    }

    @Test
    public void findsDeviceByIdOrServerDeviceIdWithActiveFallback() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);
        DeviceRecords.DeviceSelection dev1 = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://conflua.preflite.cn", "office-01", "Office PC", true, true
        );
        DeviceRecords.DeviceSelection dev2 = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://conflua.preflite.cn", "home-02", "Home PC", true, false
        );

        assertEquals(dev2.device.id, profiles.findDeviceByIdOrServerDeviceId(dev2.device.id).id);
        assertEquals(dev2.device.id, profiles.findDeviceByIdOrServerDeviceId("home-02").id);
        assertEquals(dev1.device.id, profiles.findDeviceByIdOrServerDeviceId("unknown-id").id);
        assertEquals(dev1.device.id, profiles.findDeviceByIdOrServerDeviceId("").id);
        assertEquals(dev1.device.id, profiles.findDeviceByIdOrServerDeviceId(null).id);
    }

    @Test
    public void keepsMultipleGateDevicesDistinctAndMergesOfflineLanWithoutDuplicates() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);

        DeviceRecords.DeviceSelection pc1 = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://conflua.preflite.cn", "office-pc-01", "", false, true
        );
        DeviceRecords.DeviceSelection pc2 = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://conflua.preflite.cn", "home-pc-02", "Home PC", true, false
        );
        assertNotNull(pc1);
        assertNotNull(pc2);
        assertEquals(2, profiles.deviceCount());
        assertEquals("office-pc-01", pc1.device.label);
        assertEquals("Home PC", pc2.device.label);
        assertFalse(pc1.endpoint.id.equals(pc2.endpoint.id));

        DeviceRecords.DeviceSelection unrelatedLan = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.99:9082", "", "Unrelated LAN", true, false
        );
        DeviceRecords.DeviceSelection officeLan = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.20:9082", "", "Saved LAN", true, false
        );
        assertEquals(4, profiles.deviceCount());

        // Re-adding the same LAN URL with resolved serverDeviceId must merge and remove the unmerged LAN device.
        DeviceRecords.DeviceSelection merged = profiles.addOrMergeDeviceEndpoint(
            "lan", officeLan.endpoint.origin, "office-pc-01", "", false, false
        );
        assertNotNull(merged);
        assertEquals(3, profiles.deviceCount());
        assertEquals(2, merged.device.endpoints.size());
        assertEquals("Saved LAN", merged.device.label);
        assertNotNull(profiles.findDeviceByEndpointId(officeLan.endpoint.id));
        assertNotNull(profiles.findDeviceByEndpointId(unrelatedLan.endpoint.id));
        assertEquals(1, profiles.findDeviceByEndpointId(unrelatedLan.endpoint.id).endpoints.size());

        // Preserves endpoint order and updates across reload.
        List<String> expectedIds = profiles.listDevices().stream().map(d -> d.id).collect(Collectors.toList());
        ServerProfiles reloaded = new ServerProfiles(store);
        assertEquals(expectedIds, reloaded.listDevices().stream().map(d -> d.id).collect(Collectors.toList()));
    }

    @Test
    public void preservesPersistedAuthStateAcrossUnauthenticatedProbes() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);

        DeviceRecords.DeviceSelection gate = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://conflua.preflite.cn", "desk-01", "Desk", true, true
        );
        profiles.syncEndpointState("gate", gate.endpoint.origin, "desk-01", "", "authorized");
        DeviceRecords.DeviceSelection lan = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.20:9082", "desk-01", "", false, false
        );
        assertNotNull(lan);

        profiles.syncEndpointState("gate", gate.endpoint.origin, "desk-01", "", null);
        DeviceRecords.DeviceRecord merged = profiles.getDevice(gate.device.id);
        DeviceRecords.EndpointRecord gateEp = merged.endpoint(gate.endpoint.id);
        DeviceRecords.EndpointRecord lanEp = merged.endpoint(lan.endpoint.id);
        assertEquals("authorized", gateEp.authState);
        assertEquals("unknown", lanEp.authState);

        Map<String, GatewayReachabilityProbe.Result> probeResults = new HashMap<>();
        probeResults.put(
            lanEp.id,
            new GatewayReachabilityProbe.Result(true, null, 200, null, "desk-01", "Desk", "unpaired", true, true)
        );
        probeResults.put(
            gateEp.id,
            new GatewayReachabilityProbe.Result(true, null, 200, null, "desk-01", "", "unpaired", true, true)
        );
        DeviceRecords.EndpointRecord chosen = DeviceConnectionController.chooseEndpoint(
            Arrays.asList(lanEp, gateEp), probeResults
        );
        assertNotNull(chosen);
        assertEquals(gateEp.id, chosen.id);

        profiles.syncEndpointState("lan", lan.endpoint.origin, "desk-01", "Desk", "authorized");
        DeviceRecords.DeviceRecord bothAuth = profiles.getDevice(gate.device.id);
        DeviceRecords.EndpointRecord chosenBoth = DeviceConnectionController.chooseEndpoint(
            Arrays.asList(bothAuth.endpoint(gateEp.id), bothAuth.endpoint(lanEp.id)),
            probeResults
        );
        assertNotNull(chosenBoth);
        assertEquals(lanEp.id, chosenBoth.id);
    }

    @Test
    public void respectsExplicitEmptyActiveDeviceOnReloadWhenDevicesExist() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);
        profiles.addOrMergeDeviceEndpoint("lan", "http://192.168.1.20:9082", "", "Desk", true, false);
        assertNull(profiles.activeDeviceId());

        ServerProfiles reloaded = new ServerProfiles(store);
        assertEquals(1, reloaded.deviceCount());
        assertNull(reloaded.activeDeviceId());
        assertEquals(GateUrlPolicy.DEFAULT_ORIGIN + "/connections", reloaded.activeEntryUrl());
    }

    @Test
    public void syncEndpointStateIgnoresUnsavedNonAuthorizedAndPersistsOnlyOnAuthorized() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);

        assertNull(profiles.syncEndpointState(
            "lan", "http://192.168.1.50:9082", "pc-50", "Desk 50", "unpaired"
        ));
        assertNull(profiles.syncEndpointState(
            "lan", "http://192.168.1.50:9082", "pc-50", "Desk 50", "revoked"
        ));
        assertNull(profiles.syncEndpointState(
            "lan", "http://192.168.1.50:9082", "pc-50", "Desk 50", "unknown"
        ));
        assertNull(profiles.syncEndpointState(
            "gate", "https://gate.example", "pc-50", "Desk 50", null
        ));
        assertEquals(0, profiles.deviceCount());

        DeviceRecords.DeviceSelection persisted = profiles.syncEndpointState(
            "lan", "http://192.168.1.50:9082", "pc-50", "Desk 50", "authorized"
        );
        assertNotNull(persisted);
        assertEquals(1, profiles.deviceCount());
        assertEquals("Desk 50", persisted.device.label);
        assertEquals("authorized", persisted.endpoint.authState);

        // Once saved, status updates such as revoked still sync cleanly.
        DeviceRecords.DeviceSelection revoked = profiles.syncEndpointState(
            "lan", "http://192.168.1.50:9082", "pc-50", "Desk 50", "revoked"
        );
        assertNotNull(revoked);
        assertEquals("revoked", revoked.endpoint.authState);

        ServerProfiles reloaded = new ServerProfiles(store);
        assertEquals(1, reloaded.deviceCount());
        assertEquals("revoked", reloaded.listDevices().get(0).endpoints.get(0).authState);
        assertEquals(
            ServerProfiles.uuidOf("http://192.168.1.50:9082"),
            ServerProfiles.webViewProfileForOrigin("http://192.168.1.50:9082")
        );
    }

    @Test
    public void defaultsBackgroundKeepAliveToFalseAndPersistsIndependentOfClientPrefsSync() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);

        assertFalse(profiles.backgroundKeepAlive());
        assertTrue(profiles.buildShellInfoJson("1.0", "Android").contains("\"backgroundKeepAlive\":false"));
        assertTrue(profiles.buildClientPreferencesEventJson().contains("\"backgroundKeepAlive\":false"));

        assertTrue(profiles.setBackgroundKeepAlive(true));
        assertFalse(profiles.setBackgroundKeepAlive(true));
        assertTrue(profiles.backgroundKeepAlive());

        // WebView syncClientPreferences must preserve backgroundKeepAlive.
        assertTrue(profiles.syncClientPreferences("dark", "zh-CN", "zh-CN", false, "Phone"));
        assertTrue(profiles.backgroundKeepAlive());

        ServerProfiles reloaded = new ServerProfiles(store);
        assertTrue(reloaded.backgroundKeepAlive());
        assertTrue(reloaded.buildShellInfoJson("1.0", "Android").contains("\"backgroundKeepAlive\":true"));

        // Simulate out-of-band update by ConnectionKeepAliveService stop action.
        store.data.put("background_keep_alive", "false");
        assertTrue(reloaded.reloadBackgroundKeepAliveFromStore());
        assertFalse(reloaded.backgroundKeepAlive());
    }

    @Test
    public void mergesSameIpv4Slash24LanEndpointsWhilePreservingOtherSubnets() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);

        DeviceRecords.DeviceSelection lanA = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.10:9082", "pc-multi", "Office PC", true, true
        );
        profiles.syncEndpointState("lan", lanA.endpoint.origin, "pc-multi", "Office PC", "authorized");

        // Different subnets and non-IPv4 hosts coexist on the same device.
        DeviceRecords.DeviceSelection lanB = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.2.10:9082", "pc-multi", "", false, false
        );
        DeviceRecords.DeviceSelection lanC = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://10.0.0.10:9082", "pc-multi", "", false, false
        );
        DeviceRecords.DeviceSelection lanLocal = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://studio.local:9082", "pc-multi", "", false, false
        );
        assertEquals(1, profiles.deviceCount());
        assertEquals(4, profiles.getDevice(lanA.device.id).endpoints.size());

        // Same first 3 octets (192.168.1.*) replaces .10 in-place and keeps active endpoint valid.
        DeviceRecords.DeviceSelection drifted = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.55:9082", "pc-multi", "", false, false
        );
        profiles.syncEndpointState("lan", drifted.endpoint.origin, "pc-multi", "Office PC", "authorized");

        DeviceRecords.DeviceRecord updated = profiles.getDevice(lanA.device.id);
        assertEquals(4, updated.endpoints.size());
        assertNull(updated.endpoint(lanA.endpoint.id));
        assertNotNull(updated.endpoint(drifted.endpoint.id));
        assertNotNull(updated.endpoint(lanB.endpoint.id));
        assertNotNull(updated.endpoint(lanC.endpoint.id));
        assertNotNull(updated.endpoint(lanLocal.endpoint.id));
        assertEquals(drifted.endpoint.id, profiles.activeEndpointId());
        assertEquals("http://192.168.1.55:9082", profiles.activeOrigin());

        // Different device on the same /24 stays separate.
        DeviceRecords.DeviceSelection otherDevice = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.88:9082", "pc-other", "Other PC", true, false
        );
        assertEquals(2, profiles.deviceCount());
        assertFalse(otherDevice.device.id.equals(updated.id));
    }

    @Test
    public void skipsRedundantPersistOnCleanReloadAndUnchangedSyncEndpointState() {
        MemoryStore store = new MemoryStore();
        ServerProfiles initial = new ServerProfiles(store);
        DeviceRecords.DeviceSelection lan = initial.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.30:9082", "pc-clean", "Clean PC", true, true
        );
        initial.syncEndpointState("lan", lan.endpoint.origin, "pc-clean", "Clean PC", "authorized");

        int savesBeforeReload = store.saveCount;
        ServerProfiles reloaded = new ServerProfiles(store);
        assertEquals(savesBeforeReload, store.saveCount);

        assertFalse(reloaded.syncEndpointStateIfChanged(
            "lan", lan.endpoint.origin, "pc-clean", "Clean PC", null
        ));
        assertEquals(savesBeforeReload, store.saveCount);

        assertTrue(reloaded.syncEndpointStateIfChanged(
            "lan", lan.endpoint.origin, "pc-clean", "Clean PC", "revoked"
        ));
        assertEquals(savesBeforeReload + 1, store.saveCount);
    }
}
