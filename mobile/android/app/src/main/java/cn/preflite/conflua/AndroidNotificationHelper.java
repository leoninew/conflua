package cn.preflite.conflua;

import android.Manifest;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Build;
import androidx.core.app.NotificationCompat;
import androidx.core.app.NotificationManagerCompat;
import androidx.core.content.ContextCompat;
import java.util.Arrays;
import java.util.Map;

final class AndroidNotificationHelper {

    static final String CHANNEL_ID_MESSAGES = "conflua_messages";
    static final String CHANNEL_ID_KEEP_ALIVE = "conflua_keep_alive";
    static final int KEEP_ALIVE_NOTIFICATION_ID = 1001;
    static final int MAX_TEXT_LENGTH = 120;
    static final int MAX_PREVIEW_LENGTH = 240;

    static final class NotificationPayload {
        final String deviceId;
        final String roomId;
        final String roomName;
        final String channelId;
        final String channelName;
        final long seq;
        final String messageId;
        final String senderName;
        final String preview;
        final String safeTargetPath;

        NotificationPayload(
            String deviceId,
            String roomId,
            String roomName,
            String channelId,
            String channelName,
            long seq,
            String messageId,
            String senderName,
            String preview,
            String safeTargetPath
        ) {
            this.deviceId = deviceId;
            this.roomId = roomId;
            this.roomName = roomName;
            this.channelId = channelId;
            this.channelName = channelName;
            this.seq = seq;
            this.messageId = messageId;
            this.senderName = senderName;
            this.preview = preview;
            this.safeTargetPath = safeTargetPath;
        }
    }

    private AndroidNotificationHelper() {}

    static NotificationPayload parseIncomingPayload(String rawJson) {
        Map<String, Object> obj = SimpleJson.parseObject(rawJson);
        if (obj == null) {
            return null;
        }
        String channelId = asTrimmedString(obj.get("channelId"));
        if (!DeviceTargetRoutePolicy.isValidChannelId(channelId)) {
            return null;
        }
        long seq = parsePositiveSeq(obj.get("seq"));
        String safeTargetPath = DeviceTargetRoutePolicy.buildSafeChannelMessagePath(channelId, seq);
        if (safeTargetPath == null) {
            return null;
        }
        String deviceId = sanitizeIdentifier(obj.get("deviceId"), 128);
        String roomId = sanitizeIdentifier(obj.get("roomId"), 64);
        String roomName = sanitizeNotificationText(obj.get("roomName"), MAX_TEXT_LENGTH);
        String channelName = sanitizeNotificationText(obj.get("channelName"), MAX_TEXT_LENGTH);
        String messageId = sanitizeIdentifier(obj.get("messageId"), 128);
        String senderName = sanitizeNotificationText(obj.get("senderName"), MAX_TEXT_LENGTH);
        String preview = sanitizeNotificationText(obj.get("preview"), MAX_PREVIEW_LENGTH);
        return new NotificationPayload(
            deviceId,
            roomId,
            roomName,
            channelId,
            channelName,
            seq,
            messageId,
            senderName,
            preview,
            safeTargetPath
        );
    }

    static void ensureChannels(Context context) {
        if (context == null || Build.VERSION.SDK_INT < Build.VERSION_CODES.O) {
            return;
        }
        NotificationManager manager = context.getSystemService(NotificationManager.class);
        if (manager == null) {
            return;
        }
        NotificationChannel messagesChannel = new NotificationChannel(
            CHANNEL_ID_MESSAGES,
            context.getString(R.string.notification_channel_messages_name),
            NotificationManager.IMPORTANCE_HIGH
        );
        messagesChannel.setDescription(context.getString(R.string.notification_channel_messages_desc));
        messagesChannel.setShowBadge(true);

        NotificationChannel keepAliveChannel = new NotificationChannel(
            CHANNEL_ID_KEEP_ALIVE,
            context.getString(R.string.notification_channel_keep_alive_name),
            NotificationManager.IMPORTANCE_LOW
        );
        keepAliveChannel.setDescription(context.getString(R.string.notification_channel_keep_alive_desc));
        keepAliveChannel.setShowBadge(false);

        manager.createNotificationChannels(Arrays.asList(messagesChannel, keepAliveChannel));
    }

