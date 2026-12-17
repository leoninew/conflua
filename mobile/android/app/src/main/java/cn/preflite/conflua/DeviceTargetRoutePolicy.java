package cn.preflite.conflua;

import java.io.ByteArrayOutputStream;
import java.nio.ByteBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.regex.Pattern;

final class DeviceTargetRoutePolicy {

    static final int MAX_ROOM_ID_LENGTH = 64;
    static final int MAX_REPOSITORY_KEY_LENGTH = 256;
    static final int MAX_TARGET_ENTRY_PATH_LENGTH = 1024;

    private static final String ROOM_PREFIX = "/room/";
    private static final String CHANNEL_PREFIX = "/channel/";
    private static final String REPO_QUERY_PREFIX = "repo=";
    private static final String SEQ_QUERY_PREFIX = "seq=";
    private static final Pattern SAFE_ROOM_ID = Pattern.compile("^[A-Za-z0-9_-]{1,64}$");
    private static final Pattern SAFE_CHANNEL_ID = Pattern.compile("^[A-Za-z0-9_-]{1,64}$");
    private static final Pattern SAFE_SEQ = Pattern.compile("^[1-9][0-9]{0,17}$");
    private static final char[] HEX = "0123456789ABCDEF".toCharArray();

    private DeviceTargetRoutePolicy() {}

    static boolean isValidRoomId(String roomId) {
        return roomId != null && SAFE_ROOM_ID.matcher(roomId).matches();
    }

    static boolean isValidChannelId(String channelId) {
        return channelId != null && SAFE_CHANNEL_ID.matcher(channelId).matches();
    }

    static boolean isValidRepositoryKey(String repositoryKey) {
        if (repositoryKey == null
            || repositoryKey.isEmpty()
            || repositoryKey.length() > MAX_REPOSITORY_KEY_LENGTH) {
            return false;
        }
        if (containsControlOrWhitespace(repositoryKey)) {
            return false;
        }
        return !repositoryKey.contains("..")
            && !repositoryKey.contains("//")
            && !repositoryKey.contains("://")
            && repositoryKey.indexOf('\\') < 0;
    }

    static String buildSafeProjectPath(String roomId, String repositoryKey) {
        if (!isValidRoomId(roomId)) {
            return null;
        }
        if (repositoryKey == null || repositoryKey.isEmpty()) {
            return ROOM_PREFIX + roomId;
        }
        if (!isValidRepositoryKey(repositoryKey)) {
            return null;
        }
        return sanitizeTargetEntryPath(ROOM_PREFIX + roomId + "?" + REPO_QUERY_PREFIX + encodeQueryValue(repositoryKey));
    }

    static String buildSafeChannelMessagePath(String channelId, long seq) {
        if (!isValidChannelId(channelId)) {
            return null;
        }
        if (seq <= 0) {
            return CHANNEL_PREFIX + channelId;
        }
        String seqStr = Long.toString(seq);
        if (!SAFE_SEQ.matcher(seqStr).matches()) {
            return null;
        }
        return sanitizeTargetEntryPath(CHANNEL_PREFIX + channelId + "?" + SEQ_QUERY_PREFIX + seqStr);
    }

    static String sanitizeTargetEntryPath(String rawPath) {
        if (rawPath == null
            || rawPath.isEmpty()
            || rawPath.length() > MAX_TARGET_ENTRY_PATH_LENGTH
            || containsControlOrWhitespace(rawPath)) {
            return null;
        }
        if (rawPath.indexOf('#') >= 0
            || rawPath.indexOf('\\') >= 0
            || rawPath.contains("://")
            || rawPath.contains("//")
            || rawPath.contains("..")) {
            return null;
        }
        if (rawPath.startsWith(CHANNEL_PREFIX)) {
            return sanitizeChannelEntryPath(rawPath);
        }
        if (!rawPath.startsWith(ROOM_PREFIX)) {
            return null;
        }
        int queryIndex = rawPath.indexOf('?');
        if (queryIndex >= 0 && rawPath.indexOf('?', queryIndex + 1) >= 0) {
            return null;
        }
        String roomId = queryIndex < 0
            ? rawPath.substring(ROOM_PREFIX.length())
            : rawPath.substring(ROOM_PREFIX.length(), queryIndex);
        if (!isValidRoomId(roomId)) {
            return null;
        }
        if (queryIndex < 0) {
            return ROOM_PREFIX + roomId;
        }
        String query = rawPath.substring(queryIndex + 1);
        if (query.isEmpty() || query.indexOf('&') >= 0 || !query.startsWith(REPO_QUERY_PREFIX)) {
            return null;
        }
        String encodedRepo = query.substring(REPO_QUERY_PREFIX.length());
        if (encodedRepo.isEmpty()) {
            return null;
        }
        String decodedRepo = decodeQueryValueStrict(encodedRepo);
        if (!isValidRepositoryKey(decodedRepo)) {
            return null;
        }
        String canonical = ROOM_PREFIX + roomId + "?" + REPO_QUERY_PREFIX + encodeQueryValue(decodedRepo);
        return canonical.length() <= MAX_TARGET_ENTRY_PATH_LENGTH ? canonical : null;
    }

