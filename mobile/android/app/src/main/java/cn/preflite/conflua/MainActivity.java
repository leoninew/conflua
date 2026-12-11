package cn.preflite.conflua;

import android.Manifest;
import android.content.ActivityNotFoundException;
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
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicLong;
import org.json.JSONObject;

public class MainActivity extends BridgeActivity {

    private static final String PREFERENCES = "conflua_android";
    private static final String STATE_PENDING_CONNECTIONS_LANDING = "conflua.pending_connections_landing";
    private static final long EXIT_WINDOW_MS = 2000;
    private static final String HANDLE_BACK =
        "typeof window.__confluaHandleBack === 'function' ? window.__confluaHandleBack() : false";

    static final class ConnectionsLandingState {
        private final AtomicBoolean pending = new AtomicBoolean(false);

        void restore(boolean isColdLaunch, boolean savedPending) {
            pending.set(!isColdLaunch && savedPending);
        }

        boolean save() {
            return pending.get();
        }

        void onSwitchStarted() {
            pending.set(false);
        }

        void onSwitchFailed() {
            pending.set(false);
        }

        void onActivation(boolean stayOnConnections, boolean willReloadOrRecreate) {
            pending.set(stayOnConnections && willReloadOrRecreate);
        }

        boolean consume() {
            return pending.getAndSet(false);
        }
    }

    private static final class PendingSwitch {
        final long generation;
        final String requestId;
        final String gatewayId;
        final String origin;
        final boolean fromPanel;
        final boolean stayOnConnections;
        final boolean isAdd;
        final String rawOrigin;
        final String label;
        final boolean connectNow;

        private PendingSwitch(
            long generation,
            String requestId,
            String gatewayId,
            String origin,
            boolean fromPanel,
            boolean stayOnConnections,
            boolean isAdd,
            String rawOrigin,
            String label,
            boolean connectNow
        ) {
            this.generation = generation;
            this.requestId = requestId;
            this.gatewayId = gatewayId;
            this.origin = origin;
            this.fromPanel = fromPanel;
            this.stayOnConnections = stayOnConnections;
            this.isAdd = isAdd;
            this.rawOrigin = rawOrigin;
            this.label = label;
            this.connectNow = connectNow;
        }

        static PendingSwitch forSelect(
            long generation,
            String requestId,
            String gatewayId,
            String origin,
            boolean fromPanel,
            boolean stayOnConnections
        ) {
            return new PendingSwitch(
                generation,
                requestId,
                gatewayId,
                origin,
                fromPanel,
                stayOnConnections,
                false,
                null,
                null,
                true
            );
        }

        static PendingSwitch forAdd(
            long generation,
            String requestId,
            String gatewayId,
            String origin,
            String rawOrigin,
            String label,
            boolean connectNow,
            boolean fromPanel,
            boolean stayOnConnections
        ) {
            return new PendingSwitch(
                generation,
                requestId,
                gatewayId,
                origin,
                fromPanel,
                stayOnConnections,
                true,
                rawOrigin,
                label,
                connectNow
            );
        }
    }

    private static final class GatewayDispatchResult {
        final String errorCode;
        final boolean pairingLink;
        final String pendingRequestId;
        final ServerProfiles.GatewayRecord gateway;

        private GatewayDispatchResult(
            String errorCode,
            boolean pairingLink,
            String pendingRequestId,
            ServerProfiles.GatewayRecord gateway
        ) {
            this.errorCode = errorCode;
            this.pairingLink = pairingLink;
            this.pendingRequestId = pendingRequestId;
            this.gateway = gateway;
        }

        static GatewayDispatchResult error(String code, boolean pairingLink) {
            return new GatewayDispatchResult(code, pairingLink, null, null);
        }

        static GatewayDispatchResult pending(String requestId, ServerProfiles.GatewayRecord gateway) {
            return new GatewayDispatchResult(null, false, requestId, gateway);
        }

        static GatewayDispatchResult ok(ServerProfiles.GatewayRecord gateway) {
            return new GatewayDispatchResult(null, false, null, gateway);
        }
    }

