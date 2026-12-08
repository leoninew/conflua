package cn.preflite.conflua;

import java.net.IDN;
import java.net.URI;
import java.net.URISyntaxException;
import java.net.URLDecoder;
import java.nio.charset.StandardCharsets;
import java.util.Locale;
import java.util.Objects;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

final class GateUrlPolicy {

    static final String DEFAULT_ORIGIN = "https://conflua.preflite.cn";
    static final String MODE_LAN = "lan";
    static final String MODE_GATE = "gate";

    private static final Pattern NUMERIC_HOST_END = Pattern.compile("(?:^|\\.)(?:[0-9]+|0x[0-9a-f]*)\\.?$", Pattern.CASE_INSENSITIVE);
    private static final Pattern IPV4 = Pattern.compile("(?:0|[1-9][0-9]{0,2})(?:\\.(?:0|[1-9][0-9]{0,2})){3}");
    private static final Pattern AUTHORITY = Pattern.compile("(\\[[a-fA-F0-9:.]+\\]|[^:@%\\[\\]\\\\]+)(?::([0-9]{1,5}))?");
    private static final Pattern INSTANCE_ID = Pattern.compile("^[a-zA-Z0-9_-]{4,32}$");

    enum Navigation {
        GATE,
        EXTERNAL,
        BLOCKED
    }

    static final class ParsedHost {
        final String mode;
        final String origin;
        final String instanceId;

        ParsedHost(String mode, String origin, String instanceId) {
            this.mode = mode;
            this.origin = origin;
            this.instanceId = instanceId;
        }

        boolean isDevice() {
            return MODE_LAN.equals(mode) || (instanceId != null && !instanceId.isEmpty());
        }

        String entryUrl() {
            if (MODE_GATE.equals(mode) && instanceId != null) {
                return origin + "/remote/pair?instance=" + instanceId;
            }
            return origin;
        }

        String hostKey() {
            if (MODE_GATE.equals(mode) && instanceId != null) {
                return origin + "#" + instanceId;
            }
            return origin;
        }

        String defaultLabel() {
            if (instanceId != null && !instanceId.isEmpty()) {
                return instanceId;
            }
            URI uri = URI.create(origin);
            String host = uri.getHost();
            if (host == null || host.isEmpty()) {
                return origin;
            }
            int port = uri.getPort();
            return port > 0 ? host + ":" + port : host;
        }

        @Override
        public boolean equals(Object other) {
            if (this == other) return true;
            if (!(other instanceof ParsedHost that)) return false;
            return Objects.equals(mode, that.mode)
                && Objects.equals(origin, that.origin)
                && Objects.equals(instanceId, that.instanceId);
        }

        @Override
        public int hashCode() {
            return Objects.hash(mode, origin, instanceId);
        }
    }

    private GateUrlPolicy() {}

    static String normalize(String value) {
        URI url = parseWebUrl(value == null ? null : value.trim());
        if (url == null || url.getRawQuery() != null || url.getRawFragment() != null) {
            return null;
        }
        if (!url.getRawPath().isEmpty() && !"/".equals(url.getRawPath())) {
            return null;
        }
        return originOf(url);
    }

    static String normalizeGateOrigin(String value) {
        String normalized = normalize(value);
        if (normalized == null || !normalized.startsWith("https://")) {
            return null;
        }
        return normalized;
    }

    static boolean isValidInstanceId(String value) {
        return value != null && INSTANCE_ID.matcher(value).matches();
    }

    static ParsedHost parseHostInput(String value) {
        return parseHostInput(value, DEFAULT_ORIGIN);
    }

