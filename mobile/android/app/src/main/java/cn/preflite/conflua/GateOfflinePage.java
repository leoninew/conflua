package cn.preflite.conflua;

import android.annotation.SuppressLint;
import android.content.Context;
import android.net.Uri;
import android.webkit.WebResourceRequest;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import java.util.function.BiConsumer;
import org.json.JSONArray;
import org.json.JSONObject;

final class GateOfflinePage extends WebView {

    private static final String PAGE_URL = "file:///android_asset/public/index.html";

    @SuppressLint("SetJavaScriptEnabled")
    GateOfflinePage(Context context, String gateOrigin, String reason, ServerProfiles profiles, BiConsumer<String, Uri> action) {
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
                        "window.showSwitcher(" + JSONObject.quote(gateOrigin) + "," + (reason == null ? "null" : JSONObject.quote(reason)) + "," + profiles.list() + ")",
                        null
                    );
                }
            }

            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                Uri url = request.getUrl();
                if (request.isForMainFrame() && PAGE_URL.equals(view.getUrl()) &&
                    "https".equals(url.getScheme()) && "conflua-settings.invalid".equals(url.getAuthority())) {
                    view.post(() -> action.accept(url.getPath(), url));
                }
                return true;
            }
        });
        loadUrl(PAGE_URL);
    }

    void showProfiles(JSONArray profiles) {
        evaluateJavascript("window.showProfiles(" + profiles + ")", null);
    }

    void showInvalidOrigin() {
        evaluateJavascript("window.showInvalidGateOrigin()", null);
    }
}
