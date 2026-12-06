package cn.preflite.conflua;

import java.net.URI;
import java.net.URISyntaxException;
import java.util.Locale;
import java.util.regex.Pattern;

final class GateUrlPolicy {

    static final String DEFAULT_ORIGIN = "https://conflua.preflite.cn";
    private static final Pattern NUMERIC_HOST_END = Pattern.compile("(?:^|\\.)(?:[0-9]+|0x[0-9a-f]*)\\.?$", Pattern.CASE_INSENSITIVE);
    private static final Pattern IPV4 = Pattern.compile("(?:0|[1-9][0-9]{0,2})(?:\\.(?:0|[1-9][0-9]{0,2})){3}");

    enum Navigation {
        GATE,
        EXTERNAL,
        BLOCKED
    }

    private GateUrlPolicy() {}

    static String normalize(String value) {
        URI url = parseWebUrl(value == null ? null : value.trim());
        if (url == null || !"https".equalsIgnoreCase(url.getScheme()) || url.getRawQuery() != null || url.getRawFragment() != null) {
            return null;
        }
        if (!url.getRawPath().isEmpty() && !"/".equals(url.getRawPath())) {
            return null;
        }
        String host = url.getHost().toLowerCase(Locale.ROOT);
        if (host.startsWith("[")) {
            host = normalizeIpv6(host);
        }
        int port = url.getPort();
        return "https://" + host + (port == -1 || port == 443 ? "" : ":" + port);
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
        String origin = normalize(url.getScheme() + "://" + url.getRawAuthority());
        return origin != null && origin.equals(gateOrigin) ? Navigation.GATE : Navigation.EXTERNAL;
    }

    private static URI parseWebUrl(String value) {
        if (value == null) {
            return null;
        }
        try {
            URI url = new URI(value);
            String scheme = url.getScheme();
            String host = url.getHost();
            if ((!"https".equalsIgnoreCase(scheme) && !"http".equalsIgnoreCase(scheme)) || host == null ||
                url.getRawUserInfo() != null || url.getRawAuthority().endsWith(":") || url.getPort() == 0 || url.getPort() > 65535 ||
                host.contains("%")) {
                return null;
            }
            if (NUMERIC_HOST_END.matcher(host).find() && !IPV4.matcher(host).matches()) {
                return null;
            }
            return url;
        } catch (URISyntaxException error) {
            return null;
        }
    }

    private static String normalizeIpv6(String host) {
        String literal = host.substring(1, host.length() - 1);
        int lastColon = literal.lastIndexOf(':');
        String tail = literal.substring(lastColon + 1);
        if (tail.contains(".")) {
            String[] bytes = tail.split("\\.");
            int high = Integer.parseInt(bytes[0]) * 256 + Integer.parseInt(bytes[1]);
            int low = Integer.parseInt(bytes[2]) * 256 + Integer.parseInt(bytes[3]);
            literal = literal.substring(0, lastColon + 1) + Integer.toHexString(high) + ":" + Integer.toHexString(low);
        }

        int[] groups = new int[8];
        int compression = literal.indexOf("::");
        if (compression < 0) {
            fillIpv6Groups(groups, literal, 0);
        } else {
            fillIpv6Groups(groups, literal.substring(0, compression), 0);
            String suffix = literal.substring(compression + 2);
            if (!suffix.isEmpty()) {
                fillIpv6Groups(groups, suffix, groups.length - suffix.split(":").length);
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

    private static void fillIpv6Groups(int[] groups, String part, int start) {
        if (!part.isEmpty()) {
            for (String group : part.split(":")) {
                groups[start++] = Integer.parseInt(group, 16);
            }
        }
    }
}
