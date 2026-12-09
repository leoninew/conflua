package cn.preflite.conflua;

import java.io.IOException;
import java.net.HttpURLConnection;
import java.net.Proxy;
import java.net.SocketTimeoutException;
import java.net.URL;
import javax.net.ssl.SSLException;

final class GatewayReachabilityProbe {

    static final int DEFAULT_CONNECT_TIMEOUT_MS = 4_500;
    static final int DEFAULT_READ_TIMEOUT_MS = 4_500;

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

        private Result(boolean reachable, String errorCode, int statusCode, String detail) {
            this.reachable = reachable;
            this.errorCode = errorCode;
            this.statusCode = statusCode;
            this.detail = detail;
        }

        static Result ok(int statusCode) {
            return new Result(true, null, statusCode, null);
        }

        static Result failure(String errorCode, int statusCode, String detail) {
            return new Result(false, errorCode, statusCode, detail);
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
