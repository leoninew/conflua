package cn.preflite.conflua;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.Proxy;
import java.net.SocketTimeoutException;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.Map;
import javax.net.ssl.SSLException;

final class GatewayReachabilityProbe {

    private static final int MAX_ACCESS_BODY_BYTES = 16_384;
    static final int DEFAULT_CONNECT_TIMEOUT_MS = 4_500;
    static final int DEFAULT_READ_TIMEOUT_MS = 4_500;
    static final int LAN_ACCESS_TIMEOUT_MS = 2_500;
    static final int GATE_ACCESS_TIMEOUT_MS = 4_000;

    static final String ERROR_INVALID_ADDRESS = "invalid_gateway_address";
    static final String ERROR_TIMEOUT = "gateway_timeout";
    static final String ERROR_SSL = "gateway_ssl_error";
    static final String ERROR_HTTP = "gateway_http_error";
    static final String ERROR_UNREACHABLE = "gateway_unreachable";
    static final String ERROR_PERMISSION_DENIED = "local_network_permission_denied";

    interface UrlOpener {
        HttpURLConnection open(URL url) throws IOException;
    }

    static final class Result {
        final boolean reachable;
        final String errorCode;
        final int statusCode;
        final String detail;
        final String serverDeviceId;
        final String label;
        final String authState;
        final boolean gateReachable;
        final boolean deviceOnline;

        private Result(boolean reachable, String errorCode, int statusCode, String detail) {
            this(reachable, errorCode, statusCode, detail, "", "", "unknown", reachable, reachable);
        }

        Result(
            boolean reachable,
            String errorCode,
            int statusCode,
            String detail,
            String serverDeviceId,
            String label,
            String authState,
            boolean gateReachable,
            boolean deviceOnline
        ) {
            this.reachable = reachable;
            this.errorCode = errorCode;
            this.statusCode = statusCode;
            this.detail = detail;
            this.serverDeviceId = serverDeviceId;
            this.label = label;
            this.authState = authState;
            this.gateReachable = gateReachable;
            this.deviceOnline = deviceOnline;
        }

        static Result ok(int statusCode) {
            return new Result(true, null, statusCode, null);
        }

        static Result failure(String errorCode, int statusCode, String detail) {
            return new Result(false, errorCode, statusCode, detail);
        }

        static Result accessFailure(String errorCode, int statusCode, String detail, boolean gateReachable) {
            return new Result(false, errorCode, statusCode, detail, "", "", "unknown", gateReachable, false);
        }
    }

    private final UrlOpener opener;
    private final int connectTimeoutMs;
    private final int readTimeoutMs;

    GatewayReachabilityProbe() {
        this(
            url -> "http".equalsIgnoreCase(url.getProtocol())
                ? (HttpURLConnection) url.openConnection(Proxy.NO_PROXY)
                : (HttpURLConnection) url.openConnection(),
            DEFAULT_CONNECT_TIMEOUT_MS,
            DEFAULT_READ_TIMEOUT_MS
        );
    }

    GatewayReachabilityProbe(UrlOpener opener, int connectTimeoutMs, int readTimeoutMs) {
        this.opener = opener;
        this.connectTimeoutMs = connectTimeoutMs;
        this.readTimeoutMs = readTimeoutMs;
    }

    Result probe(String rawOrigin) {
        String normalized = GateUrlPolicy.normalizeGatewayInput(rawOrigin);
        if (normalized == null) {
            return Result.failure(ERROR_INVALID_ADDRESS, 0, "Invalid gateway origin");
        }
        HttpURLConnection connection = null;
        try {
            URL url = new URL(normalized + "/");
            connection = opener.open(url);
            connection.setInstanceFollowRedirects(false);
            connection.setUseCaches(false);
            connection.setConnectTimeout(connectTimeoutMs);
            connection.setReadTimeout(readTimeoutMs);
            connection.setRequestMethod("GET");
            connection.setRequestProperty("Accept", "text/html,application/json;q=0.9,*/*;q=0.8");
            connection.setRequestProperty("Connection", "close");

            int status = connection.getResponseCode();
            if (status >= 100 && status < 500) {
                return Result.ok(status);
            }
            return Result.failure(ERROR_HTTP, status, "HTTP " + status);
        } catch (SocketTimeoutException timeout) {
            return Result.failure(ERROR_TIMEOUT, 0, safeDetail(timeout));
        } catch (SSLException sslError) {
            return Result.failure(ERROR_SSL, 0, safeDetail(sslError));
        } catch (IOException networkError) {
            return Result.failure(ERROR_UNREACHABLE, 0, safeDetail(networkError));
        } catch (RuntimeException unexpected) {
            return Result.failure(ERROR_UNREACHABLE, 0, safeDetail(unexpected));
        } finally {
            if (connection != null) {
                connection.disconnect();
            }
        }
    }

