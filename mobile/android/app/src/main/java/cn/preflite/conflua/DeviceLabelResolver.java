package cn.preflite.conflua;

import android.content.ContentResolver;
import android.os.Build;
import android.provider.Settings;
import java.util.function.Supplier;

final class DeviceLabelResolver {

    private static final String DEVICE_LABEL_PREFIX = "Conflua Android";
    private static final String DEVICE_LABEL_FROM = DEVICE_LABEL_PREFIX + " from ";
    private static final String DEBUG_LABEL_SUFFIX = " (Debug)";
    private static final int MAX_DEVICE_LABEL_LENGTH = 64;

    private DeviceLabelResolver() {}

    static String resolveDefaultDeviceLabel(ContentResolver resolver) {
        return resolveDefaultDeviceLabel(resolver, false);
    }

    static String resolveDefaultDeviceLabel(ContentResolver resolver, boolean debugBuild) {
        String deviceName = resolveDeviceName(
            readSettingSafely(() -> resolver != null ? Settings.Global.getString(resolver, Settings.Global.DEVICE_NAME) : null),
            readSettingSafely(() -> resolver != null ? Settings.Secure.getString(resolver, "bluetooth_name") : null),
            readSettingSafely(() -> resolver != null ? Settings.System.getString(resolver, "device_name") : null),
            Build.MODEL
        );
        return formatDeviceLabel(deviceName, debugBuild);
    }

    static String resolveDeviceName(String... candidates) {
        if (candidates == null) {
            return "";
        }
        for (String candidate : candidates) {
            String cleaned = sanitizeDeviceName(candidate);
            if (!cleaned.isEmpty() && !"unknown".equalsIgnoreCase(cleaned)) {
                return cleaned;
            }
        }
        return "";
    }

    static String formatDeviceLabel(String deviceName) {
        return formatDeviceLabel(deviceName, false);
    }

    static String formatDeviceLabel(String deviceName, boolean debugBuild) {
        String suffix = debugBuild ? DEBUG_LABEL_SUFFIX : "";
        String cleaned = sanitizeDeviceName(deviceName);
        if (cleaned.isEmpty() || "unknown".equalsIgnoreCase(cleaned)) {
            return DEVICE_LABEL_PREFIX + suffix;
        }
        int maxNameLength = MAX_DEVICE_LABEL_LENGTH - DEVICE_LABEL_FROM.length() - suffix.length();
        String truncated = truncateSafely(cleaned, maxNameLength).trim();
        if (truncated.isEmpty()) {
            return DEVICE_LABEL_PREFIX + suffix;
        }
        return DEVICE_LABEL_FROM + truncated + suffix;
    }

    private static String sanitizeDeviceName(String raw) {
        if (raw == null || raw.isEmpty()) {
            return "";
        }
        StringBuilder out = new StringBuilder(raw.length());
        boolean previousSpace = false;
        for (int i = 0; i < raw.length(); ) {
            int cp = raw.codePointAt(i);
            int charCount = Character.charCount(cp);
            i += charCount;
            if (Character.isISOControl(cp) || Character.isWhitespace(cp)) {
                if (out.length() > 0 && !previousSpace) {
                    out.append(' ');
                    previousSpace = true;
                }
                continue;
            }
            out.appendCodePoint(cp);
            previousSpace = false;
        }
        return out.toString().trim();
    }

    private static String truncateSafely(String value, int maxChars) {
        if (value.length() <= maxChars) {
            return value;
        }
        int end = 0;
        while (end < value.length()) {
            int step = Character.charCount(value.codePointAt(end));
            if (end + step > maxChars) {
                break;
            }
            end += step;
        }
        return value.substring(0, end);
    }

    private static String readSettingSafely(Supplier<String> reader) {
        try {
            return reader.get();
        } catch (RuntimeException ignored) {
            return null;
        }
    }
}
