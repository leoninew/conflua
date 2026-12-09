package cn.preflite.conflua;

import android.Manifest;
import android.content.ActivityNotFoundException;
import android.content.ContentResolver;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.provider.Settings;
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
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsControllerCompat;
import androidx.webkit.WebViewCompat;
import androidx.webkit.WebViewFeature;
import com.getcapacitor.BridgeActivity;
import com.getcapacitor.CapConfig;
import com.getcapacitor.MessageHandler;
import java.io.IOException;
import java.util.Collections;
import java.util.function.Supplier;
import org.json.JSONObject;

public class MainActivity extends BridgeActivity {

    private static final String PREFERENCES = "conflua_android";
    private static final long EXIT_WINDOW_MS = 2000;
    private static final String HANDLE_BACK =
        "typeof window.__confluaHandleBack === 'function' ? window.__confluaHandleBack() : false";

    private final Handler mainHandler = new Handler(Looper.getMainLooper());
    private final LoadTimeoutGuard loadTimeout = new LoadTimeoutGuard(
        new LoadTimeoutGuard.Scheduler() {
            @Override
            public void schedule(Runnable task, long delayMs) {
                mainHandler.postDelayed(task, delayMs);
            }

            @Override
            public void cancel(Runnable task) {
                mainHandler.removeCallbacks(task);
            }
        },
        LoadTimeoutGuard.DEFAULT_TIMEOUT_MS,
        this::handleLoadTimeout
    );
    private ServerProfiles profiles;
    private CookieManager profileCookies;
    private boolean networkReady;
    private String gateOrigin;
    private GateOfflinePage offlinePage;
    private String failedUrl;
    private boolean localNetworkPermissionDenied;
    private long lastRootBackAt = -1;
    private boolean backInProgress;
    private final ActivityResultLauncher<String> localNetworkPermission = registerForActivityResult(
        new ActivityResultContracts.RequestPermission(),
        granted -> {
            if (granted) {
                localNetworkPermissionDenied = false;
                dismissOfflinePage();
                startServer();
            } else {
                localNetworkPermissionDenied = true;
                showOfflinePage(
                    profiles.activeOrigin(),
                    getString(R.string.local_network_permission_required),
                    true
                );
            }
        }
    );

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        CookieManager.getInstance().setAcceptCookie(true);
        super.onCreate(savedInstanceState);
        EdgeToEdge.enable(this);
        if (profiles != null) {
            applySystemBarAppearance(profiles.theme());
        }
        getOnBackPressedDispatcher().addCallback(this, new OnBackPressedCallback(true) {
            @Override
            public void handleOnBackPressed() {
                handleSystemBack();
            }
        });
    }

    @Override
    public void onConfigurationChanged(Configuration newConfig) {
        super.onConfigurationChanged(newConfig);
        if (profiles != null) {
            applySystemBarAppearance(profiles.theme());
        }
    }

    @Override
    protected void load() {
        profiles = new ServerProfiles(getSharedPreferences(PREFERENCES, MODE_PRIVATE));
        gateOrigin = profiles.activeOrigin();
        applySystemBarAppearance(profiles.theme());

        ServerWebView webView = findViewById(com.getcapacitor.android.R.id.webview);
        String profile = profiles.webViewProfile();
        boolean multiProfile = WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE);
        if (profile != null && multiProfile) {
            WebViewCompat.setProfile(webView, profile);
        }
        profileCookies = multiProfile
            ? WebViewCompat.getProfile(webView).getCookieManager()
            : CookieManager.getInstance();

        JSONObject systemBars = CapConfig.loadDefault(this)
            .getPluginConfiguration("SystemBars")
            .getConfigJSON();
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
            if ("SystemBars".equals(call.optString("pluginId"))) {
                plugins.intercept(call);
            }
        });
        webView.addJavascriptInterface(new ShellActions(), "__confluaAndroidShell");
        bridge.setWebViewClient(
            new GateWebViewClient(
                bridge,
                gateOrigin,
                this::openExternal,
                (url, reason) -> showOfflinePage(url, reason, false),
                this::onMainPageStarted,
                this::onMainPageFinished
            )
        );

        if ((profile != null && !multiProfile)
            || !WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)
            || !WebViewFeature.isFeatureSupported(WebViewFeature.PROXY_OVERRIDE)) {
            showOfflinePage(profiles.activeOrigin(), getString(R.string.webview_update_required), false);
            return;
        }
        if (needsLocalNetworkPermission(gateOrigin)) {
            localNetworkPermission.launch(Manifest.permission.ACCESS_LOCAL_NETWORK);
        } else {
            startServer();
        }
    }

    private boolean needsLocalNetworkPermission(String origin) {
        return Build.VERSION.SDK_INT >= 37
            && GateUrlPolicy.isLocalNetworkOrigin(origin)
            && checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) != PackageManager.PERMISSION_GRANTED;
    }

    private void startServer() {
        ServerWebView webView = (ServerWebView) bridge.getWebView();
        String origin = profiles.activeOrigin();
        try {
            WebViewEgress.configure(gateOrigin, this::runOnUiThread, () -> {
                if (isFinishing() || isDestroyed()) return;
                networkReady = true;
                loadTimeout.start(origin);
                webView.start(gateOrigin);
            });
        } catch (IOException | IllegalArgumentException failure) {
            showOfflinePage(origin, getString(R.string.webview_policy_failed), false);
        }
    }

    private void onMainPageStarted(String url) {
        if (offlinePage == null && !isFinishing() && !isDestroyed()) {
            loadTimeout.onPageStarted(url);
        }
    }

    private void onMainPageFinished(String url) {
        loadTimeout.onPageFinished(url);
    }

    private void handleLoadTimeout(String url) {
        if (isFinishing() || isDestroyed() || offlinePage != null) {
            return;
        }
        String target = (url != null && !url.isEmpty()) ? url : profiles.activeOrigin();
        showOfflinePage(target, getString(R.string.gate_timeout_error), false);
    }

    private final class ShellActions {
        @JavascriptInterface
        public void openServerSwitcher() {
            openGatewayManager("list");
        }

        @JavascriptInterface
        public void openHostManager(String mode) {
            openGatewayManager("add".equals(mode) ? "add" : "list");
        }

        @JavascriptInterface
        public void openGatewayManager(String mode) {
            String normalized = normalizePanelMode(mode);
            runOnUiThread(() -> showPanel(null, normalized, false));
        }

        @JavascriptInterface
        public String getShellInfo() {
            return shellInfoJson();
        }

        @JavascriptInterface
        public String addGateway(String origin, String label, boolean connectNow) {
            if (GateUrlPolicy.normalizeGatewayInput(origin) == null) {
                String code = GateUrlPolicy.looksLikePairingLink(origin)
                    ? "pairing_link_not_allowed"
                    : "invalid_gateway_address";
                return errorJson(code);
            }
            ServerProfiles.ActivationResult result = profiles.addGateway(origin, label, connectNow);
            if (result == null) {
                return errorJson("invalid_gateway_address");
            }
            if (connectNow) {
                runOnUiThread(() -> applyActivation(result));
            } else {
                runOnUiThread(() -> {
                    if (offlinePage != null) offlinePage.showProfiles(profiles);
                });
            }
            String gatewayJson = result.gateway != null ? result.gateway.toJson() : "null";
            return "{\"ok\":true,\"gateway\":" + gatewayJson + ",\"shellInfo\":" + shellInfoJson() + "}";
        }

        @JavascriptInterface
        public String selectGateway(String id) {
            ServerProfiles.ActivationResult result = profiles.selectGateway(id);
            if (result == null) {
                return errorJson("not_found");
            }
            runOnUiThread(() -> applyActivation(result));
            String gatewayJson = result.gateway != null ? result.gateway.toJson() : "null";
            return "{\"ok\":true,\"gateway\":" + gatewayJson + ",\"shellInfo\":" + shellInfoJson() + "}";
        }

        @JavascriptInterface
        public String renameGateway(String id, String label) {
            if (!profiles.containsId(id)) {
                return errorJson("not_found");
            }
            if (!profiles.renameGateway(id, label)) {
                return errorJson("invalid_label");
            }
            runOnUiThread(() -> {
                if (offlinePage != null) offlinePage.showProfiles(profiles);
            });
            return "{\"ok\":true,\"shellInfo\":" + shellInfoJson() + "}";
        }

        @JavascriptInterface
        public String removeGateway(String id) {
            String error = profiles.removeGateway(id);
            if (error != null) {
                return errorJson(error);
            }
            runOnUiThread(() -> {
                if (offlinePage != null) offlinePage.showProfiles(profiles);
            });
            return "{\"ok\":true,\"shellInfo\":" + shellInfoJson() + "}";
        }

        @JavascriptInterface
        public String restoreDefaultGateway(boolean connectNow) {
            ServerProfiles.ActivationResult result = profiles.restoreDefaultGateway(connectNow);
            if (connectNow) {
                runOnUiThread(() -> applyActivation(result));
            } else {
                runOnUiThread(() -> {
                    if (offlinePage != null) offlinePage.showProfiles(profiles);
                });
            }
            String gatewayJson = result.gateway != null ? result.gateway.toJson() : "null";
            return "{\"ok\":true,\"gateway\":" + gatewayJson + ",\"shellInfo\":" + shellInfoJson() + "}";
        }

        @JavascriptInterface
        public void syncAppearance(String theme, String locale) {
            profiles.syncAppearance(theme, locale);
            runOnUiThread(() -> {
                applySystemBarAppearance(profiles.theme());
                if (offlinePage != null) {
                    offlinePage.applyAppearance(profiles.theme(), profiles.locale());
                }
            });
        }

        @JavascriptInterface
        public void reportHostLabel(String label) {
            if (profiles.reportHostLabel(label)) {
                runOnUiThread(() -> {
                    if (offlinePage != null) offlinePage.showProfiles(profiles);
                });
            }
        }
    }

    private String shellInfoJson() {
        return profiles.buildShellInfoJson(appVersionName(), defaultDeviceLabel());
    }

    private static String errorJson(String code) {
        return "{\"ok\":false,\"error\":" + SimpleJson.quote(code) + "}";
    }

    private static String normalizePanelMode(String mode) {
        if ("add".equals(mode)) {
            return "add";
        }
        return "list";
    }

    private String appVersionName() {
        try {
            PackageInfo info = getPackageManager().getPackageInfo(getPackageName(), 0);
            if (info != null && info.versionName != null && !info.versionName.trim().isEmpty()) {
                return info.versionName.trim();
            }
        } catch (PackageManager.NameNotFoundException ignored) {
            // Fall back to default version string.
        }
        return "1.0";
    }

    private static final String DEVICE_LABEL_PREFIX = "Conflua Android";
    private static final String DEVICE_LABEL_FROM = DEVICE_LABEL_PREFIX + " from ";
    private static final int MAX_DEVICE_LABEL_LENGTH = 64;

    static String resolveDeviceName(String... candidates) {
        if (candidates == null) {
            return "";
        }
        for (String candidate : candidates) {
            String cleaned = sanitizeDeviceName(candidate);
            if (!cleaned.isEmpty() && !"unknown".equalsIgnoreCase(cleaned)) {
                return cleaned;
            }
        }
        return "";
    }

    static String formatDeviceLabel(String deviceName) {
        String cleaned = sanitizeDeviceName(deviceName);
        if (cleaned.isEmpty() || "unknown".equalsIgnoreCase(cleaned)) {
            return DEVICE_LABEL_PREFIX;
        }
        int maxNameLength = MAX_DEVICE_LABEL_LENGTH - DEVICE_LABEL_FROM.length();
        String truncated = truncateSafely(cleaned, maxNameLength).trim();
        if (truncated.isEmpty()) {
            return DEVICE_LABEL_PREFIX;
        }
        return DEVICE_LABEL_FROM + truncated;
    }

    private static String sanitizeDeviceName(String raw) {
        if (raw == null || raw.isEmpty()) {
            return "";
        }
        StringBuilder out = new StringBuilder(raw.length());
        boolean previousSpace = false;
        for (int i = 0; i < raw.length(); ) {
            int cp = raw.codePointAt(i);
            int charCount = Character.charCount(cp);
            i += charCount;
            if (Character.isISOControl(cp)) {
                if (out.length() > 0 && !previousSpace) {
                    out.append(' ');
                    previousSpace = true;
                }
                continue;
            }
            if (Character.isWhitespace(cp)) {
                if (out.length() > 0 && !previousSpace) {
                    out.append(' ');
                    previousSpace = true;
                }
                continue;
            }
            out.appendCodePoint(cp);
            previousSpace = false;
        }
        return out.toString().trim();
    }

    private static String truncateSafely(String value, int maxChars) {
        if (value.length() <= maxChars) {
            return value;
        }
        int end = 0;
        while (end < value.length()) {
            int step = Character.charCount(value.codePointAt(end));
            if (end + step > maxChars) {
                break;
            }
            end += step;
        }
        return value.substring(0, end);
    }

    private static String readSettingSafely(Supplier<String> reader) {
        try {
            return reader.get();
        } catch (RuntimeException ignored) {
            return null;
        }
    }

    private String defaultDeviceLabel() {
        ContentResolver resolver = getContentResolver();
        String deviceName = resolveDeviceName(
            readSettingSafely(() -> Settings.Global.getString(resolver, Settings.Global.DEVICE_NAME)),
            readSettingSafely(() -> Settings.Secure.getString(resolver, "bluetooth_name")),
            readSettingSafely(() -> Settings.System.getString(resolver, "device_name")),
            Build.MODEL
        );
        return formatDeviceLabel(deviceName);
    }

    private void applySystemBarAppearance(String theme) {
        if (getWindow() == null) return;
        boolean dark;
        if ("dark".equals(theme)) {
            dark = true;
        } else if ("light".equals(theme)) {
            dark = false;
        } else {
            int uiMode = getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
            dark = uiMode == Configuration.UI_MODE_NIGHT_YES;
        }
        WindowInsetsControllerCompat controller = WindowCompat.getInsetsController(
            getWindow(),
            getWindow().getDecorView()
        );
        if (controller != null) {
            controller.setAppearanceLightStatusBars(!dark);
            controller.setAppearanceLightNavigationBars(!dark);
        }
    }

    private void flushCookies() {
        CookieManager defaults = CookieManager.getInstance();
        defaults.flush();
        if (profileCookies != null && defaults != profileCookies) {
            profileCookies.flush();
        }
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
        loadTimeout.cancel();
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

    private void showOfflinePage(String url, String reason, boolean permissionDenied) {
        loadTimeout.cancel();
        if (isFinishing() || isDestroyed()) return;
        if (offlinePage != null && failedUrl != null) return;
        dismissOfflinePage();
        failedUrl = url;
        localNetworkPermissionDenied = permissionDenied;
        bridge.getWebView().stopLoading();
        showPanel(reason, "offline", permissionDenied);
    }

    private void showPanel(String reason, String mode, boolean permissionDenied) {
        loadTimeout.cancel();
        if (offlinePage != null || isFinishing() || isDestroyed()) return;
        bridge.getWebView().setVisibility(View.INVISIBLE);
        offlinePage = new GateOfflinePage(
            this,
            profiles,
            mode,
            reason,
            permissionDenied,
            appVersionName(),
            this::panelAction
        );
        ViewGroup content = findViewById(android.R.id.content);
        content.addView(
            offlinePage,
            new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        );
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
        if (localNetworkPermissionDenied && needsLocalNetworkPermission(gateOrigin)) {
            localNetworkPermission.launch(Manifest.permission.ACCESS_LOCAL_NETWORK);
            return;
        }
        String retryUrl = failedUrl != null ? failedUrl : profiles.activeOrigin();
        dismissOfflinePage();
        if (!networkReady) {
            recreate();
            return;
        }
        lastRootBackAt = -1;
        WebView webView = bridge.getWebView();
        loadTimeout.start(retryUrl);
        if (retryUrl.equals(webView.getUrl())) {
            webView.reload();
        } else {
            webView.loadUrl(retryUrl);
        }
    }

    private void panelAction(String action, Uri url) {
        if (offlinePage == null || isFinishing() || isDestroyed() || action == null) return;
        switch (action) {
            case "/retry" -> {
                if (failedUrl != null) retryGate();
            }
            case "/cancel" -> {
                if (failedUrl == null) dismissOfflinePage();
            }
            case "/add" -> {
                String rawOrigin = url.getQueryParameter("origin");
                if (rawOrigin == null) {
                    rawOrigin = url.getQueryParameter("address");
                }
                if (GateUrlPolicy.normalizeGatewayInput(rawOrigin) == null) {
                    offlinePage.showInvalidGateway(GateUrlPolicy.looksLikePairingLink(rawOrigin));
                    return;
                }
                String connectParam = url.getQueryParameter("connect");
                boolean connectNow = connectParam == null || "1".equals(connectParam) || "true".equals(connectParam);
                ServerProfiles.ActivationResult result = profiles.addGateway(rawOrigin, url.getQueryParameter("label"), connectNow);
                if (result == null) {
                    offlinePage.showInvalidGateway(false);
                    return;
                }
                if (connectNow) {
                    applyActivation(result);
                } else {
                    offlinePage.showProfiles(profiles);
                }
            }
            case "/select" -> {
                ServerProfiles.ActivationResult result = profiles.selectGateway(url.getQueryParameter("id"));
                if (result != null) {
                    applyActivation(result);
                }
            }
            case "/rename" -> {
                if (profiles.renameGateway(url.getQueryParameter("id"), url.getQueryParameter("label"))) {
                    offlinePage.showProfiles(profiles);
                }
            }
            case "/delete" -> {
                if (profiles.removeGateway(url.getQueryParameter("id")) == null) {
                    offlinePage.showProfiles(profiles);
                }
            }
            case "/restore" -> {
                String connectParam = url.getQueryParameter("connect");
                boolean connectNow = connectParam == null || "1".equals(connectParam) || "true".equals(connectParam);
                ServerProfiles.ActivationResult result = profiles.restoreDefaultGateway(connectNow);
                if (connectNow) {
                    applyActivation(result);
                } else {
                    offlinePage.showProfiles(profiles);
                }
            }
            default -> {}
        }
    }

    private void applyActivation(ServerProfiles.ActivationResult result) {
        if (result == null || isFinishing() || isDestroyed()) return;
        loadTimeout.cancel();
        if (result.originChanged) {
            flushCookies();
            dismissOfflinePage();
            recreate();
            return;
        }
        boolean wasOffline = failedUrl != null;
        dismissOfflinePage();
        if (!networkReady) {
            recreate();
            return;
        }
        lastRootBackAt = -1;
        if (wasOffline) {
            loadTimeout.start(result.origin);
            bridge.getWebView().loadUrl(result.origin);
        }
    }

    private void handleSystemBack() {
        if (bridge == null) {
            handleRootBack();
            return;
        }
        WebView webView = bridge.getWebView();
        if (offlinePage != null) {
            if (backInProgress) return;
            backInProgress = true;
            offlinePage.handleBack(consumed -> {
                backInProgress = false;
                if (isFinishing() || isDestroyed() || offlinePage == null) {
                    return;
                }
                if (consumed) {
                    lastRootBackAt = -1;
                } else if (failedUrl == null) {
                    dismissOfflinePage();
                } else {
                    backFromOfflinePage(webView);
                }
            });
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
        if (current != null
            && !failedUrl.equals(current.getUrl())
            && !failedUrl.equals(current.getOriginalUrl())) {
            dismissOfflinePage();
            lastRootBackAt = -1;
            loadTimeout.start(current.getUrl());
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
