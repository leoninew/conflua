package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import android.webkit.JavascriptInterface;
import java.lang.reflect.Method;
import java.util.Arrays;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;
import org.junit.Test;

public final class AndroidShellBridgeTest {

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
    public void exposesExact20JavascriptInterfaceMethods() {
        Set<String> expected = new HashSet<>(Arrays.asList(
            "getShellInfo",
            "syncDeviceEndpointState",
            "syncDeviceProjects",
            "getDeviceProjectsIndex",
            "connectDeviceProject",
            "openConnections",
            "openConnectionsWithNotice",
            "openClientSettings",
            "syncClientPreferences",
            "notifyAppReady",
            "speakText",
            "stopSpeaking",
            "getAppUpdateState",
            "checkForAppUpdate",
            "downloadAppUpdate",
            "cancelAppUpdateDownload",
            "installAppUpdate",
            "getDeviceIdentity",
            "signDevicePairingProof",
            "signDeviceAuthChallenge"
        ));
        Set<String> actual = new HashSet<>();
        for (Method method : AndroidShellBridge.class.getDeclaredMethods()) {
            if (method.isAnnotationPresent(JavascriptInterface.class)) {
                actual.add(method.getName());
            }
        }
        assertEquals(20, actual.size());
        assertEquals(expected, actual);
    }

    @Test
    public void promotesProvisionalAddOnAuthorizedSyncAndParsesExtras() {
        ServerProfiles profiles = new ServerProfiles(new MemoryStore());
        DeviceConnectionController.ProvisionalEndpoint provisional =
            ActivityTransitionExtras.parseProvisional(
                "lan",
                "http://192.168.1.44:9082/",
                "desk-44",
                "Studio PC",
                true,
                true
            );
        assertNotNull(provisional);
        assertEquals("http://192.168.1.44:9082", provisional.origin);
        assertNull(ActivityTransitionExtras.parseProvisional("gate", "https://gate.example", "", "", false, true));
        assertEquals("settings", ActivityTransitionExtras.parseInitialView("settings"));
        assertEquals("connections", ActivityTransitionExtras.parseInitialView("other"));

        final DeviceConnectionController.ProvisionalEndpoint[] holder = { provisional };
        final int[] refreshCount = { 0 };
        AndroidShellBridge bridge = new AndroidShellBridge(new AndroidShellBridge.Host() {
            @Override
            public String shellInfoJson() {
                return profiles.buildShellInfoJson("1.0", "Android");
            }

            @Override
            public ServerProfiles profiles() {
                return profiles;
            }

            @Override
            public DeviceConnectionController connectionController() {
                return null;
            }

            @Override
            public DeviceIdentityStore ensureDeviceIdentityStore() {
                return null;
            }

            @Override
            public AndroidSpeechBridge ensureSpeechBridge() {
                return null;
            }

            @Override
            public AndroidSpeechBridge currentSpeechBridge() {
                return null;
            }

            @Override
            public AppUpdateManager ensureUpdateManager() {
                return null;
            }

            @Override
            public DeviceConnectionController.ProvisionalEndpoint activeProvisionalAdd() {
                return holder[0];
            }

            @Override
            public void clearProvisionalAdd() {
                holder[0] = null;
            }

            @Override
            public void refreshOfflineProfiles() {
                refreshCount[0]++;
            }

            @Override
            public void applyAppearanceToShellViews() {}

            @Override
            public void notifyAppReady() {}

            @Override
            public void openConnections() {}

            @Override
            public void openConnectionsWithNotice(String deviceId, String errorCode, String message) {}

            @Override
            public void openClientSettings() {}

            @Override
            public void logWarning(String message) {}
        });

        String response = bridge.syncDeviceEndpointState(
            "lan", "http://192.168.1.44:9082", "desk-44", "Remote Label", "authorized"
        );
        assertTrue(response.contains("\"ok\":true"));
        assertNull(holder[0]);
        assertEquals(1, refreshCount[0]);
        assertEquals(1, profiles.deviceCount());
        assertEquals("Studio PC", profiles.activeLabel());
        assertEquals("authorized", profiles.activeEndpoint().authState);

        String syncOk = bridge.syncDeviceProjects(
            "",
            "[{\"id\":\"room_01\",\"name\":\"Conflua\",\"workspacePath\":\"D:/conflua\","
                + "\"repositoryKey\":\"github.com/preflite/conflua\"},"
                + "{\"id\":\"room_local\",\"name\":\"Local Only\",\"workspacePath\":\"D:/local\"}]"
        );
        assertEquals("{\"ok\":true}", syncOk);

        String syncBad = bridge.syncDeviceProjects("", "not-json");
        assertTrue(syncBad.contains("\"ok\":false"));
        assertTrue(syncBad.contains("\"error\":\"invalid_projects_json\""));

        String indexJson = bridge.getDeviceProjectsIndex();
        Map<String, Object> parsedIndex = SimpleJson.parseObject(indexJson);
        assertNotNull(parsedIndex);
        assertEquals(Boolean.TRUE, parsedIndex.get("ok"));
        assertTrue(indexJson.contains("\"repositoryKey\":\"github.com/preflite/conflua\""));
        assertTrue(!indexJson.contains("room_local"));

        String unavailableConnect = bridge.connectDeviceProject(
            profiles.activeDeviceId(), "room_01", "github.com/preflite/conflua"
        );
        assertTrue(unavailableConnect.contains("\"ok\":false"));
        assertTrue(unavailableConnect.contains("\"error\":\"unavailable\""));
    }
}