    private static String sanitizeChannelEntryPath(String rawPath) {
        int queryIndex = rawPath.indexOf('?');
        if (queryIndex >= 0 && rawPath.indexOf('?', queryIndex + 1) >= 0) {
            return null;
        }
        String channelId = queryIndex < 0
            ? rawPath.substring(CHANNEL_PREFIX.length())
            : rawPath.substring(CHANNEL_PREFIX.length(), queryIndex);
        if (!isValidChannelId(channelId)) {
            return null;
        }
        if (queryIndex < 0) {
            return CHANNEL_PREFIX + channelId;
        }
        String query = rawPath.substring(queryIndex + 1);
        if (query.isEmpty() || query.indexOf('&') >= 0 || !query.startsWith(SEQ_QUERY_PREFIX)) {
            return null;
        }
        String seqVal = query.substring(SEQ_QUERY_PREFIX.length());
        if (!SAFE_SEQ.matcher(seqVal).matches()) {
            return null;
        }
        String canonical = CHANNEL_PREFIX + channelId + "?" + SEQ_QUERY_PREFIX + seqVal;
        return canonical.length() <= MAX_TARGET_ENTRY_PATH_LENGTH ? canonical : null;
    }

    static String buildEntryUrl(DeviceRecords.EndpointRecord endpoint, String targetPath) {
        if (endpoint == null) {
            return null;
        }
        String safePath = sanitizeTargetEntryPath(targetPath);
        if (safePath == null) {
            return endpoint.entryUrl();
        }
        String candidate;
        if ("gate".equals(endpoint.mode)) {
            if (!GateUrlPolicy.isValidServerDeviceId(endpoint.serverDeviceId)) {
                return endpoint.entryUrl();
            }
            String separator = safePath.indexOf('?') >= 0 ? "&device=" : "?device=";
            candidate = endpoint.origin + safePath + separator + endpoint.serverDeviceId;
        } else {
            candidate = endpoint.origin + safePath;
        }
        if (GateUrlPolicy.classify(candidate, endpoint.origin) == GateUrlPolicy.Navigation.GATE) {
            return candidate;
        }
        return endpoint.entryUrl();
    }

    private static boolean containsControlOrWhitespace(String value) {
        for (int i = 0; i < value.length(); i++) {
            char ch = value.charAt(i);
            if (ch < 0x20 || ch == 0x7F || ch == '\u2028' || ch == '\u2029' || Character.isWhitespace(ch)) {
                return true;
            }
        }
        return false;
    }

    private static String encodeQueryValue(String value) {
        byte[] bytes = value.getBytes(StandardCharsets.UTF_8);
        StringBuilder out = new StringBuilder(bytes.length + 16);
        for (byte raw : bytes) {
            int b = raw & 0xFF;
            if (isUnreservedByte(b)) {
                out.append((char) b);
            } else {
                out.append('%').append(HEX[(b >>> 4) & 0x0F]).append(HEX[b & 0x0F]);
            }
        }
        return out.toString();
    }

    private static String decodeQueryValueStrict(String encoded) {
        ByteArrayOutputStream out = new ByteArrayOutputStream(encoded.length());
        for (int i = 0; i < encoded.length(); i++) {
            char ch = encoded.charAt(i);
            if (ch == '%') {
                if (i + 2 >= encoded.length()) {
                    return null;
                }
                int hi = hexValue(encoded.charAt(i + 1));
                int lo = hexValue(encoded.charAt(i + 2));
                if (hi < 0 || lo < 0) {
                    return null;
                }
                out.write((hi << 4) | lo);
                i += 2;
            } else if (ch == '+') {
                // Reject unencoded '+' ambiguity; valid '+' must be percent-encoded as %2B.
                return null;
            } else if (ch >= 0x21 && ch <= 0x7E && ch != '#' && ch != '&' && ch != '?') {
                out.write(ch);
            } else {
                return null;
            }
        }
        try {
            return StandardCharsets.UTF_8
                .newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
                .decode(ByteBuffer.wrap(out.toByteArray()))
                .toString();
        } catch (CharacterCodingException error) {
            return null;
        }
    }

    private static boolean isUnreservedByte(int b) {
        return (b >= 'A' && b <= 'Z')
            || (b >= 'a' && b <= 'z')
            || (b >= '0' && b <= '9')
            || b == '-'
            || b == '_'
            || b == '.'
            || b == '~';
    }

    private static int hexValue(char ch) {
        if (ch >= '0' && ch <= '9') {
            return ch - '0';
        }
        if (ch >= 'A' && ch <= 'F') {
            return ch - 'A' + 10;
        }
        if (ch >= 'a' && ch <= 'f') {
            return ch - 'a' + 10;
        }
        return -1;
    }
}