    static ParsedHost parseHostInput(String value, String defaultGateOrigin) {
        if (value == null) {
            return null;
        }
        String trimmed = value.trim();
        if (trimmed.isEmpty()) {
            return null;
        }
        // Bare instance ID binds automatically to the configured public Gate origin.
        if (isValidInstanceId(trimmed) && !trimmed.contains("://") && !trimmed.contains(".")) {
            String gateOrigin = normalizeGateOrigin(defaultGateOrigin);
            if (gateOrigin == null) {
                gateOrigin = DEFAULT_ORIGIN;
            }
            return new ParsedHost(MODE_GATE, gateOrigin, trimmed);
        }

        URI url = parseWebUrl(trimmed);
        if (url == null) {
            return null;
        }
        String fragment = url.getRawFragment();
        if (fragment != null && !fragment.isEmpty()) {
            return null;
        }
        String origin = originOf(url);
        if (origin == null) {
            return null;
        }
        String path = url.getRawPath() == null ? "" : url.getRawPath();
        String query = url.getRawQuery();
        boolean cleartextLan = origin.startsWith("http://");

        if (cleartextLan) {
            if (query != null && !query.isEmpty()) {
                return null;
            }
            if (!isAllowedLanPath(path)) {
                return null;
            }
            return new ParsedHost(MODE_LAN, origin, null);
        }

        if (query != null && !query.isEmpty()) {
            if (!isAllowedGateQueryPath(path)) {
                return null;
            }
            String instanceId = extractInstanceId(query);
            if (instanceId == null) {
                return null;
            }
            return new ParsedHost(MODE_GATE, origin, instanceId);
        }

        if (!isAllowedHttpsPath(path)) {
            return null;
        }
        if (isLocalNetworkOrigin(origin) && isStaticLanPath(path)) {
            return new ParsedHost(MODE_LAN, origin, null);
        }
        return new ParsedHost(MODE_GATE, origin, null);
    }

    static boolean isPrivateLanOrigin(String origin) {
        String normalized = normalize(origin);
        return normalized != null && normalized.startsWith("http://");
    }

    static boolean isLocalNetworkOrigin(String origin) {
        String normalized = normalize(origin);
        return normalized != null && isLanHost(URI.create(normalized).getHost());
    }

    static String configuredOrigin(String value) {
        String origin = normalize(value);
        return origin == null ? DEFAULT_ORIGIN : origin;
    }

    static Navigation classify(String value, String gateOrigin) {
        URI url = parseWebUrl(value);
        if (url == null) {
            return Navigation.BLOCKED;
        }
        String origin = originOf(url);
        if (origin == null) return Navigation.BLOCKED;
        if (origin.equals(gateOrigin)) return Navigation.GATE;
        return origin.startsWith("https://") ? Navigation.EXTERNAL : Navigation.BLOCKED;
    }

    private static boolean isAllowedLanPath(String path) {
        return path.isEmpty() || "/".equals(path) || isStaticLanPath(path);
    }

    private static boolean isStaticLanPath(String path) {
        return "/static".equals(path) || "/static/".equals(path);
    }

    private static boolean isAllowedHttpsPath(String path) {
        return path.isEmpty()
            || "/".equals(path)
            || "/static".equals(path)
            || "/static/".equals(path)
            || "/remote".equals(path)
            || "/remote/".equals(path)
            || "/remote/picker".equals(path)
            || "/remote/picker/".equals(path);
    }

    private static boolean isAllowedGateQueryPath(String path) {
        return isAllowedHttpsPath(path)
            || "/remote/pair".equals(path)
            || "/remote/pair/".equals(path)
            || "/static/remote/pair".equals(path)
            || "/static/remote/pair/".equals(path);
    }

    private static String extractInstanceId(String rawQuery) {
        String found = null;
        for (String pair : rawQuery.split("&")) {
            if (pair.isEmpty()) {
                continue;
            }
            int eq = pair.indexOf('=');
            String rawKey = eq >= 0 ? pair.substring(0, eq) : pair;
            String rawVal = eq >= 0 ? pair.substring(eq + 1) : "";
            String key;
            String val;
            try {
                key = URLDecoder.decode(rawKey, StandardCharsets.UTF_8);
                val = URLDecoder.decode(rawVal, StandardCharsets.UTF_8).trim();
            } catch (IllegalArgumentException invalidEncoding) {
                return null;
            }
            if ("instance".equals(key)) {
                if (!isValidInstanceId(val)) {
                    return null;
                }
                if (found != null && !found.equals(val)) {
                    return null;
                }
                found = val;
            }
        }
        return found;
    }

    private static URI parseWebUrl(String value) {
        if (value == null) {
            return null;
        }
        try {
            URI url = new URI(value);
            String scheme = url.getScheme();
            if ((!"https".equalsIgnoreCase(scheme) && !"http".equalsIgnoreCase(scheme)) || url.getRawAuthority() == null) {
                return null;
            }
            return url;
        } catch (URISyntaxException error) {
            return null;
        }
    }

