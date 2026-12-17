package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.util.HashMap;
import java.util.List;
import java.util.Map;
import org.junit.Test;

public final class DeviceProjectIndexStoreTest {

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
    public void filtersSanitizesTruncatesDeduplicatesAndCapsProjectsAt128() {
        String longName = "N".repeat(120) + "\u0007";
        String longWorkspace = "/work/" + "p".repeat(600) + "\n";
        String longRepo = "github.com/org/" + "r".repeat(300) + "\u0000";

        StringBuilder json = new StringBuilder("[");
        // Missing / empty repositoryKey must be skipped.
        json.append("{\"id\":\"no-repo\",\"name\":\"Local\",\"workspacePath\":\"/a\"},");
        json.append("{\"id\":\"empty-repo\",\"name\":\"Empty\",\"workspacePath\":\"/b\",\"repositoryKey\":\"   \"},");
        // Invalid id must be skipped.
        json.append("{\"id\":\"../bad\",\"name\":\"Bad\",\"workspacePath\":\"/c\",\"repositoryKey\":\"github.com/a/b\"},");
        // Valid with control chars and over-long fields.
        json.append("{\"id\":\"room_01\",\"name\":").append(SimpleJson.quote(" \u0007" + longName))
            .append(",\"workspacePath\":").append(SimpleJson.quote(longWorkspace))
            .append(",\"repositoryKey\":").append(SimpleJson.quote(longRepo)).append("},");
        // Duplicate id overwrites previous entry cleanly.
        json.append("{\"id\":\"room_01\",\"name\":").append(SimpleJson.quote(longName))
            .append(",\"workspacePath\":").append(SimpleJson.quote(longWorkspace))
            .append(",\"repositoryKey\":").append(SimpleJson.quote(longRepo)).append("}");
        // Add 140 more valid projects to test 128 cap.
        for (int i = 2; i <= 141; i++) {
            json.append(",{\"id\":\"room_").append(i)
                .append("\",\"name\":\"Project ").append(i)
                .append("\",\"workspacePath\":\"/src/p").append(i)
                .append("\",\"repositoryKey\":\"github.com/preflite/repo-").append(i).append("\"}");
        }
        json.append("]");

        List<DeviceProjectIndexStore.ProjectRecord> parsed =
            DeviceProjectIndexStore.parseProjectsJson(json.toString());
        assertNotNull(parsed);
        assertEquals(DeviceProjectIndexStore.MAX_PROJECTS_PER_DEVICE, parsed.size());

        DeviceProjectIndexStore.ProjectRecord first = parsed.get(0);
        assertEquals("room_01", first.id);
        assertEquals(DeviceProjectIndexStore.MAX_NAME_LENGTH, first.name.length());
        assertEquals(DeviceProjectIndexStore.MAX_WORKSPACE_PATH_LENGTH, first.workspacePath.length());
        assertEquals(DeviceProjectIndexStore.MAX_REPOSITORY_KEY_LENGTH, first.repositoryKey.length());
        assertTrue(first.repositoryKey.startsWith("github.com/org/"));
        assertEquals("room_128", parsed.get(127).id);

        assertNull(DeviceProjectIndexStore.parseProjectsJson("{}"));
        assertNull(DeviceProjectIndexStore.parseProjectsJson("not-json"));
        assertNull(DeviceProjectIndexStore.parseProjectsJson(null));
        assertTrue(DeviceProjectIndexStore.parseProjectsJson("[]").isEmpty());
    }

