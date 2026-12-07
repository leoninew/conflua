package cn.preflite.conflua;

import android.Manifest;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.CookieManager;
import android.webkit.JavascriptInterface;
import android.webkit.WebHistoryItem;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.widget.Toast;
import androidx.activity.EdgeToEdge;
import androidx.activity.OnBackPressedCallback;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.webkit.WebViewCompat;
import androidx.webkit.WebViewFeature;
import com.getcapacitor.BridgeActivity;
import com.getcapacitor.CapConfig;
import com.getcapacitor.MessageHandler;
import java.io.IOException;
import java.util.Collections;
import org.json.JSONObject;

public class MainActivity extends BridgeActivity {

    private static final String PREFERENCES = "conflua_android";
    private static final long EXIT_WINDOW_MS = 2000;
    private static final String HANDLE_BACK =
        "typeof window.__confluaHandleBack === 'function' ? window.__confluaHandleBack() : false";

    private ServerProfiles profiles;
    private CookieManager profileCookies;
    private boolean networkReady;
    private String gateOrigin;
    private GateOfflinePage offlinePage;
    private String failedUrl;
    private long lastRootBackAt = -1;
    private boolean backInProgress;
    private final ActivityResultLauncher<String> localNetworkPermission = registerForActivityResult(
        new ActivityResultContracts.RequestPermission(), granted -> {
            if (granted) startServer();
            else showOfflinePage(gateOrigin, getString(R.string.local_network_permission_required));
        });

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        CookieManager.getInstance().setAcceptCookie(true);
        super.onCreate(savedInstanceState);
        EdgeToEdge.enable(this);
        getOnBackPressedDispatcher().addCallback(this, new OnBackPressedCallback(true) {
            @Override
            public void handleOnBackPressed() {
                handleSystemBack();
            }
        });
    }

    @Override
    protected void load() {
        profiles = new ServerProfiles(getSharedPreferences(PREFERENCES, MODE_PRIVATE));
        gateOrigin = profiles.activeOrigin();
        ServerWebView webView = findViewById(com.getcapacitor.android.R.id.webview);
        String profile = profiles.webViewProfile();
        boolean multiProfile = WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE);
        if (profile != null && multiProfile) WebViewCompat.setProfile(webView, profile);
        profileCookies = multiProfile ? WebViewCompat.getProfile(webView).getCookieManager() : CookieManager.getInstance();
        JSONObject systemBars = CapConfig.loadDefault(this).getPluginConfiguration("SystemBars").getConfigJSON();
        config = new CapConfig.Builder(this)
            .setServerUrl(gateOrigin)
            .setAllowMixedContent(false)
            .setResolveServiceWorkerRequests(false)
            .setPluginsConfiguration(new JSONObject(Collections.singletonMap("SystemBars", systemBars)))
            .create();
        super.load();
        webView.getSettings().setSupportMultipleWindows(false);
        webView.getSettings().setJavaScriptCanOpenWindowsAutomatically(false);
        webView.getSettings().setAllowFileAccess(false);
        webView.getSettings().setAllowContentAccess(false);
        webView.getSettings().setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        webView.removeJavascriptInterface("CapacitorCookiesAndroidInterface");
        MessageHandler.Interceptor plugins = bridge.getCallInterceptor("message");
        bridge.registerInterceptor("message", call -> {
            if ("SystemBars".equals(call.optString("pluginId"))) plugins.intercept(call);
        });
        webView.addJavascriptInterface(new ShellActions(), "__confluaAndroidShell");
        bridge.setWebViewClient(new GateWebViewClient(bridge, gateOrigin, this::openExternal, this::showOfflinePage));
        if ((profile != null && !multiProfile) || !WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT) ||
            !WebViewFeature.isFeatureSupported(WebViewFeature.PROXY_OVERRIDE)) {
            showOfflinePage(gateOrigin, getString(R.string.webview_update_required));
            return;
        }
        if (Build.VERSION.SDK_INT >= 37 && GateUrlPolicy.isLocalNetworkOrigin(gateOrigin) &&
            checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) != PackageManager.PERMISSION_GRANTED) {
            localNetworkPermission.launch(Manifest.permission.ACCESS_LOCAL_NETWORK);
        } else {
            startServer();
        }
    }

    private void startServer() {
        ServerWebView webView = (ServerWebView) bridge.getWebView();
        try {
            WebViewEgress.configure(gateOrigin, this::runOnUiThread, () -> {
                if (isFinishing() || isDestroyed()) return;
                networkReady = true;
                webView.start(gateOrigin);
            });
        } catch (IOException | IllegalArgumentException failure) {
            showOfflinePage(gateOrigin, getString(R.string.webview_policy_failed));
        }
    }

    private final class ShellActions {
        @JavascriptInterface
        public void openServerSwitcher() {
            runOnUiThread(() -> showPanel(null));
        }
    }

    private void flushCookies() {
        CookieManager defaults = CookieManager.getInstance();
        defaults.flush();
        if (profileCookies != null && defaults != profileCookies) profileCookies.flush();
    }

    @Override
    public void onPause() {
        super.onPause();
        flushCookies();
    }

    @Override
    public void onStop() {
        super.onStop();
        flushCookies();
    }

    @Override
    public void onDestroy() {
        dismissOfflinePage();
        super.onDestroy();
    }

    private void openExternal(Uri url) {
        try {
            startActivity(new Intent(Intent.ACTION_VIEW, url).addCategory(Intent.CATEGORY_BROWSABLE));
        } catch (ActivityNotFoundException error) {
            Toast.makeText(this, R.string.no_external_browser, Toast.LENGTH_SHORT).show();
        }
    }

    private void showOfflinePage(String url, String reason) {
        if (isFinishing() || isDestroyed()) return;
        if (offlinePage != null && failedUrl != null) return;
        dismissOfflinePage();
        failedUrl = url;
        bridge.getWebView().stopLoading();
        showPanel(reason);
    }

    private void showPanel(String reason) {
        if (offlinePage != null || isFinishing() || isDestroyed()) return;
        bridge.getWebView().setVisibility(View.INVISIBLE);
        offlinePage = new GateOfflinePage(this, gateOrigin, reason, profiles, this::panelAction);
        ViewGroup content = findViewById(android.R.id.content);
        content.addView(offlinePage, new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
    }

    private void dismissOfflinePage() {
        if (offlinePage == null) {
            return;
        }
        ((ViewGroup) offlinePage.getParent()).removeView(offlinePage);
        offlinePage.destroy();
        offlinePage = null;
        failedUrl = null;
        bridge.getWebView().setVisibility(View.VISIBLE);
    }

    private void retryGate() {
        if (offlinePage == null || isFinishing() || isDestroyed()) {
            return;
        }
        String retryUrl = failedUrl;
        dismissOfflinePage();
        if (!networkReady) {
            recreate();
            return;
        }
        lastRootBackAt = -1;
        WebView webView = bridge.getWebView();
        if (retryUrl.equals(webView.getUrl())) {
            webView.reload();
        } else {
            webView.loadUrl(retryUrl);
        }
    }

    private void panelAction(String action, Uri url) {
        if (offlinePage == null || isFinishing() || isDestroyed() || action == null) return;
        String origin = GateUrlPolicy.normalize(url.getQueryParameter("origin"));
        switch (action) {
            case "/retry" -> { if (failedUrl != null) retryGate(); }
            case "/cancel" -> { if (failedUrl == null) dismissOfflinePage(); }
            case "/save" -> selectOrigin(origin, url.getQueryParameter("label"));
            case "/select" -> { if (profiles.contains(origin)) selectOrigin(origin, null); }
            case "/restore" -> selectOrigin(GateUrlPolicy.DEFAULT_ORIGIN, null);
            case "/delete" -> {
                profiles.remove(origin);
                offlinePage.showProfiles(profiles.list());
            }
            default -> {}
        }
    }

    private void selectOrigin(String origin, String label) {
        if (origin == null) {
            offlinePage.showInvalidOrigin();
            return;
        }
        if (!origin.equals(gateOrigin)) flushCookies();
        profiles.activate(origin, label);
        if (origin.equals(gateOrigin)) {
            if (failedUrl == null) dismissOfflinePage();
            else retryGate();
        } else {
            dismissOfflinePage();
            recreate();
        }
    }

    private void handleSystemBack() {
        if (bridge == null) {
            handleRootBack();
            return;
        }
        WebView webView = bridge.getWebView();
        if (offlinePage != null) {
            if (failedUrl == null) dismissOfflinePage();
            else backFromOfflinePage(webView);
            return;
        }
        if (backInProgress) return;
        backInProgress = true;
        webView.evaluateJavascript(HANDLE_BACK, result -> {
            backInProgress = false;
            if (isFinishing() || isDestroyed() || offlinePage != null) {
                return;
            }
            if ("true".equals(result)) {
                lastRootBackAt = -1;
            } else if (webView.canGoBack()) {
                lastRootBackAt = -1;
                webView.goBack();
            } else {
                handleRootBack();
            }
        });
    }

    private void backFromOfflinePage(WebView webView) {
        WebHistoryItem current = webView.copyBackForwardList().getCurrentItem();
        if (current != null && !failedUrl.equals(current.getUrl()) && !failedUrl.equals(current.getOriginalUrl())) {
            dismissOfflinePage();
            lastRootBackAt = -1;
            webView.loadUrl(current.getUrl());
        } else if (webView.canGoBack()) {
            dismissOfflinePage();
            lastRootBackAt = -1;
            webView.goBack();
        } else {
            handleRootBack();
        }
    }

    private void handleRootBack() {
        long now = SystemClock.elapsedRealtime();
        if (lastRootBackAt >= 0 && now - lastRootBackAt <= EXIT_WINDOW_MS) {
            finish();
        } else {
            lastRootBackAt = now;
            Toast.makeText(this, R.string.press_back_to_exit, Toast.LENGTH_SHORT).show();
        }
    }
}
