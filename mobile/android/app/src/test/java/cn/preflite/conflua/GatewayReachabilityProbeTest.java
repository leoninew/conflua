package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.InetAddress;
import java.net.Proxy;
import java.net.ServerSocket;
import java.net.Socket;
import java.net.SocketTimeoutException;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.atomic.AtomicBoolean;
import javax.net.ssl.SSLException;
import org.junit.Test;

public final class GatewayReachabilityProbeTest {

    private static final class StubHttpURLConnection extends HttpURLConnection {
        private final int status;
        private final IOException failure;
        boolean disconnected;

        StubHttpURLConnection(URL url, int status, IOException failure) {
            super(url);
            this.status = status;
            this.failure = failure;
        }

        @Override
        public int getResponseCode() throws IOException {
            if (failure != null) {
                throw failure;
            }
            return status;
        }

        @Override
        public void disconnect() {
            disconnected = true;
        }

        @Override
        public boolean usingProxy() {
            return false;
        }

        @Override
        public void connect() {}
    }

    @Test
    public void rejectsInvalidOriginsWithoutOpeningNetwork() {
        AtomicBoolean opened = new AtomicBoolean(false);
        GatewayReachabilityProbe probe = new GatewayReachabilityProbe(
            url -> {
                opened.set(true);
                throw new AssertionError("Should not open network for invalid origin");
            },
            1000,
            1000
        );

        GatewayReachabilityProbe.Result publicHttp = probe.probe("http://example.com:9082");
        assertFalse(publicHttp.reachable);
        assertEquals(GatewayReachabilityProbe.ERROR_INVALID_ADDRESS, publicHttp.errorCode);

        GatewayReachabilityProbe.Result pairing = probe.probe("https://conflua.preflite.cn/remote/pair?instance=work01");
        assertFalse(pairing.reachable);
        assertEquals(GatewayReachabilityProbe.ERROR_INVALID_ADDRESS, pairing.errorCode);
        assertFalse(opened.get());
    }

    @Test
    public void treatsHttpBelow500AsReachableAndDisablesRedirects() throws Exception {
        final StubHttpURLConnection[] captured = new StubHttpURLConnection[1];
        GatewayReachabilityProbe probe = new GatewayReachabilityProbe(
            url -> {
                captured[0] = new StubHttpURLConnection(url, 302, null);
                return captured[0];
            },
            2000,
            2000
        );

        GatewayReachabilityProbe.Result redirect = probe.probe("http://192.168.1.20:9082/static/");
        assertTrue(redirect.reachable);
        assertNull(redirect.errorCode);
        assertEquals(302, redirect.statusCode);
        assertFalse(captured[0].getInstanceFollowRedirects());
        assertTrue(captured[0].disconnected);
        assertEquals("http://192.168.1.20:9082/", captured[0].getURL().toString());
    }

    @Test
    public void failsOnHttp5xxTimeoutSslAndNetworkErrors() {
        GatewayReachabilityProbe http502 = new GatewayReachabilityProbe(
            url -> new StubHttpURLConnection(url, 502, null),
            1000,
            1000
        );
        GatewayReachabilityProbe.Result r502 = http502.probe("https://conflua.preflite.cn");
        assertFalse(r502.reachable);
        assertEquals(GatewayReachabilityProbe.ERROR_HTTP, r502.errorCode);
        assertEquals(502, r502.statusCode);

        GatewayReachabilityProbe timeoutProbe = new GatewayReachabilityProbe(
            url -> new StubHttpURLConnection(url, 0, new SocketTimeoutException("connect timed out")),
            1000,
            1000
        );
        GatewayReachabilityProbe.Result rTimeout = timeoutProbe.probe("https://conflua.preflite.cn");
        assertFalse(rTimeout.reachable);
        assertEquals(GatewayReachabilityProbe.ERROR_TIMEOUT, rTimeout.errorCode);

        GatewayReachabilityProbe sslProbe = new GatewayReachabilityProbe(
            url -> new StubHttpURLConnection(url, 0, new SSLException("certificate rejected")),
            1000,
            1000
        );
        GatewayReachabilityProbe.Result rSsl = sslProbe.probe("https://conflua.preflite.cn");
        assertFalse(rSsl.reachable);
        assertEquals(GatewayReachabilityProbe.ERROR_SSL, rSsl.errorCode);

        GatewayReachabilityProbe ioProbe = new GatewayReachabilityProbe(
            url -> new StubHttpURLConnection(url, 0, new IOException("connection refused")),
            1000,
            1000
        );
        GatewayReachabilityProbe.Result rIo = ioProbe.probe("http://127.0.0.1:9082");
        assertFalse(rIo.reachable);
        assertEquals(GatewayReachabilityProbe.ERROR_UNREACHABLE, rIo.errorCode);
    }

