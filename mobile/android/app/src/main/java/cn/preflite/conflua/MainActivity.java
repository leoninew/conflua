package cn.preflite.conflua;

import android.Manifest;
import android.content.ActivityNotFoundException;
import android.content.ContentResolver;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.Color;
import android.graphics.Typeface;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.provider.Settings;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.CookieManager;
import android.webkit.JavascriptInterface;
import android.webkit.WebHistoryItem;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;
import androidx.activity.EdgeToEdge;
import androidx.activity.OnBackPressedCallback;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.core.splashscreen.SplashScreen;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsControllerCompat;
import androidx.webkit.WebViewCompat;
import androidx.webkit.WebViewFeature;
import com.getcapacitor.BridgeActivity;
import com.getcapacitor.CapConfig;
import com.getcapacitor.MessageHandler;
import java.io.IOException;
import java.util.Collections;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicLong;
import java.util.function.Supplier;
import org.json.JSONObject;

public class MainActivity extends BridgeActivity {

    private static final String PREFERENCES = "conflua_android";
    private static final String STATE_PENDING_DEVICE_SELECTION = "conflua.pending_device_selection";
    private static final long EXIT_WINDOW_MS = 2000;
    private static final long MIN_COLD_SPLASH_MS = 700;
    private static final long MAX_COLD_SPLASH_MS = 4500;
    private static final long FALLBACK_AFTER_PAGE_FINISHED_MS = 450;
    private static final String HANDLE_BACK =
        "typeof window.__confluaHandleBack === 'function' ? window.__confluaHandleBack() : false";

    private static final class PendingSwitch {
        final long generation;
        final String requestId;
        final String gatewayId;
        final String origin;
        final boolean fromPanel;

        PendingSwitch(long generation, String requestId, String gatewayId, String origin, boolean fromPanel) {
            this.generation = generation;
            this.requestId = requestId;
            this.gatewayId = gatewayId;
            this.origin = origin;
            this.fromPanel = fromPanel;
        }
    }

