package cn.preflite.conflua;

import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.SharedPreferences;
import android.net.Uri;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.CookieManager;
import android.webkit.WebHistoryItem;
import android.webkit.WebView;
import android.widget.Toast;
import androidx.activity.EdgeToEdge;
import androidx.activity.OnBackPressedCallback;
import com.getcapacitor.BridgeActivity;
import com.getcapacitor.CapConfig;
import java.util.Collections;
import org.json.JSONObject;

public class MainActivity extends BridgeActivity {

    private static final String PREFERENCES = "conflua_android";
    private static final String GATE_ORIGIN_KEY = "gate_origin";
    private static final long EXIT_WINDOW_MS = 2000;
    private static final String HANDLE_BACK =
        "typeof window.__confluaHandleBack === 'function' ? window.__confluaHandleBack() : false";

    private SharedPreferences preferences;
    private String gateOrigin;
    private GateOfflinePage offlinePage;
    private String failedUrl;
    private long lastRootBackAt = -1;
    private boolean backInProgress;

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
        preferences = getSharedPreferences(PREFERENCES, MODE_PRIVATE);
        gateOrigin = GateUrlPolicy.configuredOrigin(preferences.getString(GATE_ORIGIN_KEY, null));
        JSONObject systemBars = CapConfig.loadDefault(this).getPluginConfiguration("SystemBars").getConfigJSON();
        config = new CapConfig.Builder(this)
            .setServerUrl(gateOrigin)
            .setPluginsConfiguration(new JSONObject(Collections.singletonMap("SystemBars", systemBars)))
            .create();
        super.load();
        WebView webView = bridge.getWebView();
        webView.getSettings().setSupportMultipleWindows(false);
        webView.getSettings().setJavaScriptCanOpenWindowsAutomatically(false);
        webView.getSettings().setAllowFileAccess(false);
        bridge.setWebViewClient(new GateWebViewClient(bridge, gateOrigin, this::openExternal, this::showOfflinePage));
    }

    @Override
    public void onPause() {
        super.onPause();
        CookieManager.getInstance().flush();
    }

    @Override
    public void onStop() {
        super.onStop();
        CookieManager.getInstance().flush();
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
        if (offlinePage != null || isFinishing() || isDestroyed()) {
            return;
        }
        failedUrl = url;
        WebView webView = bridge.getWebView();
        webView.stopLoading();
        webView.setVisibility(View.INVISIBLE);
        offlinePage = new GateOfflinePage(this, gateOrigin, reason, this::retryGate, this::saveGateOrigin);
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
        lastRootBackAt = -1;
        WebView webView = bridge.getWebView();
        if (retryUrl.equals(webView.getUrl())) {
            webView.reload();
        } else {
            webView.loadUrl(retryUrl);
        }
    }

    private void saveGateOrigin(String value) {
        if (offlinePage == null || isFinishing() || isDestroyed()) {
            return;
        }
        String origin = GateUrlPolicy.normalize(value);
        if (origin == null) {
            offlinePage.showInvalidOrigin();
            return;
        }
        preferences.edit().putString(GATE_ORIGIN_KEY, origin).apply();
        if (origin.equals(gateOrigin)) {
            retryGate();
        } else {
            dismissOfflinePage();
            recreate();
        }
    }

    private void handleSystemBack() {
        if (backInProgress) {
            return;
        }
        if (bridge == null) {
            handleRootBack();
            return;
        }
        WebView webView = bridge.getWebView();
        if (offlinePage != null) {
            backFromOfflinePage(webView);
            return;
        }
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