    @Test
    public void probesLiveLoopbackServerAndDetectsClosedPort() throws Exception {
        try (ServerSocket server = new ServerSocket(0, 4, InetAddress.getByName("127.0.0.1"))) {
            int port = server.getLocalPort();
            Thread responder = new Thread(() -> {
                try (Socket client = server.accept()) {
                    BufferedReader reader = new BufferedReader(
                        new InputStreamReader(client.getInputStream(), StandardCharsets.US_ASCII)
                    );
                    String line;
                    while ((line = reader.readLine()) != null && !line.isEmpty()) {
                        // Drain request headers before responding so Windows does not send TCP RST.
                    }
                    OutputStream out = client.getOutputStream();
                    out.write(
                        ("HTTP/1.1 302 Found\r\nLocation: /static/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                            .getBytes(StandardCharsets.US_ASCII)
                    );
                    out.flush();
                } catch (IOException ignored) {
                    // Server closed during cleanup.
                }
            });
            responder.setDaemon(true);
            responder.start();

            GatewayReachabilityProbe probe = new GatewayReachabilityProbe();
            GatewayReachabilityProbe.Result ok = probe.probe("http://127.0.0.1:" + port);
            assertTrue("Expected reachable, got error=" + ok.errorCode + " detail=" + ok.detail, ok.reachable);
            assertEquals(302, ok.statusCode);
        }

        int unusedPort;
        try (ServerSocket socket = new ServerSocket(0, 1, InetAddress.getByName("127.0.0.1"))) {
            unusedPort = socket.getLocalPort();
        }
        GatewayReachabilityProbe fastProbe = new GatewayReachabilityProbe(
            url -> (HttpURLConnection) url.openConnection(Proxy.NO_PROXY),
            1500,
            1500
        );
        GatewayReachabilityProbe.Result down = fastProbe.probe("http://127.0.0.1:" + unusedPort);
        assertFalse(down.reachable);
        assertEquals(GatewayReachabilityProbe.ERROR_UNREACHABLE, down.errorCode);
    }

    @Test
    public void formatsSafeSwitchResultEventDetailJson() {
        String detail = MainActivity.buildSwitchResultDetailJson(
            "gw-switch-3",
            "id-1",
            "http://192.168.1.20:9082",
            false,
            GatewayReachabilityProbe.ERROR_TIMEOUT,
            "目标网关超时 <script>",
            "{\"apiVersion\":3}"
        );
        assertTrue(detail.contains("\"requestId\":\"gw-switch-3\""));
        assertTrue(detail.contains("\"id\":\"id-1\""));
        assertTrue(detail.contains("\"origin\":\"http://192.168.1.20:9082\""));
        assertTrue(detail.contains("\"ok\":false"));
        assertTrue(detail.contains("\"error\":\"gateway_timeout\""));
        assertTrue(detail.contains("\\u003cscript\\u003e"));
        assertTrue(detail.contains("\"shellInfo\":{\"apiVersion\":3}"));
    }
}