    private final Handler mainHandler = new Handler(Looper.getMainLooper());
    private final GatewayReachabilityProbe reachabilityProbe = new GatewayReachabilityProbe();
    private final ExecutorService probeExecutor = Executors.newCachedThreadPool(task -> {
        Thread thread = new Thread(task, "conflua-gateway-probe");
        thread.setDaemon(true);
        return thread;
    });
    private final AtomicLong switchGeneration = new AtomicLong(0);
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
    private volatile String failedUrl;
    private boolean localNetworkPermissionDenied;
    private PendingSwitch pendingPermissionSwitch;
    private long lastRootBackAt = -1;
    private boolean backInProgress;
    private volatile boolean pendingDeviceSelectionOnLaunch;
    private boolean coldSplashActive;
    private boolean coldSplashReady;
    private long coldSplashStartedAtMs;
    private View coldSplashOverlay;
    private final Runnable coldSplashDismissTask = () -> dismissColdSplashOverlay(true);
    private final Runnable coldSplashFallbackTask = this::markColdSplashReady;
    private final ActivityResultLauncher<String> localNetworkPermission = registerForActivityResult(
        new ActivityResultContracts.RequestPermission(),
        granted -> {
            PendingSwitch pending = pendingPermissionSwitch;
            pendingPermissionSwitch = null;
            if (pending != null) {
                if (pending.generation != switchGeneration.get()) {
                    return;
                }
                if (granted) {
                    runReachabilityProbe(pending);
                } else {
                    deliverSwitchFailure(
                        pending,
                        GatewayReachabilityProbe.ERROR_PERMISSION_DENIED,
                        getString(R.string.local_network_permission_required)
                    );
                }
                return;
            }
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
        SplashScreen.installSplashScreen(this);
        CookieManager.getInstance().setAcceptCookie(true);
        boolean isColdLaunch = savedInstanceState == null;
        pendingDeviceSelectionOnLaunch = isColdLaunch
            || savedInstanceState.getBoolean(STATE_PENDING_DEVICE_SELECTION, false);
        coldSplashActive = isColdLaunch;
        super.onCreate(savedInstanceState);
        EdgeToEdge.enable(this);
        if (profiles != null) {
            applySystemBarAppearance(profiles.theme());
        }
        if (coldSplashActive) {
            showColdSplashOverlay();
        }
        getOnBackPressedDispatcher().addCallback(this, new OnBackPressedCallback(true) {
            @Override
            public void handleOnBackPressed() {
                handleSystemBack();
            }
        });
    }

    @Override
    public void onSaveInstanceState(Bundle outState) {
        outState.putBoolean(STATE_PENDING_DEVICE_SELECTION, pendingDeviceSelectionOnLaunch);
        super.onSaveInstanceState(outState);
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
        if (coldSplashActive && !coldSplashReady) {
            mainHandler.removeCallbacks(coldSplashFallbackTask);
            mainHandler.postDelayed(coldSplashFallbackTask, FALLBACK_AFTER_PAGE_FINISHED_MS);
        }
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
            String normalized = GateUrlPolicy.normalizeGatewayInput(origin);
            if (normalized == null) {
                String code = GateUrlPolicy.looksLikePairingLink(origin)
                    ? "pairing_link_not_allowed"
                    : "invalid_gateway_address";
                return errorJson(code);
            }
            boolean needsPreflight = connectNow && (!normalized.equals(profiles.activeOrigin()) || failedUrl != null);
            ServerProfiles.ActivationResult result = profiles.addGateway(origin, label, connectNow && !needsPreflight);
            if (result == null || result.gateway == null) {
                return errorJson("invalid_gateway_address");
            }
            if (needsPreflight) {
                String requestId = startPreflightSwitch(result.gateway, false);
                return pendingSwitchJson(requestId, result.gateway);
            }
            if (connectNow) {
                runOnUiThread(() -> applyActivation(result));
            } else {
                runOnUiThread(() -> {
                    if (offlinePage != null) offlinePage.showProfiles(profiles);
                });
            }
            return "{\"ok\":true,\"gateway\":" + result.gateway.toJson() + ",\"shellInfo\":" + shellInfoJson() + "}";
        }

        @JavascriptInterface
        public String selectGateway(String id) {
            ServerProfiles.GatewayRecord target = profiles.getById(id);
            if (target == null) {
                return errorJson("not_found");
            }
            boolean needsPreflight = !target.origin.equals(profiles.activeOrigin()) || failedUrl != null;
            if (needsPreflight) {
                String requestId = startPreflightSwitch(target, false);
                return pendingSwitchJson(requestId, target);
            }
            ServerProfiles.ActivationResult result = profiles.selectGateway(id);
            if (result == null) {
                return errorJson("not_found");
            }
            runOnUiThread(() -> applyActivation(result));
            String gatewayJson = result.gateway != null ? result.gateway.toJson() : "null";
            return "{\"ok\":true,\"gateway\":" + gatewayJson + ",\"shellInfo\":" + shellInfoJson() + "}";
        }

        @JavascriptInterface
        public void reloadGateway() {
            runOnUiThread(() -> reloadActiveGateway());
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
            boolean needsPreflight = connectNow
                && (!GateUrlPolicy.DEFAULT_ORIGIN.equals(profiles.activeOrigin()) || failedUrl != null);
            ServerProfiles.ActivationResult result = profiles.restoreDefaultGateway(connectNow && !needsPreflight);
            if (needsPreflight) {
                String requestId = startPreflightSwitch(result.gateway, false);
                return pendingSwitchJson(requestId, result.gateway);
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

        @JavascriptInterface
        public boolean consumeInitialDeviceSelection() {
            boolean pending = pendingDeviceSelectionOnLaunch;
            pendingDeviceSelectionOnLaunch = false;
            return pending;
        }

        @JavascriptInterface
        public void notifyAppReady() {
            runOnUiThread(MainActivity.this::markColdSplashReady);
        }
    }

    private String shellInfoJson() {
        return profiles.buildShellInfoJson(appVersionName(), defaultDeviceLabel());
    }

    private String pendingSwitchJson(String requestId, ServerProfiles.GatewayRecord gateway) {
        String gatewayJson = gateway != null ? gateway.toJson() : "null";
        return "{\"ok\":true,\"pending\":true,\"requestId\":" + SimpleJson.quote(requestId)
            + ",\"gateway\":" + gatewayJson
            + ",\"shellInfo\":" + shellInfoJson() + "}";
    }

    static String buildSwitchResultDetailJson(
        String requestId,
        String id,
        String origin,
        boolean ok,
        String error,
        String message,
        String shellInfoJson
    ) {
        return "{"
            + "\"requestId\":" + SimpleJson.quote(requestId) + ","
            + "\"id\":" + SimpleJson.quote(id) + ","
            + "\"origin\":" + SimpleJson.quote(origin) + ","
            + "\"ok\":" + ok + ","
            + "\"error\":" + SimpleJson.quote(error) + ","
            + "\"message\":" + SimpleJson.quote(message) + ","
            + "\"shellInfo\":" + (shellInfoJson != null ? shellInfoJson : "null")
            + "}";
    }

    private String startPreflightSwitch(ServerProfiles.GatewayRecord target, boolean fromPanel) {
        long generation = switchGeneration.incrementAndGet();
        String requestId = "gw-switch-" + generation;
        PendingSwitch request = new PendingSwitch(generation, requestId, target.id, target.origin, fromPanel);
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed() || switchGeneration.get() != generation) {
                return;
            }
            if (fromPanel && offlinePage != null) {
                offlinePage.showSwitchPending(target.id);
            }
            if (needsLocalNetworkPermission(target.origin)) {
                pendingPermissionSwitch = request;
                localNetworkPermission.launch(Manifest.permission.ACCESS_LOCAL_NETWORK);
                return;
            }
            runReachabilityProbe(request);
        });
        return requestId;
    }

    private void runReachabilityProbe(PendingSwitch request) {
        probeExecutor.execute(() -> {
            GatewayReachabilityProbe.Result result = reachabilityProbe.probe(request.origin);
            runOnUiThread(() -> {
                if (isFinishing() || isDestroyed() || switchGeneration.get() != request.generation) {
                    return;
                }
                if (result.reachable) {
                    ServerProfiles.ActivationResult activated = profiles.selectGateway(request.gatewayId);
                    if (activated == null) {
                        deliverSwitchFailure(request, "not_found", getString(R.string.gateway_probe_unreachable));
                        return;
                    }
                    applyActivation(activated);
                    return;
                }
                deliverSwitchFailure(request, result.errorCode, formatProbeErrorMessage(result));
            });
        });
    }

    private String formatProbeErrorMessage(GatewayReachabilityProbe.Result result) {
        if (result == null || result.errorCode == null) {
            return getString(R.string.gateway_probe_unreachable);
        }
        return switch (result.errorCode) {
            case GatewayReachabilityProbe.ERROR_TIMEOUT -> getString(R.string.gateway_probe_timeout);
            case GatewayReachabilityProbe.ERROR_HTTP -> getString(R.string.gateway_probe_http_error, result.statusCode);
            case GatewayReachabilityProbe.ERROR_SSL -> getString(R.string.gateway_probe_ssl_error);
            case GatewayReachabilityProbe.ERROR_PERMISSION_DENIED -> getString(R.string.local_network_permission_required);
            default -> getString(R.string.gateway_probe_unreachable);
        };
    }

    private void deliverSwitchFailure(PendingSwitch request, String errorCode, String message) {
        if (request.fromPanel) {
            if (offlinePage != null) {
                offlinePage.showProfiles(profiles);
                offlinePage.showSwitchError(request.gatewayId, request.origin, message);
            }
            return;
        }
        if (bridge == null || bridge.getWebView() == null) {
            return;
        }
        String detailJson = buildSwitchResultDetailJson(
            request.requestId,
            request.gatewayId,
            request.origin,
            false,
            errorCode,
            message,
            shellInfoJson()
        );
        String script = "window.dispatchEvent(new CustomEvent(\"conflua-gateway-switch-result\",{detail:"
            + detailJson + "}))";
        bridge.getWebView().evaluateJavascript(script, null);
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

    private boolean isDarkAppearance(String theme) {
        if ("dark".equals(theme)) {
            return true;
        }
        if ("light".equals(theme)) {
            return false;
        }
        int uiMode = getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
        return uiMode == Configuration.UI_MODE_NIGHT_YES;
    }

    private void applySystemBarAppearance(String theme) {
        if (getWindow() == null) return;
        boolean dark = isDarkAppearance(theme);
        WindowInsetsControllerCompat controller = WindowCompat.getInsetsController(
            getWindow(),
            getWindow().getDecorView()
        );
        if (controller != null) {
            controller.setAppearanceLightStatusBars(!dark);
            controller.setAppearanceLightNavigationBars(!dark);
        }
    }

    private int dp(int value) {
        return Math.round(
            TypedValue.applyDimension(
                TypedValue.COMPLEX_UNIT_DIP,
                value,
                getResources().getDisplayMetrics()
            )
        );
    }

    private void showColdSplashOverlay() {
        ViewGroup content = findViewById(android.R.id.content);
        if (content == null || coldSplashOverlay != null) {
            return;
        }
        boolean dark = isDarkAppearance(profiles != null ? profiles.theme() : "system");
        FrameLayout overlay = new FrameLayout(this);
        overlay.setBackgroundColor(dark ? Color.parseColor("#0F1116") : Color.parseColor("#F5F7FA"));
        overlay.setClickable(true);
        overlay.setFocusable(true);

        LinearLayout center = new LinearLayout(this);
        center.setOrientation(LinearLayout.VERTICAL);
        center.setGravity(Gravity.CENTER);

        ImageView icon = new ImageView(this);
        icon.setImageResource(R.mipmap.ic_launcher);
        int iconSize = dp(76);
        center.addView(icon, new LinearLayout.LayoutParams(iconSize, iconSize));

        TextView title = new TextView(this);
        title.setText(R.string.app_name);
        title.setTextSize(TypedValue.COMPLEX_UNIT_SP, 22);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        title.setTextColor(dark ? Color.parseColor("#F1F5F9") : Color.parseColor("#0F172A"));
        LinearLayout.LayoutParams titleParams = new LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT,
            ViewGroup.LayoutParams.WRAP_CONTENT
        );
        titleParams.topMargin = dp(14);
        center.addView(title, titleParams);

        FrameLayout.LayoutParams centerParams = new FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
            Gravity.CENTER
        );
        overlay.addView(center, centerParams);
        content.addView(
            overlay,
            new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        );
        coldSplashOverlay = overlay;
        coldSplashStartedAtMs = SystemClock.elapsedRealtime();
        mainHandler.postDelayed(coldSplashDismissTask, MAX_COLD_SPLASH_MS);
    }

    private void markColdSplashReady() {
        if (!coldSplashActive || coldSplashReady) {
            return;
        }
        coldSplashReady = true;
        mainHandler.removeCallbacks(coldSplashFallbackTask);
        long elapsed = SystemClock.elapsedRealtime() - coldSplashStartedAtMs;
        long remaining = Math.max(0L, MIN_COLD_SPLASH_MS - elapsed);
        mainHandler.removeCallbacks(coldSplashDismissTask);
        if (remaining == 0L) {
            dismissColdSplashOverlay(true);
        } else {
            mainHandler.postDelayed(coldSplashDismissTask, remaining);
        }
    }

    private void dismissColdSplashOverlay(boolean animate) {
        mainHandler.removeCallbacks(coldSplashDismissTask);
        mainHandler.removeCallbacks(coldSplashFallbackTask);
        coldSplashActive = false;
        View overlay = coldSplashOverlay;
        coldSplashOverlay = null;
        if (overlay == null) {
            return;
        }
        if (animate && overlay.getParent() instanceof ViewGroup) {
            overlay.animate()
                .alpha(0f)
                .setDuration(200L)
                .withEndAction(() -> removeOverlayFromParent(overlay))
                .start();
            return;
        }
        removeOverlayFromParent(overlay);
    }

    private static void removeOverlayFromParent(View view) {
        if (view.getParent() instanceof ViewGroup parent) {
            parent.removeView(view);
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
        switchGeneration.incrementAndGet();
        pendingPermissionSwitch = null;
        probeExecutor.shutdownNow();
        loadTimeout.cancel();
        dismissColdSplashOverlay(false);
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
        dismissColdSplashOverlay(false);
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
        switchGeneration.incrementAndGet();
        if (pendingPermissionSwitch != null && pendingPermissionSwitch.fromPanel) {
            pendingPermissionSwitch = null;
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

    private void reloadActiveGateway() {
        if (isFinishing() || isDestroyed()) {
            return;
        }
        dismissOfflinePage();
        if (!networkReady) {
            recreate();
            return;
        }
        lastRootBackAt = -1;
        WebView webView = bridge.getWebView();
        webView.clearCache(true);
        String target = webView.getUrl();
        if (target == null || target.isEmpty() || "about:blank".equals(target)) {
            target = profiles.activeOrigin();
            loadTimeout.start(target);
            webView.loadUrl(target);
            return;
        }
        loadTimeout.start(target);
        webView.reload();
    }

    private void panelAction(String action, Uri url) {
        if (offlinePage == null || isFinishing() || isDestroyed() || action == null) return;
        switch (action) {
            case "/retry" -> {
                if (failedUrl != null) retryGate();
            }
            case "/refresh" -> {
                if (failedUrl != null) {
                    retryGate();
                } else {
                    reloadActiveGateway();
                }
            }
            case "/cancel" -> {
                if (failedUrl == null) dismissOfflinePage();
            }
            case "/add" -> {
                String rawOrigin = url.getQueryParameter("origin");
                if (rawOrigin == null) {
                    rawOrigin = url.getQueryParameter("address");
                }
                String normalized = GateUrlPolicy.normalizeGatewayInput(rawOrigin);
                if (normalized == null) {
                    offlinePage.showInvalidGateway(GateUrlPolicy.looksLikePairingLink(rawOrigin));
                    return;
                }
                String connectParam = url.getQueryParameter("connect");
                boolean connectNow = connectParam == null || "1".equals(connectParam) || "true".equals(connectParam);
                boolean needsPreflight = connectNow && (!normalized.equals(profiles.activeOrigin()) || failedUrl != null);
                ServerProfiles.ActivationResult result = profiles.addGateway(rawOrigin, url.getQueryParameter("label"), connectNow && !needsPreflight);
                if (result == null || result.gateway == null) {
                    offlinePage.showInvalidGateway(false);
                    return;
                }
                if (needsPreflight) {
                    offlinePage.showProfiles(profiles);
                    startPreflightSwitch(result.gateway, true);
                    return;
                }
                if (connectNow) {
                    applyActivation(result);
                } else {
                    offlinePage.showProfiles(profiles);
                }
            }
            case "/select" -> {
                ServerProfiles.GatewayRecord target = profiles.getById(url.getQueryParameter("id"));
                if (target == null) {
                    return;
                }
                if (!target.origin.equals(profiles.activeOrigin()) || failedUrl != null) {
                    startPreflightSwitch(target, true);
                    return;
                }
                ServerProfiles.ActivationResult result = profiles.selectGateway(target.id);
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
                boolean needsPreflight = connectNow
                    && (!GateUrlPolicy.DEFAULT_ORIGIN.equals(profiles.activeOrigin()) || failedUrl != null);
                ServerProfiles.ActivationResult result = profiles.restoreDefaultGateway(connectNow && !needsPreflight);
                if (needsPreflight) {
                    offlinePage.showProfiles(profiles);
                    startPreflightSwitch(result.gateway, true);
                    return;
                }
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
            pendingDeviceSelectionOnLaunch = false;
            flushCookies();
            dismissOfflinePage();
            recreate();
            return;
        }
        boolean wasOffline = failedUrl != null;
        dismissOfflinePage();
        if (!networkReady) {
            pendingDeviceSelectionOnLaunch = false;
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
