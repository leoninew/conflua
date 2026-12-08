package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotEquals;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.util.HashMap;
import java.util.Map;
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
            for (String key : removals) {
                data.remove(key);
            }
        }
    }

    @Test
    public void defaultsToPublicGateOriginWithEmptyDeviceList() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);

        assertEquals(GateUrlPolicy.DEFAULT_ORIGIN, profiles.gateOrigin());
        assertNull(profiles.activeHost());
        assertNull(profiles.activeHostId());
        assertEquals(GateUrlPolicy.DEFAULT_ORIGIN, profiles.activeOrigin());
        assertEquals(GateUrlPolicy.DEFAULT_ORIGIN, profiles.activeEntryUrl());
        assertEquals(0, profiles.count());

        // Custom HTTPS gate origin updates gateOrigin without polluting hosts list.
        ServerProfiles.ActivationResult savedGate = profiles.setGateOrigin("https://gate.team.example/", false);
        assertNotNull(savedGate);
        assertEquals("https://gate.team.example", profiles.gateOrigin());
        assertEquals(0, profiles.count());
        assertTrue(savedGate.originChanged);

        // Cleartext HTTP is rejected as a public gate origin.
        assertNull(profiles.setGateOrigin("http://192.168.1.20:9082", false));
        assertEquals("https://gate.team.example", profiles.gateOrigin());

        // Empty string restores default public Gate origin.
        ServerProfiles.ActivationResult restored = profiles.setGateOrigin("", true);
        assertNotNull(restored);
        assertEquals(GateUrlPolicy.DEFAULT_ORIGIN, profiles.gateOrigin());
        assertNull(profiles.activeHostId());
    }

    @Test
    public void switchesSameGateInstancesWithoutChangingOriginOrProfile() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);

        profiles.setGateOrigin("https://gate.team.example", true);

        // Bare instance ID binds automatically to configured gateOrigin.
        GateUrlPolicy.ParsedHost hostA = GateUrlPolicy.parseHostInput("pc_alpha", profiles.gateOrigin());
        GateUrlPolicy.ParsedHost hostB = GateUrlPolicy.parseHostInput(
            "https://gate.team.example/remote/pair?instance=pc_beta",
            profiles.gateOrigin()
        );
        assertNotNull(hostA);
        assertNotNull(hostB);

        ServerProfiles.ActivationResult resA = profiles.addHost(hostA, "Alpha", true);
        assertFalse(resA.originChanged);
        assertTrue(resA.entryChanged);
        assertEquals("https://gate.team.example", resA.origin);
        String profileA = profiles.webViewProfile();

        ServerProfiles.ActivationResult resB = profiles.addHost(hostB, "", true);
        assertFalse(resB.originChanged);
        assertTrue(resB.entryChanged);
        assertEquals("pc_beta", resB.host.label);
        assertEquals(profileA, profiles.webViewProfile());
        assertNotEquals(resA.host.id, resB.host.id);
        assertEquals(2, profiles.count());

        // Switching across origins (Gate -> LAN) flags originChanged=true and isolates profile.
        GateUrlPolicy.ParsedHost lan = GateUrlPolicy.parseHostInput("http://192.168.1.20:9082", profiles.gateOrigin());
        assertNotNull(lan);
        ServerProfiles.ActivationResult resLan = profiles.addHost(lan, null, true);
        assertTrue(resLan.originChanged);
        assertNotEquals(profileA, profiles.webViewProfile());
        assertEquals(3, profiles.count());

        // Reloading from store keeps gateOrigin, hosts, and activeHostId intact.
        ServerProfiles reloaded = new ServerProfiles(store);
        assertEquals("https://gate.team.example", reloaded.gateOrigin());
        assertEquals(3, reloaded.count());
        assertEquals(resLan.host.id, reloaded.activeHostId());
    }

    @Test
    public void supportsRenamePreventActiveDeleteAndAutoReportHostLabel() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);

        GateUrlPolicy.ParsedHost gateDevice = GateUrlPolicy.parseHostInput("pc_gate_01", profiles.gateOrigin());
        ServerProfiles.ActivationResult gateRes = profiles.addHost(gateDevice, "Gate PC", false);
        assertNotNull(gateRes);
        assertNull(profiles.activeHostId());

        GateUrlPolicy.ParsedHost lan = GateUrlPolicy.parseHostInput("http://192.168.1.20:9082", profiles.gateOrigin());
        ServerProfiles.ActivationResult lanRes = profiles.addHost(lan, null, true);
        assertEquals("192.168.1.20:9082", lanRes.host.label);
        assertFalse(lanRes.host.labelCustomized);

        // Auto-report fills hostname when user has not customized label.
        assertTrue(profiles.reportHostLabel("  DESKTOP-5C03B03  "));
        assertEquals("DESKTOP-5C03B03", profiles.activeHost().label);
        assertFalse(profiles.activeHost().labelCustomized);

        // User rename marks customized and prevents subsequent auto-report overwrite.
        assertTrue(profiles.rename(lanRes.host.id, "My Studio PC"));
        assertEquals("My Studio PC", profiles.activeHost().label);
        assertTrue(profiles.activeHost().labelCustomized);
        assertFalse(profiles.reportHostLabel("DESKTOP-OTHER"));
        assertEquals("My Studio PC", profiles.activeHost().label);

        // Active host cannot be removed, inactive host can.
        assertEquals("cannot_remove_active", profiles.removeById(lanRes.host.id));
        assertEquals("not_found", profiles.removeById("missing-id"));
        assertNull(profiles.removeById(gateRes.host.id));
        assertFalse(profiles.containsId(gateRes.host.id));
    }

    @Test
    public void syncsAppearanceAndBuildsShellInfoV2PayloadWithGateAndHosts() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);

        profiles.setGateOrigin("https://gate.custom.example", false);
        profiles.addHost(GateUrlPolicy.parseHostInput("http://192.168.1.20:9082", profiles.gateOrigin()), "Studio PC", true);

        assertTrue(profiles.syncAppearance("dark", "en-US"));
        assertEquals("dark", profiles.theme());
        assertEquals("en", profiles.locale());
        assertFalse(profiles.syncAppearance("dark", "en"));

        assertTrue(profiles.syncAppearance("invalid", "zh-CN"));
        assertEquals("system", profiles.theme());
        assertEquals("zh-CN", profiles.locale());

        String json = profiles.buildShellInfoJson("0.136.0", MainActivity.formatDeviceLabel("Leon 的手机"));
        assertTrue(json.contains("\"apiVersion\":2"));
        assertTrue(json.contains("\"platform\":\"android\""));
        assertTrue(json.contains("\"deviceLabel\":\"Conflua Android from Leon 的手机\""));
        assertTrue(json.contains("\"gateOrigin\":\"https://gate.custom.example\""));
        assertTrue(json.contains("\"defaultGateOrigin\":\"https://conflua.preflite.cn\""));
        assertTrue(json.contains("\"hosts\":[{"));
        assertTrue(json.contains("\"hostCount\":1"));
        assertTrue(json.contains("\"canScanQr\":false"));

        assertEquals("Conflua Android", MainActivity.formatDeviceLabel(null));
        assertEquals("Conflua Android", MainActivity.formatDeviceLabel("   "));
        assertEquals("Conflua Android", MainActivity.formatDeviceLabel("unknown"));
        assertEquals("Conflua Android from Leon Phone", MainActivity.formatDeviceLabel("  Leon\n\tPhone  "));
        assertEquals("Leon 的手机", MainActivity.resolveDeviceName(null, "unknown", "Leon 的手机", "Pixel 9"));
        assertEquals("Pixel 9", MainActivity.resolveDeviceName("", "   ", "unknown", "Pixel 9"));
        String longLabel = MainActivity.formatDeviceLabel("A".repeat(80));
        assertEquals(64, longLabel.length());
        assertTrue(longLabel.startsWith("Conflua Android from "));
    }
}
