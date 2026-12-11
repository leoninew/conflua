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

    @Test
    public void seedsDefaultPublicGatewayAndClearsLegacyKeys() {
        MemoryStore store = new MemoryStore();
        store.data.put("gate_origin", "https://legacy.example");
        store.data.put("hosts", "[{\"origin\":\"http://192.168.1.20:9082\"}]");
        store.data.put("active_host_id", "old-id");

        ServerProfiles profiles = new ServerProfiles(store);

        assertEquals(1, profiles.count());
        assertEquals(GateUrlPolicy.DEFAULT_ORIGIN, profiles.activeOrigin());
        assertEquals("conflua.preflite.cn", profiles.activeLabel());
        assertNotNull(profiles.activeGateway());
        assertNull(store.data.get("gate_origin"));
        assertNull(store.data.get("hosts"));
        assertNull(store.data.get("active_host_id"));
    }

    @Test
    public void managesMultipleGatewaysSwitchAndRestoreDefault() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);
        String defaultId = profiles.activeGatewayId();

        // Add custom public gateway without switching immediately.
        ServerProfiles.ActivationResult addedPublic = profiles.addGateway(
            "https://gate.my-team.example:8443/",
            "Team Gate",
            false
        );
        assertNotNull(addedPublic);
        assertFalse(addedPublic.originChanged);
        assertEquals(GateUrlPolicy.DEFAULT_ORIGIN, profiles.activeOrigin());
        assertEquals(2, profiles.count());

        // Add LAN gateway and connect immediately.
        ServerProfiles.ActivationResult addedLan = profiles.addGateway(
            "http://192.168.1.20:9082/static/",
            "",
            true
        );
        assertNotNull(addedLan);
        assertTrue(addedLan.originChanged);
        assertEquals("http://192.168.1.20:9082", profiles.activeOrigin());
        assertEquals("192.168.1.20:9082", profiles.activeLabel());
        assertEquals(3, profiles.count());

        // Pairing links and instance IDs are rejected at gateway layer.
        assertNull(profiles.addGateway("https://conflua.preflite.cn/remote/pair?instance=work01", "", true));
        assertNull(profiles.addGateway("work01", "", true));
        assertNull(profiles.addGateway("http://example.com:9082", "", true));

        // Remove default gateway while LAN is active, then restore default gateway.
        assertNull(profiles.removeGateway(defaultId));
        assertEquals(2, profiles.count());

        ServerProfiles.ActivationResult restored = profiles.restoreDefaultGateway(true);
        assertTrue(restored.originChanged);
        assertEquals(GateUrlPolicy.DEFAULT_ORIGIN, profiles.activeOrigin());
        assertEquals(3, profiles.count());
    }

    @Test
    public void keepsHostPortDefaultForUnnamedLanGatewayAndSupportsRenameAndDeleteProtection() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);
        String defaultId = profiles.activeGatewayId();

        // Adding a LAN gateway without a custom name uses host:port as gateway label.
        ServerProfiles.ActivationResult lan = profiles.addGateway("http://192.168.1.20:9082", "", true);
        assertNotNull(lan);
        assertEquals("192.168.1.20:9082", profiles.activeLabel());
        assertFalse(lan.gateway.labelCustomized);

        // Manual rename marks label as customized and persists across reload.
        assertTrue(profiles.renameGateway(lan.gateway.id, "Studio LAN"));
        assertEquals("Studio LAN", profiles.activeLabel());
        ServerProfiles reloadedCustomized = new ServerProfiles(store);
        assertEquals("Studio LAN", reloadedCustomized.activeLabel());

        // Active gateway cannot be removed.
        assertEquals("cannot_remove_active", profiles.removeGateway(lan.gateway.id));
        assertEquals("not_found", profiles.removeGateway("missing-id"));

        // Switch back to default gateway, then remove LAN gateway.
        ServerProfiles.ActivationResult switched = profiles.selectGateway(defaultId);
        assertNotNull(switched);
        assertTrue(switched.originChanged);
        assertNull(profiles.removeGateway(lan.gateway.id));
        assertEquals(1, profiles.count());

        // Previously auto-filled uncustomized LAN gateway label self-heals back to host:port on load.
        MemoryStore staleStore = new MemoryStore();
        staleStore.data.put(
            "gateways",
            "[{\"id\":\"lan-1\",\"label\":\"WORK-DESK-01\",\"origin\":\"http://10.12.34.56:9082\",\"lastUsedAt\":1,\"labelCustomized\":false}]"
        );
        ServerProfiles healed = new ServerProfiles(staleStore);
        assertEquals("10.12.34.56:9082", healed.activeLabel());
    }

    @Test
    public void syncsAppearanceAndBuildsV3PureGatewayShellInfoJson() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);
        profiles.addGateway("http://192.168.1.20:9082", "Studio LAN", false);

        assertTrue(profiles.syncAppearance("dark", "en-US"));
        assertEquals("dark", profiles.theme());
        assertEquals("en", profiles.locale());
        assertFalse(profiles.syncAppearance("dark", "en"));

        assertTrue(profiles.syncAppearance("invalid", "zh-CN"));
        assertEquals("system", profiles.theme());
        assertEquals("zh-CN", profiles.locale());

        String json = profiles.buildShellInfoJson("0.136.0", DeviceLabelResolver.formatDeviceLabel("Leon 的手机"));
        assertTrue(json.contains("\"apiVersion\":3"));
        assertTrue(json.contains("\"platform\":\"android\""));
        assertTrue(json.contains("\"deviceLabel\":\"Conflua Android from Leon 的手机\""));
        assertTrue(json.contains("\"defaultGatewayOrigin\":\"https://conflua.preflite.cn\""));
        assertTrue(json.contains("\"activeGateway\":{"));
        assertTrue(json.contains("\"gateways\":[{"));
        assertTrue(json.contains("\"gatewayCount\":2"));
        assertTrue(json.contains("\"canScanQr\":false"));
        assertFalse(json.contains("instanceId"));

        assertEquals("Conflua Android", DeviceLabelResolver.formatDeviceLabel(null));
        assertEquals("Conflua Android", DeviceLabelResolver.formatDeviceLabel("   "));
        assertEquals("Conflua Android", DeviceLabelResolver.formatDeviceLabel("unknown"));
        assertEquals("Conflua Android from Leon Phone", DeviceLabelResolver.formatDeviceLabel("  Leon\n\tPhone  "));
        assertEquals("Leon 的手机", DeviceLabelResolver.resolveDeviceName(null, "unknown", "Leon 的手机", "Pixel 9"));
        assertEquals("Pixel 9", DeviceLabelResolver.resolveDeviceName("", "   ", "unknown", "Pixel 9"));
        String longLabel = DeviceLabelResolver.formatDeviceLabel("A".repeat(80));
        assertEquals(64, longLabel.length());
        assertTrue(longLabel.startsWith("Conflua Android from "));
    }

    @Test
    public void preservesGatewayOrderWhenSwitchingAndReloading() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);
        String defaultId = profiles.activeGatewayId();

        ServerProfiles.ActivationResult teamGate = profiles.addGateway(
            "https://gate.my-team.example:8443",
            "Team Gate",
            false
        );
        ServerProfiles.ActivationResult lan = profiles.addGateway(
            "http://192.168.1.20:9082",
            "Studio LAN",
            false
        );
        assertNotNull(teamGate);
        assertNotNull(lan);

        List<String> expectedOrder = Arrays.asList(defaultId, teamGate.gateway.id, lan.gateway.id);
        assertEquals(expectedOrder, recordIds(profiles));

        assertNotNull(profiles.selectGateway(lan.gateway.id));
        assertEquals(expectedOrder, recordIds(profiles));

        assertNotNull(profiles.selectGateway(teamGate.gateway.id));
        assertEquals(expectedOrder, recordIds(profiles));

        assertTrue(profiles.renameGateway(teamGate.gateway.id, "Team Gate Renamed"));
        assertEquals(expectedOrder, recordIds(profiles));

        ServerProfiles reloaded = new ServerProfiles(store);
        assertEquals(teamGate.gateway.id, reloaded.activeGatewayId());
        assertEquals(expectedOrder, recordIds(reloaded));
    }

    @Test
    public void persistsAndNormalizesClientPreferencesAcrossReloads() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);

        assertFalse(profiles.clientPrefsSynced());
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
        assertFalse(json.contains("instanceId"));

        ServerProfiles reloaded = new ServerProfiles(store);
        assertTrue(reloaded.clientPrefsSynced());
        assertEquals("light", reloaded.theme());
        assertEquals("en", reloaded.language());
        assertEquals("en", reloaded.locale());
        assertTrue(reloaded.autoReadAloud());
        assertEquals("Pixel 9 Pro", reloaded.clientDeviceLabel());

        assertEquals(64, ServerProfiles.sanitizeClientDeviceLabel("A".repeat(80)).length());
        assertEquals("system", ServerProfiles.normalizeLanguage("fr-FR"));
    }

    private static List<String> recordIds(ServerProfiles profiles) {
        return profiles.listRecords().stream().map(record -> record.id).collect(Collectors.toList());
    }
}