    private static String originOf(URI url) {
        Matcher authority = AUTHORITY.matcher(url.getRawAuthority());
        if (!authority.matches()) return null;
        String host = authority.group(1);
        if (host.startsWith("[")) {
            host = normalizeIpv6(host);
            if (host == null) return null;
        } else {
            try {
                host = IDN.toASCII(host, IDN.USE_STD3_ASCII_RULES).toLowerCase(Locale.ROOT);
            } catch (IllegalArgumentException invalidName) {
                return null;
            }
            if (host.isEmpty() || host.equals(".") || host.endsWith("..")) return null;
            if (NUMERIC_HOST_END.matcher(host).find() && !isIpv4(host)) return null;
            if (host.endsWith(".")) host = host.substring(0, host.length() - 1);
            if (host.length() > 253) return null;
        }
        boolean tls = "https".equalsIgnoreCase(url.getScheme());
        if (!tls && !isLanHost(host)) return null;
        int defaultPort = tls ? 443 : 80;
        int port = authority.group(2) == null ? defaultPort : Integer.parseInt(authority.group(2));
        if (port < 1 || port > 65535) return null;
        return (tls ? "https://" : "http://") + host + (port == defaultPort ? "" : ":" + port);
    }

    private static boolean isIpv4(String host) {
        if (!IPV4.matcher(host).matches()) return false;
        for (String octet : host.split("\\.")) {
            if (Integer.parseInt(octet) > 255) return false;
        }
        return true;
    }

    private static boolean isLanHost(String host) {
        if (host.startsWith("[")) {
            if (host.equals("[::1]")) return true;
            int colon = host.indexOf(':');
            if (colon == 1) return false;
            int prefix = Integer.parseInt(host.substring(1, colon), 16);
            return (prefix & 0xfe00) == 0xfc00 || (prefix & 0xffc0) == 0xfe80;
        }
        if (isIpv4(host)) {
            String[] octets = host.split("\\.");
            int first = Integer.parseInt(octets[0]);
            int second = Integer.parseInt(octets[1]);
            return first == 10 || first == 127 || (first == 172 && second >= 16 && second <= 31) || (first == 192 && second == 168);
        }
        return host.equals("localhost") || host.endsWith(".local");
    }

    private static String normalizeIpv6(String host) {
        String literal = host.substring(1, host.length() - 1);
        int lastColon = literal.lastIndexOf(':');
        if (lastColon < 0) return null;
        String tail = literal.substring(lastColon + 1);
        if (tail.contains(".")) {
            if (!isIpv4(tail)) return null;
            String[] bytes = tail.split("\\.");
            int high = Integer.parseInt(bytes[0]) * 256 + Integer.parseInt(bytes[1]);
            int low = Integer.parseInt(bytes[2]) * 256 + Integer.parseInt(bytes[3]);
            literal = literal.substring(0, lastColon + 1) + Integer.toHexString(high) + ":" + Integer.toHexString(low);
        }

        int[] groups = new int[8];
        int compression = literal.indexOf("::");
        if (compression < 0) {
            if (fillIpv6Groups(groups, literal, 0) != 8) return null;
        } else {
            int prefixLength = fillIpv6Groups(groups, literal.substring(0, compression), 0);
            String suffix = literal.substring(compression + 2);
            if (prefixLength < 0 || prefixLength >= groups.length) return null;
            if (!suffix.isEmpty()) {
                int start = groups.length - suffix.split(":", -1).length;
                if (start <= prefixLength || fillIpv6Groups(groups, suffix, start) < 0) return null;
            }
        }

        int longestStart = -1;
        int longestLength = 1;
        int index = 0;
        while (index < groups.length) {
            if (groups[index] != 0) {
                index++;
                continue;
            }
            int start = index;
            while (index < groups.length && groups[index] == 0) {
                index++;
            }
            if (index - start > longestLength) {
                longestStart = start;
                longestLength = index - start;
            }
        }

        StringBuilder result = new StringBuilder("[");
        for (index = 0; index < groups.length;) {
            if (index == longestStart) {
                result.append("::");
                index += longestLength;
            } else {
                if (index > 0 && result.charAt(result.length() - 1) != ':') {
                    result.append(':');
                }
                result.append(Integer.toHexString(groups[index++]));
            }
        }
        return result.append(']').toString();
    }

    private static int fillIpv6Groups(int[] groups, String part, int start) {
        if (!part.isEmpty()) {
            for (String group : part.split(":", -1)) {
                if (start >= groups.length || !group.matches("[a-fA-F0-9]{1,4}")) return -1;
                groups[start++] = Integer.parseInt(group, 16);
            }
        }
        return start;
    }
}
