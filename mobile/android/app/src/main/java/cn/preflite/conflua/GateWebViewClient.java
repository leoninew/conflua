package cn.preflite.conflua;

import android.graphics.Bitmap;
import android.net.Uri;
import android.net.http.SslError;
import android.webkit.SslErrorHandler;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebView;
import com.getcapacitor.Bridge;
import com.getcapacitor.BridgeWebViewClient;
import java.io.ByteArrayInputStream;
import java.util.Collections;
import java.util.function.Consumer;

final class GateWebViewClient extends BridgeWebViewClient {

    interface ErrorListener {
        void onError(String url, String errorCode, String reason);
    }

    private final String gateOrigin;
    private final Consumer<Uri> openExternal;
    private final ErrorListener errorListener;
    private final Consumer<String> onPageStartedCallback;
    private final Consumer<String> onPageFinishedCallback;
    private String pendingPageUrl;

    GateWebViewClient(
        Bridge bridge,
        String gateOrigin,
        Consumer<Uri> openExternal,
        ErrorListener errorListener,
        Consumer<String> onPageStartedCallback,
        Consumer<String> onPageFinishedCallback
    ) {
        super(bridge);
        this.gateOrigin = gateOrigin;
        this.openExternal = openExternal;
        this.errorListener = errorListener;
        this.onPageStartedCallback = onPageStartedCallback;
        this.onPageFinishedCallback = onPageFinishedCallback;
    }

    @Override
    public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
        GateUrlPolicy.Navigation target = GateUrlPolicy.classify(request.getUrl().toString(), gateOrigin);
        if (target == GateUrlPolicy.Navigation.BLOCKED || (request.isForMainFrame() && target != GateUrlPolicy.Navigation.GATE)) {
            return new WebResourceResponse("text/plain", "UTF-8", 403, "Forbidden", Collections.emptyMap(), new ByteArrayInputStream(new byte[0]));
        }
        return null;
    }

    @Override
    public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
        Uri url = request.getUrl();
        return switch (GateUrlPolicy.classify(url.toString(), gateOrigin)) {
            case GATE -> super.shouldOverrideUrlLoading(view, request);
            case EXTERNAL -> {
                if (request.isForMainFrame()) {
                    openExternal.accept(url);
                }
                yield true;
            }
            case BLOCKED -> true;
        };
    }

    @Override
    public void onPageStarted(WebView view, String url, Bitmap favicon) {
        pendingPageUrl = url;
        if (onPageStartedCallback != null && GateUrlPolicy.classify(url, gateOrigin) == GateUrlPolicy.Navigation.GATE) {
            onPageStartedCallback.accept(url);
        }
        super.onPageStarted(view, url, favicon);
    }

    @Override
    public void onPageFinished(WebView view, String url) {
        if (url != null && url.equals(pendingPageUrl)) {
            pendingPageUrl = null;
        }
        if (onPageFinishedCallback != null) {
            onPageFinishedCallback.accept(url);
        }
        super.onPageFinished(view, url);
    }

    @Override
    public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError error) {
        super.onReceivedError(view, request, error);
        if (request.isForMainFrame()) {
            String reason = view.getContext().getString(R.string.gate_network_error, error.getDescription());
            showGateError(request.getUrl().toString(), "network_error", reason);
        }
    }

    @Override
    public void onReceivedHttpError(WebView view, WebResourceRequest request, WebResourceResponse response) {
        super.onReceivedHttpError(view, request, response);
        if (request.isForMainFrame()) {
            String reason = view.getContext().getString(R.string.gate_http_error, response.getStatusCode());
            showGateError(request.getUrl().toString(), "http_error", reason);
        }
    }

    @Override
    public void onReceivedSslError(WebView view, SslErrorHandler handler, SslError error) {
        handler.cancel();
        String url = error.getUrl();
        if (url != null && url.equals(pendingPageUrl)) {
            showGateError(url, "ssl_error", view.getContext().getString(R.string.gate_certificate_error));
        }
    }

    private void showGateError(String url, String errorCode, String reason) {
        if (GateUrlPolicy.classify(url, gateOrigin) == GateUrlPolicy.Navigation.GATE) {
            errorListener.onError(url, errorCode, reason);
        }
    }
}