    private final Handler mainHandler = new Handler(Looper.getMainLooper());
    private final ColdSplashOverlay coldSplash = new ColdSplashOverlay(mainHandler);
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
    private final ConnectionsLandingState connectionsLanding = new ConnectionsLandingState();
    private AndroidSpeechBridge speechBridge;
    private AppUpdateManager updateManager;
    private final ActivityResultLauncher<Intent> installPermissionLauncher =
        registerForActivityResult(
            new ActivityResultContracts.StartActivityForResult(),
            result -> {
                if (updateManager == null) {
                    return;
                }
                boolean granted = Build.VERSION.SDK_INT < Build.VERSION_CODES.O
                    || getPackageManager().canRequestPackageInstalls();
                updateManager.onInstallPermissionResult(granted);
            }
        );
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
        connectionsLanding.restore(
            isColdLaunch,
            savedInstanceState != null
                && savedInstanceState.getBoolean(STATE_PENDING_CONNECTIONS_LANDING, false)
        );
        coldSplash.arm(isColdLaunch);
        super.onCreate(savedInstanceState);
        EdgeToEdge.enable(this);
        if (profiles != null) {
            applySystemBarAppearance(profiles.theme());
        }
        coldSplash.showIfArmed(this, isDarkAppearance(profiles != null ? profiles.theme() : "system"));
        getOnBackPressedDispatcher().addCallback(this, new OnBackPressedCallback(true) {
            @Override
            public void handleOnBackPressed() {
                handleSystemBack();
            }
        });
    }

    @Override
    public void onSaveInstanceState(Bundle outState) {
        outState.putBoolean(STATE_PENDING_CONNECTIONS_LANDING, connectionsLanding.save());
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
        coldSplash.scheduleFallbackReady();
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
        public String getShellInfo() {
            return shellInfoJson();
        }

        @JavascriptInterface
        public String addGateway(String origin, String label, boolean connectNow) {
            return addGatewayInternal(origin, label, connectNow, false);
        }

        @JavascriptInterface
        public String addGatewayAndStayOnConnections(String origin, String label, boolean connectNow) {
            return addGatewayInternal(origin, label, connectNow, true);
        }

        private String addGatewayInternal(String origin, String label, boolean connectNow, boolean stayOnConnections) {
            return formatGatewayDispatchJson(
                performAddGateway(origin, label, connectNow, false, stayOnConnections)
            );
        }

        @JavascriptInterface
        public String selectGateway(String id) {
            return selectGatewayInternal(id, false);
        }

        @JavascriptInterface
        public String selectGatewayAndStayOnConnections(String id) {
            return selectGatewayInternal(id, true);
        }

        private String selectGatewayInternal(String id, boolean stayOnConnections) {
            return formatGatewayDispatchJson(performSelectGateway(id, false, stayOnConnections));
        }

        @JavascriptInterface
        public void reloadGateway() {
            runOnUiThread(MainActivity.this::reloadActiveGateway);
        }

        @JavascriptInterface
        public String renameGateway(String id, String label) {
            if (!profiles.containsId(id)) {
                return errorJson("not_found");
            }
            if (!profiles.renameGateway(id, label)) {
                return errorJson("invalid_label");
            }
            refreshOfflineProfilesOnUiThread();
            return "{\"ok\":true,\"shellInfo\":" + shellInfoJson() + "}";
        }

        @JavascriptInterface
        public String removeGateway(String id) {
            String error = profiles.removeGateway(id);
            if (error != null) {
                return errorJson(error);
            }
            refreshOfflineProfilesOnUiThread();
            return "{\"ok\":true,\"shellInfo\":" + shellInfoJson() + "}";
        }

        @JavascriptInterface
        public String restoreDefaultGateway(boolean connectNow) {
            return formatGatewayDispatchJson(performRestoreDefaultGateway(connectNow, false, false));
        }

        @JavascriptInterface
        public void syncAppearance(String theme, String locale) {
            profiles.syncAppearance(theme, locale);
            applyAppearanceToShellViews();
        }

        @JavascriptInterface
        public void syncClientPreferences(
            String theme,
            String language,
            String locale,
            boolean autoReadAloud,
            String deviceLabel
        ) {
            profiles.syncClientPreferences(theme, language, locale, autoReadAloud, deviceLabel);
            applyAppearanceToShellViews();
        }

        @JavascriptInterface
        public boolean consumePendingConnectionsLanding() {
            return connectionsLanding.consume();
        }

        @JavascriptInterface
        public void notifyAppReady() {
            runOnUiThread(coldSplash::markReady);
        }

        @JavascriptInterface
        public boolean speakText(String utteranceId, String text, String lang) {
            AndroidSpeechBridge tts = ensureSpeechBridge();
            return tts != null && tts.speak(utteranceId, text, lang);
        }

        @JavascriptInterface
        public void stopSpeaking() {
            if (speechBridge != null) {
                speechBridge.stop();
            }
        }

        @JavascriptInterface
        public String getAppUpdateState() {
            AppUpdateManager manager = ensureUpdateManager();
            return manager != null ? manager.getStateJson() : errorJson("unavailable");
        }

        @JavascriptInterface
        public String checkForAppUpdate(boolean manual) {
            AppUpdateManager manager = ensureUpdateManager();
            return manager != null ? manager.checkForUpdate(manual) : errorJson("unavailable");
        }

        @JavascriptInterface
        public String downloadAppUpdate() {
            AppUpdateManager manager = ensureUpdateManager();
            return manager != null ? manager.downloadUpdate() : errorJson("unavailable");
        }

        @JavascriptInterface
        public String cancelAppUpdateDownload() {
            AppUpdateManager manager = ensureUpdateManager();
            return manager != null ? manager.cancelDownload() : errorJson("unavailable");
        }

        @JavascriptInterface
        public String installAppUpdate() {
            AppUpdateManager manager = ensureUpdateManager();
            return manager != null ? manager.installUpdate() : errorJson("unavailable");
        }
    }

    private void applyAppearanceToShellViews() {
        runOnUiThread(() -> {
            applySystemBarAppearance(profiles.theme());
            if (offlinePage != null) {
                offlinePage.applyAppearance(profiles.theme(), profiles.locale());
            }
        });
    }

    private synchronized AndroidSpeechBridge ensureSpeechBridge() {
        if (isFinishing() || isDestroyed()) {
            return null;
        }
        if (speechBridge == null) {
            speechBridge = new AndroidSpeechBridge(this, this::deliverSpeechState);
        }
        return speechBridge;
    }

    private void deliverSpeechState(String utteranceId, String state) {
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed() || bridge == null || bridge.getWebView() == null) {
                return;
            }
            String detailJson = AndroidSpeechBridge.buildStateEventDetailJson(utteranceId, state);
            String script = "window.dispatchEvent(new CustomEvent(\"conflua-tts-state\",{detail:"
                + detailJson + "}))";
            bridge.getWebView().evaluateJavascript(script, null);
        });
    }

    private synchronized AppUpdateManager ensureUpdateManager() {
        if (isFinishing() || isDestroyed()) {
            return null;
        }
        if (updateManager == null) {
            updateManager = new AppUpdateManager(
                this,
                appVersionName(),
                appVersionCode(),
                new AppUpdateManager.HostCallbacks() {
                    @Override
                    public void onStateChanged(String snapshotJson) {
                        deliverAppUpdateState(snapshotJson);
                    }

                    @Override
                    public void onRequestInstallPermission(Intent settingsIntent) {
                        runOnUiThread(() -> {
                            if (isFinishing() || isDestroyed()) {
                                return;
                            }
                            try {
                                installPermissionLauncher.launch(settingsIntent);
                            } catch (ActivityNotFoundException error) {
                                Toast.makeText(
                                    MainActivity.this,
                                    R.string.no_external_browser,
                                    Toast.LENGTH_SHORT
                                ).show();
                            }
                        });
                    }

                    @Override
                    public void onLaunchInstaller(Intent installIntent) {
                        runOnUiThread(() -> {
                            if (isFinishing() || isDestroyed()) {
                                return;
                            }
                            try {
                                startActivity(installIntent);
                            } catch (ActivityNotFoundException error) {
                                Toast.makeText(
                                    MainActivity.this,
                                    R.string.no_external_browser,
                                    Toast.LENGTH_SHORT
                                ).show();
                            }
                        });
                    }
                }
            );
            updateManager.cleanupStaleDownloadsAsync();
        }
        return updateManager;
    }

    private void deliverAppUpdateState(String snapshotJson) {
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed() || bridge == null || bridge.getWebView() == null) {
                return;
            }
            String script =
                "window.dispatchEvent(new CustomEvent(\"conflua-app-update-state\",{detail:"
                    + snapshotJson + "}))";
            bridge.getWebView().evaluateJavascript(script, null);
        });
    }

    static boolean shouldConnectPreflight(
        boolean connectNow,
        String targetOrigin,
        String activeOrigin,
        boolean hasFailedUrl
    ) {
        return connectNow && (hasFailedUrl || targetOrigin == null || !targetOrigin.equals(activeOrigin));
    }

    static boolean shouldAddPreflight(
        String targetOrigin,
        String activeOrigin,
        boolean hasFailedUrl
    ) {
        return hasFailedUrl || targetOrigin == null || !targetOrigin.equals(activeOrigin);
    }

    private static boolean parseConnectParam(String connectParam) {
        return connectParam == null || "1".equals(connectParam) || "true".equals(connectParam);
    }

    private void refreshOfflineProfilesOnUiThread() {
        runOnUiThread(() -> {
            if (offlinePage != null) {
                offlinePage.showProfiles(profiles);
            }
        });
    }

    private GatewayDispatchResult dispatchGatewayResult(
        ServerProfiles.ActivationResult result,
        boolean connectNow,
        boolean needsPreflight,
        boolean fromPanel,
        boolean stayOnConnections
    ) {
        if (needsPreflight) {
            if (fromPanel && offlinePage != null) {
                offlinePage.showProfiles(profiles);
            }
            String requestId = startPreflightSwitch(result.gateway, fromPanel, stayOnConnections);
            return GatewayDispatchResult.pending(requestId, result.gateway);
        }
        if (connectNow) {
            runOnUiThread(() -> applyActivation(result, stayOnConnections));
        } else {
            refreshOfflineProfilesOnUiThread();
        }
        return GatewayDispatchResult.ok(result.gateway);
    }

    private ServerProfiles.GatewayRecord previewGatewayRecord(String normalizedOrigin, String rawLabel) {
        String id = ServerProfiles.uuidOf(normalizedOrigin);
        ServerProfiles.GatewayRecord existing = profiles.getById(id);
        String sanitized = ServerProfiles.sanitizeLabel(rawLabel);
        String resolvedLabel;
        boolean customized;
        if (!sanitized.isEmpty()) {
            resolvedLabel = sanitized;
            customized = true;
        } else if (existing != null) {
            resolvedLabel = existing.label;
            customized = existing.labelCustomized;
        } else {
            resolvedLabel = GateUrlPolicy.defaultLabelForOrigin(normalizedOrigin);
            customized = false;
        }
        return new ServerProfiles.GatewayRecord(id, resolvedLabel, normalizedOrigin, 0L, customized);
    }

    private GatewayDispatchResult performAddGateway(
        String rawOrigin,
        String label,
        boolean connectNow,
        boolean fromPanel,
        boolean stayOnConnections
    ) {
        String normalized = GateUrlPolicy.normalizeGatewayInput(rawOrigin);
        if (normalized == null) {
            boolean pairingLink = GateUrlPolicy.looksLikePairingLink(rawOrigin);
            String code = pairingLink ? "pairing_link_not_allowed" : "invalid_gateway_address";
            return GatewayDispatchResult.error(code, pairingLink);
        }
        if (shouldAddPreflight(normalized, profiles.activeOrigin(), failedUrl != null)) {
            ServerProfiles.GatewayRecord preview = previewGatewayRecord(normalized, label);
            String requestId = startPreflightAdd(
                preview,
                rawOrigin,
                label,
                connectNow,
                fromPanel,
                stayOnConnections
            );
            return GatewayDispatchResult.pending(requestId, preview);
        }
        ServerProfiles.ActivationResult result = profiles.addGateway(rawOrigin, label, connectNow);
        if (result == null || result.gateway == null) {
            return GatewayDispatchResult.error("invalid_gateway_address", false);
        }
        return dispatchGatewayResult(result, connectNow, false, fromPanel, stayOnConnections);
    }

    private GatewayDispatchResult performSelectGateway(
        String id,
        boolean fromPanel,
        boolean stayOnConnections
    ) {
        ServerProfiles.GatewayRecord target = profiles.getById(id);
        if (target == null) {
            return GatewayDispatchResult.error("not_found", false);
        }
        if (shouldConnectPreflight(true, target.origin, profiles.activeOrigin(), failedUrl != null)) {
            String requestId = startPreflightSwitch(target, fromPanel, stayOnConnections);
            return GatewayDispatchResult.pending(requestId, target);
        }
        ServerProfiles.ActivationResult result = profiles.selectGateway(target.id);
        if (result == null) {
            return GatewayDispatchResult.error("not_found", false);
        }
        runOnUiThread(() -> applyActivation(result, stayOnConnections));
        return GatewayDispatchResult.ok(result.gateway);
    }

    private GatewayDispatchResult performRestoreDefaultGateway(
        boolean connectNow,
        boolean fromPanel,
        boolean stayOnConnections
    ) {
        boolean needsPreflight = shouldConnectPreflight(
            connectNow,
            GateUrlPolicy.DEFAULT_ORIGIN,
            profiles.activeOrigin(),
            failedUrl != null
        );
        ServerProfiles.ActivationResult result = profiles.restoreDefaultGateway(connectNow && !needsPreflight);
        return dispatchGatewayResult(result, connectNow, needsPreflight, fromPanel, stayOnConnections);
    }

    private String formatGatewayDispatchJson(GatewayDispatchResult outcome) {
        if (outcome.errorCode != null) {
            return errorJson(outcome.errorCode);
        }
        if (outcome.pendingRequestId != null) {
            return pendingSwitchJson(outcome.pendingRequestId, outcome.gateway);
        }
        String gatewayJson = outcome.gateway != null ? outcome.gateway.toJson() : "null";
        return "{\"ok\":true,\"gateway\":" + gatewayJson + ",\"shellInfo\":" + shellInfoJson() + "}";
    }

    private String shellInfoJson() {
        return profiles.buildShellInfoJson(
            appVersionName(),
            DeviceLabelResolver.resolveDefaultDeviceLabel(getContentResolver())
        );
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

    private String startPreflightSwitch(
        ServerProfiles.GatewayRecord target,
        boolean fromPanel,
        boolean stayOnConnections
    ) {
        long generation = switchGeneration.incrementAndGet();
        connectionsLanding.onSwitchStarted();
        String requestId = "gw-switch-" + generation;
        PendingSwitch request = PendingSwitch.forSelect(
            generation,
            requestId,
            target.id,
            target.origin,
            fromPanel,
            stayOnConnections
        );
        enqueuePreflight(request);
        return requestId;
    }

    private String startPreflightAdd(
        ServerProfiles.GatewayRecord preview,
        String rawOrigin,
        String label,
        boolean connectNow,
        boolean fromPanel,
        boolean stayOnConnections
    ) {
        long generation = switchGeneration.incrementAndGet();
        connectionsLanding.onSwitchStarted();
        String requestId = "gw-switch-" + generation;
        PendingSwitch request = PendingSwitch.forAdd(
            generation,
            requestId,
            preview.id,
            preview.origin,
            rawOrigin,
            label,
            connectNow,
            fromPanel,
            stayOnConnections
        );
        enqueuePreflight(request);
        return requestId;
    }

    private void enqueuePreflight(PendingSwitch request) {
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed() || switchGeneration.get() != request.generation) {
                return;
            }
            if (request.fromPanel && offlinePage != null) {
                offlinePage.showSwitchPending(request.gatewayId);
            }
            if (needsLocalNetworkPermission(request.origin)) {
                pendingPermissionSwitch = request;
                localNetworkPermission.launch(Manifest.permission.ACCESS_LOCAL_NETWORK);
                return;
            }
            runReachabilityProbe(request);
        });
    }

    private void runReachabilityProbe(PendingSwitch request) {
        probeExecutor.execute(() -> {
            GatewayReachabilityProbe.Result result = reachabilityProbe.probe(request.origin);
            runOnUiThread(() -> {
                if (isFinishing() || isDestroyed() || switchGeneration.get() != request.generation) {
                    return;
                }
                if (!result.reachable) {
                    deliverSwitchFailure(request, result.errorCode, formatProbeErrorMessage(result));
                    return;
                }
                if (request.isAdd) {
                    ServerProfiles.ActivationResult saved = profiles.addGateway(
                        request.rawOrigin,
                        request.label,
                        request.connectNow
                    );
                    if (saved == null || saved.gateway == null) {
                        deliverSwitchFailure(
                            request,
                            "invalid_gateway_address",
                            getString(R.string.gateway_probe_unreachable)
                        );
                        return;
                    }
                    if (request.connectNow) {
                        if (!applyActivation(saved, request.stayOnConnections)) {
                            deliverSwitchSuccess(request, saved.gateway);
                        }
                        return;
                    }
                    deliverSwitchSuccess(request, saved.gateway);
                    return;
                }
                ServerProfiles.ActivationResult activated = profiles.selectGateway(request.gatewayId);
                if (activated == null) {
                    deliverSwitchFailure(request, "not_found", getString(R.string.gateway_probe_unreachable));
                    return;
                }
                if (!applyActivation(activated, request.stayOnConnections)) {
                    deliverSwitchSuccess(request, activated.gateway);
                }
            });
        });
    }

    private void deliverSwitchSuccess(PendingSwitch request, ServerProfiles.GatewayRecord gateway) {
        if (request.fromPanel) {
            if (offlinePage != null) {
                offlinePage.showSwitchPending(null);
                offlinePage.showProfiles(profiles);
            }
            return;
        }
        if (bridge == null || bridge.getWebView() == null) {
            return;
        }
        String gatewayId = gateway != null ? gateway.id : request.gatewayId;
        String origin = gateway != null ? gateway.origin : request.origin;
        String detailJson = buildSwitchResultDetailJson(
            request.requestId,
            gatewayId,
            origin,
            true,
            null,
            null,
            shellInfoJson()
        );
        String script = "window.dispatchEvent(new CustomEvent(\"conflua-gateway-switch-result\",{detail:"
            + detailJson + "}))";
        bridge.getWebView().evaluateJavascript(script, null);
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
        connectionsLanding.onSwitchFailed();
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

    private long appVersionCode() {
        try {
            PackageInfo info = getPackageManager().getPackageInfo(getPackageName(), 0);
            if (info != null) {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                    return info.getLongVersionCode();
                }
                @SuppressWarnings("deprecation")
                long legacy = info.versionCode;
                return legacy;
            }
        } catch (PackageManager.NameNotFoundException ignored) {
            // Fall back to 0.
        }
        return 0L;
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
        if (speechBridge != null) {
            speechBridge.shutdown();
            speechBridge = null;
        }
        if (updateManager != null) {
            updateManager.shutdown();
            updateManager = null;
        }
        coldSplash.dismiss(false);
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
        coldSplash.dismiss(false);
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
                GatewayDispatchResult outcome = performAddGateway(
                    rawOrigin,
                    url.getQueryParameter("label"),
                    parseConnectParam(url.getQueryParameter("connect")),
                    true,
                    false
                );
                if (outcome.errorCode != null) {
                    offlinePage.showInvalidGateway(outcome.pairingLink);
                }
            }
            case "/select" -> performSelectGateway(url.getQueryParameter("id"), true, false);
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
            case "/restore" -> performRestoreDefaultGateway(
                parseConnectParam(url.getQueryParameter("connect")),
                true,
                false
            );
            default -> {}
        }
    }

    private boolean applyActivation(ServerProfiles.ActivationResult result, boolean stayOnConnections) {
        if (result == null || isFinishing() || isDestroyed()) return false;
        loadTimeout.cancel();
        if (result.originChanged) {
            connectionsLanding.onActivation(stayOnConnections, true);
            flushCookies();
            dismissOfflinePage();
            recreate();
            return true;
        }
        boolean wasOffline = failedUrl != null;
        dismissOfflinePage();
        if (!networkReady) {
            connectionsLanding.onActivation(stayOnConnections, true);
            recreate();
            return true;
        }
        lastRootBackAt = -1;
        if (wasOffline) {
            connectionsLanding.onActivation(stayOnConnections, true);
            loadTimeout.start(result.origin);
            bridge.getWebView().loadUrl(result.origin);
            return true;
        }
        connectionsLanding.onActivation(stayOnConnections, false);
        return false;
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
