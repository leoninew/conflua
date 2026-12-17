package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotEquals;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public final class AndroidNotificationHelperTest {

    @Test
    public void parsesValidIncomingPayloadAndConstructsSafeTargetPath() {
        String raw = "{"
            + "\"deviceId\":\"desk_01\","
            + "\"roomId\":\"room_01\","
            + "\"roomName\":\"Conflua\","
            + "\"channelId\":\"ch_general\","
            + "\"channelName\":\"general\","
            + "\"seq\":42,"
            + "\"messageId\":\"msg_42\","
            + "\"senderName\":\"Agent\","
            + "\"preview\":\"Hello\\nWorld\\tfrom\\u0007 test\""
            + "}";
        AndroidNotificationHelper.NotificationPayload payload =
            AndroidNotificationHelper.parseIncomingPayload(raw);
        assertNotNull(payload);
        assertEquals("desk_01", payload.deviceId);
        assertEquals("room_01", payload.roomId);
        assertEquals("Conflua", payload.roomName);
        assertEquals("ch_general", payload.channelId);
        assertEquals("general", payload.channelName);
        assertEquals(42L, payload.seq);
        assertEquals("msg_42", payload.messageId);
        assertEquals("Agent", payload.senderName);
        assertEquals("Hello World from test", payload.preview);
        assertEquals("/channel/ch_general?seq=42", payload.safeTargetPath);
        assertEquals("Conflua · #general", AndroidNotificationHelper.formatTitle(payload, "Conflua"));
        assertEquals("Agent: Hello World from test", AndroidNotificationHelper.formatBody(payload, "New"));
    }

    @Test
    public void fallsBackToChannelRootWhenSeqMissingOrInvalidAndTruncatesLongText() {
        String longPreview = "X".repeat(300);
        String longSender = "S".repeat(160);
        String raw = "{"
            + "\"channelId\":\"ch_02\","
            + "\"seq\":-3,"
            + "\"senderName\":" + SimpleJson.quote(longSender) + ","
            + "\"preview\":" + SimpleJson.quote(longPreview)
            + "}";
        AndroidNotificationHelper.NotificationPayload payload =
            AndroidNotificationHelper.parseIncomingPayload(raw);
        assertNotNull(payload);
        assertEquals(0L, payload.seq);
        assertEquals("/channel/ch_02", payload.safeTargetPath);
        assertEquals(AndroidNotificationHelper.MAX_TEXT_LENGTH, payload.senderName.length());
        assertTrue(payload.senderName.endsWith("…"));
        assertEquals(AndroidNotificationHelper.MAX_PREVIEW_LENGTH, payload.preview.length());
        assertTrue(payload.preview.endsWith("…"));

        AndroidNotificationHelper.NotificationPayload floatSeq =
            AndroidNotificationHelper.parseIncomingPayload("{\"channelId\":\"ch_03\",\"seq\":1.5}");
        assertNotNull(floatSeq);
        assertEquals(0L, floatSeq.seq);
        assertEquals("/channel/ch_03", floatSeq.safeTargetPath);
    }

    @Test
    public void rejectsInvalidJsonAndUnsafeChannelIds() {
        assertNull(AndroidNotificationHelper.parseIncomingPayload(null));
        assertNull(AndroidNotificationHelper.parseIncomingPayload(""));
        assertNull(AndroidNotificationHelper.parseIncomingPayload("not-json"));
        assertNull(AndroidNotificationHelper.parseIncomingPayload("{}"));
        assertNull(AndroidNotificationHelper.parseIncomingPayload("{\"channelId\":\"\"}"));
        assertNull(AndroidNotificationHelper.parseIncomingPayload("{\"channelId\":\"../etc\"}"));
        assertNull(AndroidNotificationHelper.parseIncomingPayload("{\"channelId\":\"ch/1\"}"));
        assertNull(AndroidNotificationHelper.parseIncomingPayload("{\"channelId\":\"ch?a=1\"}"));
        assertNull(AndroidNotificationHelper.parseIncomingPayload(
            "{\"channelId\":" + SimpleJson.quote("a".repeat(65)) + "}"
        ));
    }

    @Test
    public void computesStableNonCollidingNotificationIds() {
        int id1 = AndroidNotificationHelper.notificationIdForChannel("ch_alpha");
        int id2 = AndroidNotificationHelper.notificationIdForChannel("ch_alpha");
        int id3 = AndroidNotificationHelper.notificationIdForChannel("ch_beta");
        assertEquals(id1, id2);
        assertNotEquals(id1, id3);
        assertTrue(id1 >= 2000);
        assertTrue(id3 >= 2000);
        assertNotEquals(AndroidNotificationHelper.KEEP_ALIVE_NOTIFICATION_ID, id1);
        assertNotEquals(AndroidNotificationHelper.KEEP_ALIVE_NOTIFICATION_ID, id3);
    }
}
