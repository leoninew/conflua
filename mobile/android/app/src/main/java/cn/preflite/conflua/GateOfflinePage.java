package cn.preflite.conflua;

import android.annotation.SuppressLint;
import android.content.Context;
import android.net.Uri;
import android.webkit.WebResourceRequest;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import java.util.function.Consumer;
import org.json.JSONObject;

final class GateOfflinePage extends WebView {

    private static final String PAGE_URL = "file:///android_asset/public/index.html";

    @SuppressLint("SetJavaScriptEnabled")
    GateOfflinePage(Context context, String gateOrigin, String reason, Runnable retry, Consumer<String> saveOrigin) {
        super(context);
        getSettings().setJavaScriptEnabled(true);
        getSettings().setAllowFileAccess(false);
        getSettings().setAllowContentAccess(false);
        getSettings().setBlockNetworkLoads(true);
        setWebViewClient(new WebViewClient() {
            @Override
            public void onPageFinished(WebView view, String url) {
                if (PAGE_URL.equals(url)) {
                    view.evaluateJavascript(
                        "window.showGateError(" + JSONObject.quote(gateOrigin) + "," + JSONObject.quote(reason) + ")",
                        null
                    );
                }
            }

            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                Uri url = request.getUrl();
                if (request.isForMainFrame() && PAGE_URL.equals(view.getUrl()) &&
                    "https".equals(url.getScheme()) && "conflua-settings.invalid".equals(url.getAuthority())) {
                    switch (url.getPath() == null ? "" : url.getPath()) {
                        case "/retry" -> view.post(retry);
                        case "/save" -> view.post(() -> saveOrigin.accept(url.getQueryParameter("origin")));
                        case "/restore" -> view.post(() -> saveOrigin.accept(GateUrlPolicy.DEFAULT_ORIGIN));
                        default -> {}
                    }
                }
                return true;
            }
        });
        loadUrl(PAGE_URL);
    }

    void showInvalidOrigin() {
        evaluateJavascript("window.showInvalidGateOrigin()", null);
    }
}
