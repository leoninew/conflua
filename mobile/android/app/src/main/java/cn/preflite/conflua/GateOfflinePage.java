package cn.preflite.conflua;

import android.annotation.SuppressLint;
import android.content.Context;
import android.net.Uri;
import android.webkit.WebResourceRequest;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import java.util.function.BiConsumer;
import java.util.function.Consumer;

final class GateOfflinePage extends WebView {

    private static final String PAGE_URL = "file:///android_asset/public/index.html";
    private boolean pageReady;

    @SuppressLint("SetJavaScriptEnabled")
    GateOfflinePage(
        Context context,
        ServerProfiles profiles,
        String mode,
        String reason,
        boolean permissionDenied,
        String appVersion,
        BiConsumer<String, Uri> action
    ) {
        super(context);
        getSettings().setJavaScriptEnabled(true);
        getSettings().setAllowFileAccess(false);
        getSettings().setAllowContentAccess(false);
        getSettings().setBlockNetworkLoads(true);
        setWebViewClient(new WebViewClient() {
            @Override
            public void onPageFinished(WebView view, String url) {
                if (PAGE_URL.equals(url)) {
                    pageReady = true;
                    String payload = buildInitPayload(profiles, mode, reason, permissionDenied, appVersion);
                    view.evaluateJavascript("window.showGatewayPanel(" + payload + ")", null);
                }
            }

            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                Uri url = request.getUrl();
                if (request.isForMainFrame()
                    && PAGE_URL.equals(view.getUrl())
                    && "https".equals(url.getScheme())
                    && "conflua-settings.invalid".equals(url.getAuthority())) {
                    view.post(() -> action.accept(url.getPath(), url));
                }
                return true;
            }
        });
        loadUrl(PAGE_URL);
    }

    void showProfiles(ServerProfiles profiles) {
        if (!pageReady) return;
        evaluateJavascript(
            "window.updateGatewayState("
                + profiles.listJson() + ","
                + SimpleJson.quote(profiles.activeGatewayId())
                + ")",
            null
        );
    }

    void applyAppearance(String theme, String locale) {
        if (!pageReady) return;
        evaluateJavascript(
            "window.applyAppearance(" + SimpleJson.quote(theme) + "," + SimpleJson.quote(locale) + ")",
            null
        );
    }

    void showInvalidGateway(boolean pairingLink) {
        if (!pageReady) return;
        evaluateJavascript("window.showInvalidGateway(" + pairingLink + ")", null);
    }

    void showSwitchPending(String gatewayId) {
        if (!pageReady) return;
        evaluateJavascript("window.setGatewaySwitching(" + SimpleJson.quote(gatewayId) + ")", null);
    }

    void showSwitchError(String gatewayId, String origin, String message) {
        if (!pageReady) return;
        evaluateJavascript(
            "window.showGatewaySwitchError("
                + SimpleJson.quote(gatewayId) + ","
                + SimpleJson.quote(origin) + ","
                + SimpleJson.quote(message)
                + ")",
            null
        );
    }

    void handleBack(Consumer<Boolean> onResult) {
        if (!pageReady) {
            onResult.accept(false);
            return;
        }
        evaluateJavascript(
            "typeof window.__confluaPanelBack === 'function' ? window.__confluaPanelBack() : false",
            result -> onResult.accept("true".equals(result))
        );
    }

    private static String buildInitPayload(
        ServerProfiles profiles,
        String mode,
        String reason,
        boolean permissionDenied,
        String appVersion
    ) {
        return "{"
            + "\"mode\":" + SimpleJson.quote(mode) + ","
            + "\"reason\":" + SimpleJson.quote(reason) + ","
            + "\"permissionDenied\":" + permissionDenied + ","
            + "\"appVersion\":" + SimpleJson.quote(appVersion) + ","
            + "\"theme\":" + SimpleJson.quote(profiles.theme()) + ","
            + "\"locale\":" + SimpleJson.quote(profiles.locale()) + ","
            + "\"defaultGatewayOrigin\":" + SimpleJson.quote(GateUrlPolicy.DEFAULT_ORIGIN) + ","
            + "\"activeGatewayId\":" + SimpleJson.quote(profiles.activeGatewayId()) + ","
            + "\"activeOrigin\":" + SimpleJson.quote(profiles.activeOrigin()) + ","
            + "\"activeLabel\":" + SimpleJson.quote(profiles.activeLabel()) + ","
            + "\"gateways\":" + profiles.listJson()
            + "}";
    }
}
