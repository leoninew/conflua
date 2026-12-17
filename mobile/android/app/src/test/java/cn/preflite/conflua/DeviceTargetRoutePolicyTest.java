package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public final class DeviceTargetRoutePolicyTest {

    @Test
    public void buildsAndSanitizesSafeRoomPaths() {
        assertEquals(
            "/room/0SROOM_01-abc",
            DeviceTargetRoutePolicy.buildSafeProjectPath("0SROOM_01-abc", null)
        );
        assertEquals(
            "/room/0SROOM_01-abc",
            DeviceTargetRoutePolicy.buildSafeProjectPath("0SROOM_01-abc", "")
        );
        assertEquals(
            "/room/0SROOM_01?repo=github.com%2Fpreflite%2Fconflua",
            DeviceTargetRoutePolicy.buildSafeProjectPath("0SROOM_01", "github.com/preflite/conflua")
        );
        assertEquals(
            "/room/0SROOM_01?repo=gitlab.local%3A2222%2Fteam%2Frepo.v2",
            DeviceTargetRoutePolicy.buildSafeProjectPath("0SROOM_01", "gitlab.local:2222/team/repo.v2")
        );
        assertEquals(
            "/room/0SROOM_01?repo=github.com%2Fpreflite%2Fconflua",
            DeviceTargetRoutePolicy.sanitizeTargetEntryPath(
                "/room/0SROOM_01?repo=github.com%2fpreflite%2fconflua"
            )
        );
        assertEquals(
            "/room/r1",
            DeviceTargetRoutePolicy.sanitizeTargetEntryPath("/room/r1")
        );
    }

    @Test
    public void rejectsUnsafeRoomIdsRepositoryKeysAndPaths() {
        assertFalse(DeviceTargetRoutePolicy.isValidRoomId(null));
        assertFalse(DeviceTargetRoutePolicy.isValidRoomId(""));
        assertFalse(DeviceTargetRoutePolicy.isValidRoomId("a".repeat(65)));
        assertFalse(DeviceTargetRoutePolicy.isValidRoomId("../etc"));
        assertFalse(DeviceTargetRoutePolicy.isValidRoomId("room/1"));
        assertFalse(DeviceTargetRoutePolicy.isValidRoomId("room?x=1"));
        assertFalse(DeviceTargetRoutePolicy.isValidRoomId("room 1"));

        assertFalse(DeviceTargetRoutePolicy.isValidRepositoryKey(null));
        assertFalse(DeviceTargetRoutePolicy.isValidRepositoryKey(""));
        assertFalse(DeviceTargetRoutePolicy.isValidRepositoryKey("a".repeat(257)));
        assertFalse(DeviceTargetRoutePolicy.isValidRepositoryKey("github.com/a/b\n"));
        assertFalse(DeviceTargetRoutePolicy.isValidRepositoryKey("github.com/a/b\r"));
        assertFalse(DeviceTargetRoutePolicy.isValidRepositoryKey("github.com/a b"));
        assertFalse(DeviceTargetRoutePolicy.isValidRepositoryKey("https://github.com/a/b"));
        assertFalse(DeviceTargetRoutePolicy.isValidRepositoryKey("github.com//a/b"));
        assertFalse(DeviceTargetRoutePolicy.isValidRepositoryKey("github.com/../b"));
        assertFalse(DeviceTargetRoutePolicy.isValidRepositoryKey("github.com\\a\\b"));

        assertNull(DeviceTargetRoutePolicy.buildSafeProjectPath("../evil", "github.com/a/b"));
        assertNull(DeviceTargetRoutePolicy.buildSafeProjectPath("room1", "github.com/a/b\n"));

        String[] unsafePaths = {
            null,
            "",
            "/",
            "/connections",
            "https://evil.example/room/r1",
            "javascript:alert(1)",
            "//evil.example/room/r1",
            "/room/r1//extra",
            "/room/../r1",
            "/room/r1/channel/c1",
            "/room/r1?",
            "/room/r1?other=1",
            "/room/r1?repo=",
            "/room/r1?repo=github.com%2Fa%2Fb&device=evil",
            "/room/r1?repo=github.com%2Fa%2Fb&extra=1",
            "/room/r1?repo=github.com%2Fa%2Fb#frag",
            "/room/r1?repo=github.com%2Fa%2Fb\n",
            "/room/r1?repo=github.com%2F..%2Fb",
            "/room/r1?repo=github.com%2F%2e%2e%2Fb",
            "/room/r1?repo=github.com%0Aevil",
            "/room/r1?repo=github.com%ZZ",
            "/room/r1?repo=github.com+evil",
            "/room/r1?repo=" + "a".repeat(300)
        };
        for (String unsafe : unsafePaths) {
            assertNull(unsafe, DeviceTargetRoutePolicy.sanitizeTargetEntryPath(unsafe));
        }
    }

    @Test
    public void buildsLanAndGateEntryUrlsAndFallsBackOnUnsafeTargetPath() {
        DeviceRecords.EndpointRecord lan = new DeviceRecords.EndpointRecord(
            "lan-id", "lan", "http://192.168.1.20:9082", "desk_01", 1L, "authorized"
        );
        DeviceRecords.EndpointRecord gate = new DeviceRecords.EndpointRecord(
            "gate-id", "gate", "https://conflua.preflite.cn", "desk_01", 1L, "authorized"
        );
        String targetWithRepo = DeviceTargetRoutePolicy.buildSafeProjectPath(
            "room_01", "github.com/preflite/conflua"
        );
        String targetWithoutRepo = DeviceTargetRoutePolicy.buildSafeProjectPath("room_01", null);

        assertEquals(
            "http://192.168.1.20:9082/room/room_01?repo=github.com%2Fpreflite%2Fconflua",
            DeviceTargetRoutePolicy.buildEntryUrl(lan, targetWithRepo)
        );
        assertEquals(
            "http://192.168.1.20:9082/room/room_01",
            DeviceTargetRoutePolicy.buildEntryUrl(lan, targetWithoutRepo)
        );
        assertEquals(
            "https://conflua.preflite.cn/room/room_01?repo=github.com%2Fpreflite%2Fconflua&device=desk_01",
            DeviceTargetRoutePolicy.buildEntryUrl(gate, targetWithRepo)
        );
        assertEquals(
            "https://conflua.preflite.cn/room/room_01?device=desk_01",
            DeviceTargetRoutePolicy.buildEntryUrl(gate, targetWithoutRepo)
        );

        assertEquals(
            "http://192.168.1.20:9082",
            DeviceTargetRoutePolicy.buildEntryUrl(lan, "https://evil.example/room/room_01")
        );
        assertEquals(
            "https://conflua.preflite.cn/?device=desk_01",
            DeviceTargetRoutePolicy.buildEntryUrl(gate, "/room/room_01?repo=a&device=hijack")
        );
        assertTrue(
            GateUrlPolicy.classify(
                DeviceTargetRoutePolicy.buildEntryUrl(gate, targetWithRepo),
                gate.origin
            ) == GateUrlPolicy.Navigation.GATE
        );
        assertNull(DeviceTargetRoutePolicy.buildEntryUrl(null, targetWithRepo));
    }
}
