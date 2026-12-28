package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import org.junit.Test;

public final class LocalHubPageTest {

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
    public void buildsZeroDeviceStartupPayloadMatchingContract() {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        String json = LocalHubPage.buildShowHubPayload(
            profiles,
            "connections",
            false,
            null,
            "0.140.0",
            "Conflua Android from Pixel 9",
            "{\"platform\":\"android\",\"status\":\"idle\",\"currentVersion\":\"0.140.0\"}",
            Collections.emptyMap()
        );
        Map<String, Object> payload = SimpleJson.parseObject(json);
        assertNotNull(payload);
        assertEquals("connections", payload.get("view"));
        assertEquals(Boolean.FALSE, payload.get("canReturn"));
        assertTrue(payload.containsKey("notice"));
        assertNull(payload.get("notice"));
        assertEquals("0.140.0", payload.get("appVersion"));
        assertEquals("Conflua Android from Pixel 9", payload.get("defaultDeviceLabel"));
        assertEquals("system", payload.get("theme"));
        assertEquals("system", payload.get("language"));
        assertNotNull(payload.get("locale"));
        assertEquals(Boolean.FALSE, payload.get("autoReadAloud"));
        assertEquals(Boolean.FALSE, payload.get("backgroundKeepAlive"));
        assertEquals("", payload.get("deviceLabel"));
        assertTrue(payload.get("devices") instanceof List<?>);
        assertEquals(0, ((List<?>) payload.get("devices")).size());
        assertNull(payload.get("activeDeviceId"));
        assertNull(payload.get("activeEndpointId"));
        assertTrue(payload.get("appUpdate") instanceof Map<?, ?>);
        assertFalse(json.contains("\"mode\""));
        assertFalse(json.contains("\"reason\""));
    }

    @Test
    public void buildsSettingsPayloadWithNoticeAndPreferences() {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        profiles.syncClientPreferences("dark", "en", "en", true, "My Pixel");
        profiles.setBackgroundKeepAlive(true);
        DeviceRecords.DeviceSelection dev = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://conflua.preflite.cn", "desk_01", "Workstation", true, true
        );
        LocalHubPage.Notice notice = new LocalHubPage.Notice(
            dev.device.id,
            "Workstation",
            "https://conflua.preflite.cn",
            "device_offline",
            "Target device is offline.",
            false,
            true
        );

        String json = LocalHubPage.buildShowHubPayload(
            profiles,
            "settings",
            true,
            notice,
            "0.140.0",
            "Conflua Android",
            null,
            Collections.emptyMap()
        );
        Map<String, Object> payload = SimpleJson.parseObject(json);
        assertNotNull(payload);
        assertEquals("settings", payload.get("view"));
        assertEquals(Boolean.TRUE, payload.get("canReturn"));
        assertEquals("dark", payload.get("theme"));
        assertEquals("en", payload.get("language"));
        assertEquals("en", payload.get("locale"));
        assertEquals(Boolean.TRUE, payload.get("autoReadAloud"));
        assertEquals(Boolean.TRUE, payload.get("backgroundKeepAlive"));
        assertEquals("My Pixel", payload.get("deviceLabel"));
        assertEquals(dev.device.id, payload.get("activeDeviceId"));
        assertEquals(dev.endpoint.id, payload.get("activeEndpointId"));
        assertNull(payload.get("appUpdate"));

        @SuppressWarnings("unchecked")
        Map<String, Object> parsedNotice = (Map<String, Object>) payload.get("notice");
        assertNotNull(parsedNotice);
        assertEquals(dev.device.id, parsedNotice.get("deviceId"));
        assertEquals("Workstation", parsedNotice.get("deviceLabel"));
        assertEquals("https://conflua.preflite.cn", parsedNotice.get("origin"));
        assertEquals("device_offline", parsedNotice.get("errorCode"));
        assertEquals("Target device is offline.", parsedNotice.get("message"));
        assertEquals(Boolean.FALSE, parsedNotice.get("permissionDenied"));
        assertEquals(Boolean.TRUE, parsedNotice.get("retryable"));

        assertEquals("connections", LocalHubPage.normalizeView("unexpected"));
        assertEquals("settings", LocalHubPage.normalizeView("settings"));
    }

    @Test
    public void buildsQrScanBridgeScriptsSafely() {
        assertEquals(
            "window.applyScannedDeviceAddress(\"https://conflua.preflite.cn/remote/pair?device=Work_01\")",
            LocalHubPage.buildApplyScannedDeviceAddressScript(
                "  https://conflua.preflite.cn/remote/pair?device=Work_01  "
            )
        );
        assertEquals(
            "window.showQrScanError(\"camera_permission_denied\",\"Camera permission required\")",
            LocalHubPage.buildShowQrScanErrorScript(
                "camera_permission_denied",
                "Camera permission required"
            )
        );
        assertEquals(
            "window.showQrScanError(\"\",\"\")",
            LocalHubPage.buildShowQrScanErrorScript(null, null)
        );
    }

    @Test
    public void buildsSetDeviceRefreshingScriptSafely() {
        assertEquals(
            "window.setDeviceRefreshing(\"dev_1\",\"ep_1\")",
            LocalHubPage.buildSetDeviceRefreshingScript("dev_1", "ep_1")
        );
        assertEquals(
            "window.setDeviceRefreshing(\"dev\\\"1\",\"ep\\\\2\")",
            LocalHubPage.buildSetDeviceRefreshingScript("dev\"1", "ep\\2")
        );
        assertEquals(
            "window.setDeviceRefreshing(null,null)",
            LocalHubPage.buildSetDeviceRefreshingScript(null, null)
        );
    }
}