    Result probeLanAccess(String rawOrigin) {
        String origin = GateUrlPolicy.normalizeGatewayInput(rawOrigin);
        if (origin == null || !origin.startsWith("http://")) {
            return Result.failure(ERROR_INVALID_ADDRESS, 0, "Invalid LAN origin");
        }
        return probeAccess(origin + "/lan/access", LAN_ACCESS_TIMEOUT_MS, null, true);
    }

    Result probeGateAccess(String rawOrigin, String serverDeviceId) {
        String origin = GateUrlPolicy.normalizeGatewayInput(rawOrigin);
        if (origin == null || !origin.startsWith("https://") || !GateUrlPolicy.isValidServerDeviceId(serverDeviceId)) {
            return Result.failure(ERROR_INVALID_ADDRESS, 0, "Invalid gate address");
        }
        return probeAccess(origin + "/gate/access", GATE_ACCESS_TIMEOUT_MS, serverDeviceId, false);
    }

    private Result probeAccess(String target, int timeoutMs, String serverDeviceId, boolean lan) {
        HttpURLConnection connection = null;
        try {
            URL url = new URL(target);
            connection = opener.open(url);
            connection.setInstanceFollowRedirects(false);
            connection.setUseCaches(false);
            connection.setConnectTimeout(timeoutMs);
            connection.setReadTimeout(timeoutMs);
            connection.setRequestMethod("GET");
            connection.setRequestProperty("Accept", "application/json");
            connection.setRequestProperty("Connection", "close");
            if (serverDeviceId != null) {
                connection.setRequestProperty("X-Conflua-Device", serverDeviceId);
            }
            int status = connection.getResponseCode();
            if (status != HttpURLConnection.HTTP_OK) {
                return Result.accessFailure(ERROR_HTTP, status, "HTTP " + status, !lan);
            }
            Map<String, Object> payload = readAccessJsonBody(connection);
            if (payload == null) {
                return Result.accessFailure(ERROR_UNREACHABLE, status, "Invalid access response", !lan);
            }
            String state = stringValue(payload.get("state"));
            String resolvedServerDeviceId = stringValue(payload.get("serverDeviceId"));
            if (!isKnownAccessState(state)) {
                return Result.accessFailure(ERROR_UNREACHABLE, status, "Invalid access state", !lan);
            }
            if (lan && (!"lan".equals(payload.get("mode")) || !GateUrlPolicy.isValidServerDeviceId(resolvedServerDeviceId))) {
                return Result.accessFailure(ERROR_UNREACHABLE, status, "Invalid LAN identity", false);
            }
            if (!lan && !serverDeviceId.equals(resolvedServerDeviceId)) {
                return Result.accessFailure(ERROR_UNREACHABLE, status, "Invalid gate identity", true);
            }
            boolean online = !"offline".equals(state);
            return new Result(
                online,
                online ? null : ERROR_UNREACHABLE,
                status,
                online ? null : "Device offline",
                resolvedServerDeviceId,
                ServerProfiles.sanitizeLabel(stringValue(payload.get("label"))),
                ServerProfiles.normalizeAuthState(state),
                true,
                online
            );
        } catch (SocketTimeoutException timeout) {
            return Result.accessFailure(ERROR_TIMEOUT, 0, safeDetail(timeout), false);
        } catch (SSLException sslError) {
            return Result.accessFailure(ERROR_SSL, 0, safeDetail(sslError), false);
        } catch (IOException | RuntimeException failure) {
            return Result.accessFailure(ERROR_UNREACHABLE, 0, safeDetail(failure), false);
        } finally {
            if (connection != null) {
                connection.disconnect();
            }
        }
    }

    private static Map<String, Object> readAccessJsonBody(HttpURLConnection connection) throws IOException {
        try (InputStream input = connection.getInputStream()) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[2048];
            int total = 0;
            int read;
            while ((read = input.read(buffer)) != -1) {
                total += read;
                if (total > MAX_ACCESS_BODY_BYTES) {
                    return null;
                }
                out.write(buffer, 0, read);
            }
            if (out.size() == 0) {
                return null;
            }
            return SimpleJson.parseObject(new String(out.toByteArray(), StandardCharsets.UTF_8));
        }
    }

    private static boolean isKnownAccessState(String state) {
        return "authorized".equals(state)
            || "unpaired".equals(state)
            || "revoked".equals(state)
            || "offline".equals(state);
    }

    private static String stringValue(Object value) {
        return value instanceof String text ? text : "";
    }

    private static String safeDetail(Throwable error) {
        if (error == null) {
            return "";
        }
        String message = error.getMessage();
        if (message == null || message.trim().isEmpty()) {
            return error.getClass().getSimpleName();
        }
        return message.trim();
    }
}
