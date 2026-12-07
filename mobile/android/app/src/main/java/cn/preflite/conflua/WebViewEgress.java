package cn.preflite.conflua;

import androidx.webkit.ProxyConfig;
import androidx.webkit.ProxyController;
import java.io.IOException;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.Executor;

final class WebViewEgress {
    private static final byte[] FORBIDDEN = "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".getBytes(StandardCharsets.US_ASCII);
    private static ServerSocket denialEndpoint;

    private WebViewEgress() {}

    static synchronized void configure(String origin, Executor mainThread, Runnable ready) throws IOException {
        if (denialEndpoint == null) {
            ServerSocket socket = new ServerSocket(0, 8, InetAddress.getByName("127.0.0.1"));
            Thread responder = new Thread(() -> denyConnections(socket), "webview-denied-requests");
            responder.setDaemon(true);
            responder.start();
            denialEndpoint = socket;
        }
        ProxyConfig.Builder policy = new ProxyConfig.Builder()
            .addProxyRule("127.0.0.1:" + denialEndpoint.getLocalPort())
            .removeImplicitRules().addBypassRule("https://*").addBypassRule("wss://*");
        if (GateUrlPolicy.isPrivateLanOrigin(origin)) {
            URI lan = URI.create(origin);
            String authority = lan.getHost() + ":" + (lan.getPort() < 0 ? 80 : lan.getPort());
            policy.addBypassRule("http://" + authority).addBypassRule("ws://" + authority);
        }
        ProxyController.getInstance().setProxyOverride(policy.build(), mainThread, ready);
    }

    private static void denyConnections(ServerSocket server) {
        while (!server.isClosed()) {
            try (Socket client = server.accept()) {
                client.getOutputStream().write(FORBIDDEN);
            } catch (IOException disconnected) {
                if (server.isClosed()) return;
            }
        }
    }
}