    @Test
    public void persistsUnderDedicatedKeyAndSyncsWithDeviceMergeAndRemoval() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);

        DeviceRecords.DeviceSelection gate = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://conflua.preflite.cn", "desk_01", "Desk PC", true, true
        );
        DeviceRecords.DeviceSelection lan = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.20:9082", "", "Desk LAN", false, false
        );
        DeviceRecords.DeviceSelection laptop = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://conflua.preflite.cn", "laptop_02", "Laptop", true, false
        );

        assertNull(profiles.syncDeviceProjects(
            gate.device.id,
            "[{\"id\":\"r_gate\",\"name\":\"Conflua\",\"workspacePath\":\"D:/conflua\","
                + "\"repositoryKey\":\"github.com/preflite/conflua\"}]"
        ));
        assertNull(profiles.syncDeviceProjects(
            lan.device.id,
            "[{\"id\":\"r_lan\",\"name\":\"Extra\",\"workspacePath\":\"D:/extra\","
                + "\"repositoryKey\":\"github.com/preflite/extra\"}]"
        ));
        assertNull(profiles.syncDeviceProjects(
            "laptop_02",
            "[{\"id\":\"r_lap\",\"name\":\"Conflua Mac\",\"workspacePath\":\"/Users/me/conflua\","
                + "\"repositoryKey\":\"github.com/preflite/conflua\"}]"
        ));

        // Stored in dedicated key device_projects_v1, isolated from devices key.
        assertNotNull(store.data.get(DeviceProjectIndexStore.KEY_DEVICE_PROJECTS));
        assertTrue(store.data.get(DeviceProjectIndexStore.KEY_DEVICE_PROJECTS).contains("github.com/preflite/conflua"));
        assertTrue(!store.data.get("devices").contains("repositoryKey"));

        // Merging LAN device into Gate device by discovering serverDeviceId merges project indices.
        profiles.syncEndpointState("lan", lan.endpoint.origin, "desk_01", "Desk PC", "authorized");
        assertEquals(2, profiles.deviceCount());
        List<DeviceProjectIndexStore.ProjectRecord> mergedProjects = profiles.getDeviceProjects(gate.device.id);
        assertEquals(2, mergedProjects.size());
        assertEquals("r_lan", mergedProjects.get(0).id);
        assertEquals("r_gate", mergedProjects.get(1).id);

        // Reload from store preserves merged projects.
        ServerProfiles reloaded = new ServerProfiles(store);
        assertEquals(2, reloaded.getDeviceProjects(gate.device.id).size());
        assertEquals(1, reloaded.getDeviceProjects(laptop.device.id).size());

        // Removing non-active device clears its project index.
        assertNull(reloaded.removeDevice(laptop.device.id));
        assertTrue(reloaded.getDeviceProjects(laptop.device.id).isEmpty());
        assertTrue(!store.data.get(DeviceProjectIndexStore.KEY_DEVICE_PROJECTS).contains("r_lap"));

        // Index JSON matches frozen contract.
        Map<String, Object> indexObj = SimpleJson.parseObject(reloaded.buildDeviceProjectsIndexJson());
        assertNotNull(indexObj);
        assertEquals(Boolean.TRUE, indexObj.get("ok"));
        List<?> devices = (List<?>) indexObj.get("devices");
        assertEquals(1, devices.size());
        Map<?, ?> firstDev = (Map<?, ?>) devices.get(0);
        assertEquals(gate.device.id, firstDev.get("deviceId"));
        assertEquals("desk_01", firstDev.get("serverDeviceId"));
        assertEquals("Desk PC", firstDev.get("label"));
        assertEquals(Boolean.TRUE, firstDev.get("isActive"));
        List<?> projects = (List<?>) firstDev.get("projects");
        assertEquals(2, projects.size());
    }

    @Test
    public void mergesProjectsOnAddOrMergeAndClearsWhenLastEndpointRemoved() {
        MemoryStore store = new MemoryStore();
        ServerProfiles profiles = new ServerProfiles(store);

        DeviceRecords.DeviceSelection active = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://conflua.preflite.cn", "pc_active", "Active PC", true, true
        );
        DeviceRecords.DeviceSelection gate = profiles.addOrMergeDeviceEndpoint(
            "gate", "https://conflua.preflite.cn", "pc_two", "Second PC", true, false
        );
        DeviceRecords.DeviceSelection unmergedLan = profiles.addOrMergeDeviceEndpoint(
            "lan", "http://192.168.1.55:9082", "", "Second LAN", false, false
        );

        assertNull(profiles.syncDeviceProjects(
            unmergedLan.device.id,
            "[{\"id\":\"r_lan\",\"name\":\"App\",\"workspacePath\":\"/app\","
                + "\"repositoryKey\":\"github.com/preflite/app\"}]"
        ));
        assertNull(profiles.syncDeviceProjects(
            gate.device.id,
            "[{\"id\":\"r_gate\",\"name\":\"Web\",\"workspacePath\":\"/web\","
                + "\"repositoryKey\":\"github.com/preflite/web\"}]"
        ));

        // Re-adding the same LAN URL with serverDeviceId merges endpointOwner into target.
        DeviceRecords.DeviceSelection merged = profiles.addOrMergeDeviceEndpoint(
            "lan", unmergedLan.endpoint.origin, "pc_two", "", false, false
        );
        assertNotNull(merged);
        assertEquals(2, profiles.getDeviceProjects(merged.device.id).size());

        // Removing both endpoints removes the device and clears its project index.
        assertNull(profiles.removeDeviceEndpoint(merged.device.id, unmergedLan.endpoint.id));
        assertEquals(2, profiles.getDeviceProjects(merged.device.id).size());
        assertNull(profiles.removeDeviceEndpoint(merged.device.id, gate.endpoint.id));
        assertTrue(profiles.getDeviceProjects(merged.device.id).isEmpty());
        assertEquals(1, profiles.deviceCount());
        assertEquals(active.device.id, profiles.activeDeviceId());

        // Sync with unknown deviceId when active has non-empty serverDeviceId rejects cleanly.
        assertEquals(
            "not_found",
            profiles.syncDeviceProjects(
                "unknown-device-id",
                "[{\"id\":\"r_x\",\"name\":\"X\",\"workspacePath\":\"/x\","
                    + "\"repositoryKey\":\"github.com/preflite/x\"}]"
            )
        );
    }
}