    static boolean hasNotificationPermission(Context context) {
        if (context == null) {
            return false;
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS)
                != PackageManager.PERMISSION_GRANTED) {
                return false;
            }
        }
        return NotificationManagerCompat.from(context).areNotificationsEnabled();
    }

    static int notificationIdForChannel(String channelId) {
        if (channelId == null || channelId.isEmpty()) {
            return 2000;
        }
        return 2000 + (channelId.hashCode() & 0x0FFFFFFF);
    }

    static String formatTitle(NotificationPayload payload, String fallbackAppName) {
        if (payload == null) {
            return fallbackAppName != null ? fallbackAppName : "Conflua";
        }
        if (!payload.roomName.isEmpty() && !payload.channelName.isEmpty()) {
            return payload.roomName + " · #" + payload.channelName;
        }
        if (!payload.channelName.isEmpty()) {
            return "#" + payload.channelName;
        }
        if (!payload.roomName.isEmpty()) {
            return payload.roomName;
        }
        return fallbackAppName != null ? fallbackAppName : "Conflua";
    }

    static String formatBody(NotificationPayload payload, String fallbackMessage) {
        if (payload == null) {
            return fallbackMessage != null ? fallbackMessage : "";
        }
        if (!payload.senderName.isEmpty() && !payload.preview.isEmpty()) {
            return payload.senderName + ": " + payload.preview;
        }
        if (!payload.preview.isEmpty()) {
            return payload.preview;
        }
        if (!payload.senderName.isEmpty()) {
            return payload.senderName;
        }
        return fallbackMessage != null ? fallbackMessage : "";
    }

    static boolean showMessageNotification(
        Context context,
        NotificationPayload payload,
        String fallbackDeviceId
    ) {
        if (context == null || payload == null || !hasNotificationPermission(context)) {
            return false;
        }
        ensureChannels(context);
        String targetDeviceId = !payload.deviceId.isEmpty()
            ? payload.deviceId
            : (fallbackDeviceId != null ? fallbackDeviceId.trim() : "");
        int notificationId = notificationIdForChannel(payload.channelId);

        Intent intent = new Intent(context, MainActivity.class);
        intent.setAction(Intent.ACTION_VIEW);
        intent.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_CLEAR_TOP);
        ActivityTransitionExtras.writeNotificationTarget(intent, targetDeviceId, payload.safeTargetPath);

        PendingIntent contentIntent = PendingIntent.getActivity(
            context,
            notificationId,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE
        );

        String title = formatTitle(payload, context.getString(R.string.app_name));
        String body = formatBody(payload, context.getString(R.string.notification_new_message));

        NotificationCompat.Builder builder = new NotificationCompat.Builder(context, CHANNEL_ID_MESSAGES)
            .setSmallIcon(R.mipmap.ic_launcher_foreground)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(new NotificationCompat.BigTextStyle().bigText(body))
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setAutoCancel(true)
            .setContentIntent(contentIntent);

        try {
            NotificationManagerCompat.from(context).notify(notificationId, builder.build());
            return true;
        } catch (SecurityException ignored) {
            return false;
        }
    }

    private static String asTrimmedString(Object raw) {
        return raw instanceof String ? ((String) raw).trim() : "";
    }

    private static long parsePositiveSeq(Object raw) {
        if (raw instanceof Number) {
            double d = ((Number) raw).doubleValue();
            if (!Double.isFinite(d) || d < 1 || d != Math.floor(d) || d > 999_999_999_999_999_999d) {
                return 0L;
            }
            return ((Number) raw).longValue();
        }
        if (raw instanceof String) {
            String trimmed = ((String) raw).trim();
            if (trimmed.matches("^[1-9][0-9]{0,17}$")) {
                try {
                    return Long.parseLong(trimmed);
                } catch (NumberFormatException ignored) {
                    return 0L;
                }
            }
        }
        return 0L;
    }

    private static String sanitizeIdentifier(Object raw, int maxLength) {
        if (!(raw instanceof String)) {
            return "";
        }
        String trimmed = ((String) raw).trim();
        if (trimmed.isEmpty() || trimmed.length() > maxLength) {
            return "";
        }
        for (int i = 0; i < trimmed.length(); i++) {
            char ch = trimmed.charAt(i);
            if (ch < 0x20 || ch == 0x7F || Character.isWhitespace(ch)) {
                return "";
            }
        }
        return trimmed;
    }

    private static String sanitizeNotificationText(Object raw, int maxLength) {
        if (!(raw instanceof String)) {
            return "";
        }
        String input = (String) raw;
        StringBuilder out = new StringBuilder(Math.min(input.length(), maxLength));
        boolean lastWasSpace = false;
        for (int i = 0; i < input.length(); i++) {
            char ch = input.charAt(i);
            if (ch == '\r' || ch == '\n' || ch == '\t') {
                if (!lastWasSpace && out.length() > 0) {
                    out.append(' ');
                    lastWasSpace = true;
                }
                continue;
            }
            if (ch < 0x20 || ch == 0x7F || ch == '\u2028' || ch == '\u2029') {
                continue;
            }
            if (Character.isWhitespace(ch)) {
                if (!lastWasSpace && out.length() > 0) {
                    out.append(' ');
                    lastWasSpace = true;
                }
                continue;
            }
            out.append(ch);
            lastWasSpace = false;
        }
        String normalized = out.toString().trim();
        if (normalized.length() <= maxLength) {
            return normalized;
        }
        if (maxLength <= 1) {
            return normalized.substring(0, maxLength);
        }
        return normalized.substring(0, maxLength - 1) + "…";
    }
}
