package cn.preflite.conflua;

import android.Manifest;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.drawable.ColorDrawable;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.util.Log;
import android.util.TypedValue;
import android.view.View;
import android.view.ViewGroup;
import android.view.animation.AccelerateInterpolator;
import android.view.animation.DecelerateInterpolator;
import android.webkit.CookieManager;
import android.webkit.JavascriptInterface;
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
import java.util.LinkedHashMap;
import java.util.Map;
import org.json.JSONObject;

public class MainActivity extends BridgeActivity {

    private static final String TAG = "ConfluaMainActivity";
    private static final String PREFERENCES = "conflua_android";
    private static final String IDENTITY_PREFERENCES = "conflua_device_identity";
    private static final String EXTRA_SKIP_STARTUP_PROBE = "cn.preflite.conflua.EXTRA_SKIP_STARTUP_PROBE";
    private static final String EXTRA_TRANSITION_CURTAIN = "cn.preflite.conflua.EXTRA_TRANSITION_CURTAIN";
    private static final long HUB_ENTER_DURATION_MS = 180L;
    private static final long HUB_EXIT_DURATION_MS = 150L;
    private static final int HUB_ENTER_OFFSET_DP = 14;
    private static final int HUB_EXIT_OFFSET_DP = 10;
    private static final String EXTRA_PROVISIONAL_MODE = "cn.preflite.conflua.EXTRA_PROVISIONAL_MODE";
    private static final String EXTRA_PROVISIONAL_ORIGIN = "cn.preflite.conflua.EXTRA_PROVISIONAL_ORIGIN";
    private static final String EXTRA_PROVISIONAL_SERVER_DEVICE_ID =
        "cn.preflite.conflua.EXTRA_PROVISIONAL_SERVER_DEVICE_ID";
    private static final String EXTRA_PROVISIONAL_LABEL = "cn.preflite.conflua.EXTRA_PROVISIONAL_LABEL";
    private static final String EXTRA_PROVISIONAL_EXPLICIT_LABEL =
        "cn.preflite.conflua.EXTRA_PROVISIONAL_EXPLICIT_LABEL";
    private static final String EXTRA_PROVISIONAL_CONNECT_NOW =
        "cn.preflite.conflua.EXTRA_PROVISIONAL_CONNECT_NOW";
    private static final long EXIT_WINDOW_MS = 2000;
    private static final String HANDLE_BACK =
        "typeof window.__confluaHandleBack === 'function' ? window.__confluaHandleBack() : false";

    private final Handler mainHandler = new Handler(Looper.getMainLooper());
    private final ColdSplashOverlay coldSplash = new ColdSplashOverlay(mainHandler);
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
    private DeviceIdentityStore deviceIdentityStore;
    private DeviceConnectionController connectionController;
    private CookieManager profileCookies;
    private boolean networkReady;
    private boolean sessionLoaded;
    private boolean pageLoadFailed;
    private String gateOrigin;
    private volatile DeviceConnectionController.ProvisionalEndpoint activeProvisionalAdd;
    private LocalHubPage localHub;
    private boolean localHubVisible;
    private long localHubTransitionGen;
    private String pendingLocalHubView = "connections";
    private volatile String failedUrl;
    private boolean localNetworkPermissionDenied;
    private long lastRootBackAt = -1;
    private boolean backInProgress;
    private AndroidSpeechBridge speechBridge;
    private AppUpdateManager updateManager;
    private final Map<String, String> endpointLiveStatuses = new LinkedHashMap<>();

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
            if (connectionController != null && connectionController.onLocalNetworkPermissionResult(granted)) {
                return;
            }
            if (granted) {
                localNetworkPermissionDenied = false;
                dismissLocalHub();
                startServer();
            } else {
                localNetworkPermissionDenied = true;
                showLocalHubWithError(
                    gateOrigin != null ? gateOrigin : profiles.activeOrigin(),
                    GatewayReachabilityProbe.ERROR_PERMISSION_DENIED,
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
        boolean transitionCurtain = consumeTransitionCurtain();
        coldSplash.arm(!transitionCurtain && savedInstanceState == null);
        super.onCreate(savedInstanceState);
        EdgeToEdge.enable(this);
        String theme = profiles != null ? profiles.theme() : "system";
        boolean dark = isDarkAppearance(theme);
        if (transitionCurtain) {
            coldSplash.showTransitionCurtain(this, dark, false, null);
        } else {
            coldSplash.showIfArmed(this, () -> {
                if (!isFinishing() && !isDestroyed() && profiles != null) {
                    applySystemBarAppearance(profiles.theme());
                }
            });
        }
        if (profiles != null) {
            applySystemBarAppearance(theme);
        } else if (coldSplash.isBrandedSplashActive()) {
            applySystemBarAppearance("dark");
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
        deviceIdentityStore = new DeviceIdentityStore(
            getSharedPreferences(IDENTITY_PREFERENCES, MODE_PRIVATE)
        );
        connectionController = new DeviceConnectionController(
            profiles,
            new ControllerHost(),
            new GatewayReachabilityProbe()
        );
        activeProvisionalAdd = consumeProvisionalExtras();
        gateOrigin = activeProvisionalAdd != null ? activeProvisionalAdd.origin : profiles.activeOrigin();
        applySystemBarAppearance(profiles.theme());

        ServerWebView webView = findViewById(com.getcapacitor.android.R.id.webview);
        webView.setBackgroundColor(surfaceColorForTheme(profiles.theme()));
        String profile = ServerProfiles.webViewProfileForOrigin(gateOrigin);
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
                (url, errorCode, reason) -> showLocalHubWithError(url, errorCode, reason, false),
                this::onMainPageStarted,
                this::onMainPageFinished
            )
        );

        boolean skipStartupProbe = consumeSkipStartupProbe();
        boolean hasProvisionalTarget = activeProvisionalAdd != null;
        if (!hasProvisionalTarget && (!profiles.hasDevices() || profiles.activeDevice() == null)) {
            showLocalHub("connections", false, null);
            return;
        }
        if ((profile != null && !multiProfile)
            || !WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)
            || !WebViewFeature.isFeatureSupported(WebViewFeature.PROXY_OVERRIDE)) {
            activeProvisionalAdd = null;
            showLocalHubWithError(
                gateOrigin,
                "webview_update_required",
                getString(R.string.webview_update_required),
                false
            );
            return;
        }
        if (hasProvisionalTarget || skipStartupProbe) {
            if (needsLocalNetworkPermission(gateOrigin)) {
                localNetworkPermission.launch(Manifest.permission.ACCESS_LOCAL_NETWORK);
            } else {
                startServer();
            }
            return;
        }
        connectionController.connectDeviceForStartup(profiles.activeDeviceId());
    }

    private void writeProvisionalExtras(DeviceConnectionController.ProvisionalEndpoint provisional) {
        Intent intent = getIntent();
        if (intent == null || provisional == null) {
            return;
        }
        intent.putExtra(EXTRA_PROVISIONAL_MODE, provisional.mode);
        intent.putExtra(EXTRA_PROVISIONAL_ORIGIN, provisional.origin);
        intent.putExtra(EXTRA_PROVISIONAL_SERVER_DEVICE_ID, provisional.serverDeviceId);
        intent.putExtra(EXTRA_PROVISIONAL_LABEL, provisional.label);
        intent.putExtra(EXTRA_PROVISIONAL_EXPLICIT_LABEL, provisional.explicitLabel);
        intent.putExtra(EXTRA_PROVISIONAL_CONNECT_NOW, provisional.connectNow);
    }

    private void clearProvisionalExtras() {
        Intent intent = getIntent();
        if (intent == null) {
            return;
        }
        intent.removeExtra(EXTRA_PROVISIONAL_MODE);
        intent.removeExtra(EXTRA_PROVISIONAL_ORIGIN);
        intent.removeExtra(EXTRA_PROVISIONAL_SERVER_DEVICE_ID);
        intent.removeExtra(EXTRA_PROVISIONAL_LABEL);
        intent.removeExtra(EXTRA_PROVISIONAL_EXPLICIT_LABEL);
        intent.removeExtra(EXTRA_PROVISIONAL_CONNECT_NOW);
    }

    private DeviceConnectionController.ProvisionalEndpoint consumeProvisionalExtras() {
        Intent intent = getIntent();
        if (intent == null || !intent.hasExtra(EXTRA_PROVISIONAL_ORIGIN)) {
            return null;
        }
        String mode = intent.getStringExtra(EXTRA_PROVISIONAL_MODE);
        String origin = GateUrlPolicy.normalizeGatewayInput(intent.getStringExtra(EXTRA_PROVISIONAL_ORIGIN));
        String serverDeviceId = intent.getStringExtra(EXTRA_PROVISIONAL_SERVER_DEVICE_ID);
        String label = intent.getStringExtra(EXTRA_PROVISIONAL_LABEL);
        boolean explicitLabel = intent.getBooleanExtra(EXTRA_PROVISIONAL_EXPLICIT_LABEL, false);
        boolean connectNow = intent.getBooleanExtra(EXTRA_PROVISIONAL_CONNECT_NOW, true);
        clearProvisionalExtras();
        if (origin == null || (!"lan".equals(mode) && !"gate".equals(mode))) {
            return null;
        }
        if ("gate".equals(mode) && !GateUrlPolicy.isValidServerDeviceId(serverDeviceId)) {
            return null;
        }
        return new DeviceConnectionController.ProvisionalEndpoint(
            mode,
            origin,
            serverDeviceId != null ? serverDeviceId : "",
            label != null ? label : "",
            explicitLabel,
            connectNow
        );
    }

    private String currentTargetEntryUrl() {
        DeviceConnectionController.ProvisionalEndpoint provisional = activeProvisionalAdd;
        return provisional != null ? provisional.entryUrl() : profiles.activeEntryUrl();
    }

    private boolean consumeSkipStartupProbe() {
        Intent intent = getIntent();
        if (intent == null || !intent.getBooleanExtra(EXTRA_SKIP_STARTUP_PROBE, false)) {
            return false;
        }
        intent.removeExtra(EXTRA_SKIP_STARTUP_PROBE);
        return true;
    }

    private void markSkipStartupProbe() {
        Intent intent = getIntent();
        if (intent != null) {
            intent.putExtra(EXTRA_SKIP_STARTUP_PROBE, true);
        }
    }

    private boolean consumeTransitionCurtain() {
        Intent intent = getIntent();
        if (intent == null || !intent.getBooleanExtra(EXTRA_TRANSITION_CURTAIN, false)) {
            return false;
        }
        intent.removeExtra(EXTRA_TRANSITION_CURTAIN);
        return true;
    }

    private void markTransitionCurtain() {
        Intent intent = getIntent();
        if (intent != null) {
            intent.putExtra(EXTRA_TRANSITION_CURTAIN, true);
        }
    }

    private boolean needsLocalNetworkPermission(String origin) {
        return Build.VERSION.SDK_INT >= 37
            && GateUrlPolicy.isLocalNetworkOrigin(origin)
            && checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) != PackageManager.PERMISSION_GRANTED;
    }

    private void startServer() {
        ServerWebView webView = (ServerWebView) bridge.getWebView();
        String origin = gateOrigin != null ? gateOrigin : profiles.activeOrigin();
        pageLoadFailed = false;
        failedUrl = null;
        try {
            WebViewEgress.configure(gateOrigin, this::runOnUiThread, () -> {
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                networkReady = true;
                String entryUrl = currentTargetEntryUrl();
                loadTimeout.start(entryUrl);
                webView.start(gateOrigin, entryUrl);
            });
        } catch (IOException | IllegalArgumentException failure) {
            activeProvisionalAdd = null;
            showLocalHubWithError(
                origin,
                "webview_policy_failed",
                getString(R.string.webview_policy_failed),
                false
            );
        }
    }

    private void onMainPageStarted(String url) {
        if (!isLocalHubVisible() && !isFinishing() && !isDestroyed()) {
            pageLoadFailed = false;
            loadTimeout.onPageStarted(url);
        }
    }

    private void onMainPageFinished(String url) {
        loadTimeout.onPageFinished(url);
        if (!pageLoadFailed
            && failedUrl == null
            && !isLocalHubVisible()
            && url != null
            && GateUrlPolicy.classify(url, gateOrigin) == GateUrlPolicy.Navigation.GATE) {
            sessionLoaded = true;
        }
        coldSplash.scheduleFallbackReady();
    }

    private void handleLoadTimeout(String url) {
        if (isFinishing() || isDestroyed() || isLocalHubVisible()) {
            return;
        }
        String target = (url != null && !url.isEmpty()) ? url : profiles.activeOrigin();
        showLocalHubWithError(target, "timeout", getString(R.string.gate_timeout_error), false);
    }

    private final class ControllerHost implements DeviceConnectionController.Host {
        @Override
        public boolean isUiAlive() {
            return !isFinishing() && !isDestroyed();
        }

        @Override
        public boolean hasFailedPage() {
            return failedUrl != null;
        }

        @Override
        public boolean isNetworkReady() {
            return networkReady;
        }

        @Override
        public boolean needsLocalNetworkPermission(String origin) {
            return MainActivity.this.needsLocalNetworkPermission(origin);
        }

        @Override
        public void requestLocalNetworkPermission() {
            localNetworkPermission.launch(Manifest.permission.ACCESS_LOCAL_NETWORK);
        }

        @Override
        public void runOnUiThread(Runnable task) {
            MainActivity.this.runOnUiThread(task);
        }

        @Override
        public void refreshOfflineProfiles() {
            refreshOfflineProfilesOnUiThread();
        }

        @Override
        public void setOfflinePanelPending(String deviceId) {
            if (localHub != null) {
                localHub.showDevicePending(deviceId);
            }
        }

        @Override
        public void applyActivation(ServerProfiles.DeviceSelection selection) {
            applyDeviceActivation(selection);
        }

        @Override
        public void applyProvisionalActivation(DeviceConnectionController.ProvisionalEndpoint provisional) {
            MainActivity.this.applyProvisionalActivation(provisional);
        }

        @Override
        public void recordProvisionalPending(DeviceConnectionController.ProvisionalEndpoint provisional) {
            activeProvisionalAdd = provisional;
        }

        @Override
        public void dispatchActionResult(String detailJson) {
            if (localHub != null) {
                localHub.showDevicePending(null);
                localHub.showProfiles(profiles);
                localHub.showActionResult(detailJson);
            }
            if (bridge != null && bridge.getWebView() != null) {
                bridge.getWebView().evaluateJavascript(
                    "window.dispatchEvent(new CustomEvent(\"conflua-device-action-result\",{detail:"
                        + detailJson + "}))",
                    null
                );
            }
        }

        @Override
        public void onStartupProbeFailed(
            String deviceId,
            String deviceLabel,
            String origin,
            String errorCode,
            String message,
            boolean permissionDenied
        ) {
            runOnUiThread(() -> {
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                sessionLoaded = false;
                localNetworkPermissionDenied = permissionDenied;
                String targetOrigin = (origin != null && !origin.isEmpty())
                    ? origin
                    : profiles.activeOrigin();
                failedUrl = targetOrigin;
                LocalHubPage.Notice notice = new LocalHubPage.Notice(
                    deviceId,
                    deviceLabel,
                    targetOrigin,
                    errorCode,
                    message,
                    permissionDenied,
                    true
                );
                showLocalHub("connections", false, notice);
            });
        }

        @Override
        public void onEndpointOnlineStatus(String endpointId, String status) {
            if (endpointId == null || endpointId.trim().isEmpty()) {
                return;
            }
            runOnUiThread(() -> {
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                if (status == null || status.trim().isEmpty()) {
                    endpointLiveStatuses.remove(endpointId.trim());
                } else {
                    endpointLiveStatuses.put(endpointId.trim(), status.trim());
                }
                if (localHub != null) {
                    localHub.updateEndpointStatus(endpointId.trim(), status != null ? status.trim() : "");
                }
            });
        }

        @Override
        public String shellInfoJson() {
            return MainActivity.this.shellInfoJson();
        }

        @Override
        public String permissionRequiredMessage() {
            return getString(R.string.local_network_permission_required);
        }

        @Override
        public String deviceOfflineMessage() {
            return getString(R.string.gateway_probe_unreachable);
        }

        @Override
        public String sslErrorMessage() {
            return getString(R.string.gateway_probe_ssl_error);
        }

        @Override
        public String timeoutErrorMessage() {
            return getString(R.string.gateway_probe_timeout);
        }

        @Override
        public String httpErrorMessage(int statusCode) {
            return getString(R.string.gateway_probe_http_error, statusCode);
        }
    }

    private final class ShellActions {
        @JavascriptInterface
        public String getShellInfo() {
            return shellInfoJson();
        }

        @JavascriptInterface
        public String getDeviceIdentity() {
            try {
                DeviceIdentityStore store = ensureDeviceIdentityStore();
                if (store == null) {
                    Log.w(TAG, "getDeviceIdentity rejected: store unavailable");
                    return "";
                }
                return store.getIdentityJsonSafe(message -> Log.w(TAG, message));
            } catch (RuntimeException error) {
                Log.w(TAG, "getDeviceIdentity failed: " + error.getClass().getSimpleName());
                return "";
            }
        }

        @JavascriptInterface
        public String signDevicePairingProof(
            String targetServerDeviceId,
            String accessMode,
            String issuedAt
        ) {
            try {
                DeviceIdentityStore store = ensureDeviceIdentityStore();
                if (store == null) {
                    Log.w(TAG, "signDevicePairingProof rejected: store unavailable");
                    return "";
                }
                return store.signPairingProofJsonSafe(
                    targetServerDeviceId,
                    accessMode,
                    issuedAt,
                    message -> Log.w(TAG, message)
                );
            } catch (RuntimeException error) {
                Log.w(TAG, "signDevicePairingProof failed: " + error.getClass().getSimpleName());
                return "";
            }
        }

        @JavascriptInterface
        public String signDeviceAuthChallenge(
            String challengeId,
            String nonce,
            String targetServerDeviceId,
            String accessMode
        ) {
            try {
                DeviceIdentityStore store = ensureDeviceIdentityStore();
                if (store == null) {
                    Log.w(TAG, "signDeviceAuthChallenge rejected: store unavailable");
                    return "";
                }
                return store.signAuthChallengeJsonSafe(
                    challengeId,
                    nonce,
                    targetServerDeviceId,
                    accessMode,
                    message -> Log.w(TAG, message)
                );
            } catch (RuntimeException error) {
                Log.w(TAG, "signDeviceAuthChallenge failed: " + error.getClass().getSimpleName());
                return "";
            }
        }

        @JavascriptInterface
        public String addDeviceAddress(String rawAddress, String label, boolean connectNow) {
            return connectionController.addDeviceAddress(rawAddress, label, connectNow, false);
        }

        @JavascriptInterface
        public String connectDevice(String deviceId) {
            return connectionController.connectDevice(deviceId, null, false);
        }

        @JavascriptInterface
        public String connectDeviceEndpoint(String deviceId, String endpointId) {
            return connectionController.connectDevice(deviceId, endpointId, false);
        }

        @JavascriptInterface
        public String renameDevice(String deviceId, String label) {
            ServerProfiles.DeviceRecord device = profiles.getDevice(deviceId);
            if (device == null) {
                return DeviceConnectionController.errorJson("not_found");
            }
            if (!profiles.renameDevice(deviceId, label)) {
                return DeviceConnectionController.errorJson("invalid_label");
            }
            refreshOfflineProfilesOnUiThread();
            return "{\"ok\":true,\"device\":" + profiles.getDevice(deviceId).toJson()
                + ",\"shellInfo\":" + shellInfoJson() + "}";
        }

        @JavascriptInterface
        public String removeDevice(String deviceId) {
            String error = profiles.removeDevice(deviceId);
            if (error != null) {
                return DeviceConnectionController.errorJson(error);
            }
            refreshOfflineProfilesOnUiThread();
            return "{\"ok\":true,\"shellInfo\":" + shellInfoJson() + "}";
        }

        @JavascriptInterface
        public String removeDeviceEndpoint(String deviceId, String endpointId) {
            String error = profiles.removeDeviceEndpoint(deviceId, endpointId);
            if (error != null) {
                return DeviceConnectionController.errorJson(error);
            }
            refreshOfflineProfilesOnUiThread();
            ServerProfiles.DeviceRecord device = profiles.getDevice(deviceId);
            return "{\"ok\":true,\"device\":" + (device != null ? device.toJson() : "null")
                + ",\"shellInfo\":" + shellInfoJson() + "}";
        }

        @JavascriptInterface
        public String syncDeviceEndpointState(
            String mode, String origin, String serverDeviceId, String label, String authState
        ) {
            String normalizedOrigin = GateUrlPolicy.normalizeGatewayInput(origin);
            if (normalizedOrigin == null || (!"lan".equals(mode) && !"gate".equals(mode))) {
                return DeviceConnectionController.errorJson("invalid_device_address");
            }
            String normalizedAuthState = ServerProfiles.normalizeAuthState(authState);
            DeviceConnectionController.ProvisionalEndpoint provisional = activeProvisionalAdd;
            if ("authorized".equals(normalizedAuthState)
                && provisional != null
                && provisional.matches(mode, normalizedOrigin, serverDeviceId)) {
                String resolvedServerDeviceId = GateUrlPolicy.isValidServerDeviceId(serverDeviceId)
                    ? serverDeviceId
                    : provisional.serverDeviceId;
                if ("gate".equals(mode) && !GateUrlPolicy.isValidServerDeviceId(resolvedServerDeviceId)) {
                    return DeviceConnectionController.errorJson("invalid_device_address");
                }
                String finalLabel = provisional.explicitLabel ? provisional.label : label;
                ServerProfiles.DeviceSelection saved = profiles.addOrMergeDeviceEndpoint(
                    mode,
                    normalizedOrigin,
                    resolvedServerDeviceId,
                    finalLabel,
                    provisional.explicitLabel,
                    true
                );
                if (saved == null) {
                    return DeviceConnectionController.errorJson("invalid_device_address");
                }
                profiles.syncEndpointState(
                    mode, normalizedOrigin, resolvedServerDeviceId, finalLabel, "authorized"
                );
                activeProvisionalAdd = null;
                runOnUiThread(MainActivity.this::clearProvisionalExtras);
                refreshOfflineProfilesOnUiThread();
                return "{\"ok\":true,\"shellInfo\":" + shellInfoJson() + "}";
            }
            ServerProfiles.DeviceSelection result = profiles.syncEndpointState(
                mode, normalizedOrigin, serverDeviceId, label, authState
            );
            if (result != null) {
                refreshOfflineProfilesOnUiThread();
            }
            return "{\"ok\":true,\"shellInfo\":" + shellInfoJson() + "}";
        }

        @JavascriptInterface
        public void reloadActiveDevice() {
            runOnUiThread(MainActivity.this::reloadActiveDevicePage);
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
            return manager != null
                ? manager.getStateJson()
                : DeviceConnectionController.errorJson("unavailable");
        }

        @JavascriptInterface
        public String checkForAppUpdate(boolean manual) {
            AppUpdateManager manager = ensureUpdateManager();
            return manager != null
                ? manager.checkForUpdate(manual)
                : DeviceConnectionController.errorJson("unavailable");
        }

        @JavascriptInterface
        public String downloadAppUpdate() {
            AppUpdateManager manager = ensureUpdateManager();
            return manager != null
                ? manager.downloadUpdate()
                : DeviceConnectionController.errorJson("unavailable");
        }

        @JavascriptInterface
        public String cancelAppUpdateDownload() {
            AppUpdateManager manager = ensureUpdateManager();
            return manager != null
                ? manager.cancelDownload()
                : DeviceConnectionController.errorJson("unavailable");
        }

        @JavascriptInterface
        public String installAppUpdate() {
            AppUpdateManager manager = ensureUpdateManager();
            return manager != null
                ? manager.installUpdate()
                : DeviceConnectionController.errorJson("unavailable");
        }

        @JavascriptInterface
        public void openConnections() {
            runOnUiThread(() -> {
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                boolean wasProvisional = activeProvisionalAdd != null;
                activeProvisionalAdd = null;
                clearProvisionalExtras();
                boolean originMatchesActive = profiles.hasActiveEndpoint()
                    && gateOrigin != null
                    && gateOrigin.equals(profiles.activeOrigin());
                boolean canReturn = !wasProvisional && originMatchesActive && sessionLoaded && failedUrl == null;
                showLocalHub("connections", canReturn, null);
            });
        }

        @JavascriptInterface
        public void openConnectionsWithNotice(String deviceId, String errorCode, String message) {
            runOnUiThread(() -> {
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                activeProvisionalAdd = null;
                clearProvisionalExtras();
                sessionLoaded = false;
                ServerProfiles.DeviceRecord matched = profiles.findDeviceByIdOrServerDeviceId(deviceId);
                String resolvedDeviceId = matched != null ? matched.id : (deviceId != null ? deviceId : "");
                String resolvedLabel = matched != null ? matched.label : "";
                String resolvedOrigin = "";
                if (matched != null) {
                    if (matched.id.equals(profiles.activeDeviceId()) && profiles.activeEndpoint() != null) {
                        resolvedOrigin = profiles.activeEndpoint().origin;
                        endpointLiveStatuses.put(profiles.activeEndpoint().id, "offline");
                    } else if (!matched.endpoints.isEmpty()) {
                        resolvedOrigin = matched.endpoints.get(0).origin;
                        endpointLiveStatuses.put(matched.endpoints.get(0).id, "offline");
                    }
                }
                String resolvedCode = (errorCode != null && !errorCode.trim().isEmpty())
                    ? errorCode.trim()
                    : "device_offline";
                String resolvedMessage = (message != null && !message.trim().isEmpty())
                    ? message.trim()
                    : getString(R.string.gateway_probe_unreachable);
                failedUrl = !resolvedOrigin.isEmpty() ? resolvedOrigin : profiles.activeOrigin();
                LocalHubPage.Notice notice = new LocalHubPage.Notice(
                    resolvedDeviceId,
                    resolvedLabel,
                    resolvedOrigin,
                    resolvedCode,
                    resolvedMessage,
                    false,
                    true
                );
                showLocalHub("connections", false, notice);
            });
        }

        @JavascriptInterface
        public void openClientSettings() {
            runOnUiThread(() -> {
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                boolean originMatchesActive = profiles.hasActiveEndpoint()
                    && gateOrigin != null
                    && gateOrigin.equals(profiles.activeOrigin());
                boolean canReturn = activeProvisionalAdd == null
                    && originMatchesActive
                    && sessionLoaded
                    && failedUrl == null;
                showLocalHub("settings", canReturn, null);
            });
        }
    }

    private void applyAppearanceToShellViews() {
        runOnUiThread(() -> {
            applySystemBarAppearance(profiles.theme());
            if (localHub != null) {
                localHub.applyClientPreferences(profiles);
            }
        });
    }

    private synchronized DeviceIdentityStore ensureDeviceIdentityStore() {
        if (isFinishing() || isDestroyed()) {
            return null;
        }
        if (deviceIdentityStore == null) {
            deviceIdentityStore = new DeviceIdentityStore(
                getSharedPreferences(IDENTITY_PREFERENCES, MODE_PRIVATE)
            );
        }
        return deviceIdentityStore;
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
            if (isFinishing() || isDestroyed()) {
                return;
            }
            if (localHub != null) {
                localHub.updateAppUpdateState(snapshotJson);
            }
            if (bridge != null && bridge.getWebView() != null) {
                String script =
                    "window.dispatchEvent(new CustomEvent(\"conflua-app-update-state\",{detail:"
                        + snapshotJson + "}))";
                bridge.getWebView().evaluateJavascript(script, null);
            }
        });
    }

    private void dispatchClientPreferencesChangedToWebView() {
        if (isFinishing() || isDestroyed() || bridge == null || bridge.getWebView() == null) {
            return;
        }
        String script =
            "window.dispatchEvent(new CustomEvent(\"conflua-client-preferences-changed\",{detail:"
                + profiles.buildClientPreferencesEventJson() + "}))";
        bridge.getWebView().evaluateJavascript(script, null);
    }

    private void applyDeviceActivation(ServerProfiles.DeviceSelection selection) {
        if (selection == null
            || isFinishing()
            || isDestroyed()
            || bridge == null
            || bridge.getWebView() == null) {
            return;
        }
        activeProvisionalAdd = null;
        clearProvisionalExtras();
        loadTimeout.cancel();
        if (selection.endpoint != null) {
            endpointLiveStatuses.put(selection.endpoint.id, "online");
        }
        boolean sameOrigin = selection.endpoint.origin.equals(gateOrigin);
        if (!sameOrigin) {
            flushCookies();
            beginCrossOriginRecreate(null);
            return;
        }
        beginSameOriginNavigation(profiles.activeEntryUrl());
    }

    private void applyProvisionalActivation(DeviceConnectionController.ProvisionalEndpoint provisional) {
        if (provisional == null
            || isFinishing()
            || isDestroyed()
            || bridge == null
            || bridge.getWebView() == null) {
            return;
        }
        loadTimeout.cancel();
        boolean sameOrigin = provisional.origin.equals(gateOrigin);
        if (!sameOrigin) {
            flushCookies();
            beginCrossOriginRecreate(provisional);
            return;
        }
        activeProvisionalAdd = provisional;
        clearProvisionalExtras();
        beginSameOriginNavigation(provisional.entryUrl());
    }

    private void beginCrossOriginRecreate(DeviceConnectionController.ProvisionalEndpoint provisional) {
        boolean dark = isDarkAppearance(profiles.theme());
        coldSplash.showTransitionCurtain(this, dark, false, null);
        dismissLocalHub(false);
        if (provisional != null) {
            writeProvisionalExtras(provisional);
        }
        markSkipStartupProbe();
        markTransitionCurtain();
        recreate();
    }

    private void beginSameOriginNavigation(String entryUrl) {
        boolean dark = isDarkAppearance(profiles.theme());
        boolean animateCurtainIn = !coldSplash.isActive();
        coldSplash.showTransitionCurtain(this, dark, animateCurtainIn, () -> {
            if (isFinishing() || isDestroyed() || bridge == null || bridge.getWebView() == null) {
                return;
            }
            dismissLocalHub(false);
            lastRootBackAt = -1;
            pageLoadFailed = false;
            sessionLoaded = false;
            if (!networkReady) {
                startServer();
                return;
            }
            loadTimeout.start(entryUrl);
            WebView webView = bridge.getWebView();
            if (entryUrl.equals(webView.getUrl())) {
                webView.reload();
            } else {
                webView.loadUrl(entryUrl);
            }
        });
    }

    private static boolean parseBoolParam(String param) {
        return "1".equals(param) || "true".equalsIgnoreCase(param);
    }

    private static boolean parseConnectParam(String connectParam) {
        return connectParam == null || "1".equals(connectParam) || "true".equalsIgnoreCase(connectParam);
    }

    private void refreshOfflineProfilesOnUiThread() {
        runOnUiThread(() -> {
            if (localHub != null) {
                localHub.showProfiles(profiles);
            }
        });
    }

    private boolean isDebugBuild() {
        ApplicationInfo appInfo = getApplicationInfo();
        boolean debuggable = appInfo != null && (appInfo.flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0;
        String pkg = getPackageName();
        return debuggable || (pkg != null && pkg.endsWith(".debug"));
    }

    private String defaultDeviceLabel() {
        return DeviceLabelResolver.resolveDefaultDeviceLabel(getContentResolver(), isDebugBuild());
    }

    private String shellInfoJson() {
        return profiles.buildShellInfoJson(appVersionName(), defaultDeviceLabel());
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

    private int surfaceColorForTheme(String theme) {
        return ColdSplashOverlay.surfaceColor(isDarkAppearance(theme));
    }

    private void applySystemBarAppearance(String theme) {
        if (getWindow() == null) {
            return;
        }
        boolean dark = isDarkAppearance(theme);
        int surfaceColor = ColdSplashOverlay.surfaceColor(dark);
        getWindow().setBackgroundDrawable(new ColorDrawable(surfaceColor));
        if (bridge != null && bridge.getWebView() != null) {
            bridge.getWebView().setBackgroundColor(surfaceColor);
        }
        if (localHub != null) {
            localHub.setBackgroundColor(surfaceColor);
        }
        boolean darkBars = dark || coldSplash.isBrandedSplashActive();
        WindowInsetsControllerCompat controller = WindowCompat.getInsetsController(
            getWindow(),
            getWindow().getDecorView()
        );
        if (controller != null) {
            controller.setAppearanceLightStatusBars(!darkBars);
            controller.setAppearanceLightNavigationBars(!darkBars);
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
        if (connectionController != null) {
            connectionController.shutdown();
        }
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
        destroyLocalHub();
        super.onDestroy();
    }

    private void openExternal(Uri url) {
        try {
            startActivity(new Intent(Intent.ACTION_VIEW, url).addCategory(Intent.CATEGORY_BROWSABLE));
        } catch (ActivityNotFoundException error) {
            Toast.makeText(this, R.string.no_external_browser, Toast.LENGTH_SHORT).show();
        }
    }

    private void showLocalHubWithError(
        String url,
        String errorCode,
        String reason,
        boolean permissionDenied
    ) {
        loadTimeout.cancel();
        activeProvisionalAdd = null;
        clearProvisionalExtras();
        if (isFinishing() || isDestroyed()) {
            return;
        }
        pageLoadFailed = true;
        sessionLoaded = false;
        if (isLocalHubVisible() && failedUrl != null) {
            return;
        }
        String targetOrigin = (url != null && !url.isEmpty()) ? url : profiles.activeOrigin();
        failedUrl = targetOrigin;
        localNetworkPermissionDenied = permissionDenied;
        if (bridge != null && bridge.getWebView() != null) {
            bridge.getWebView().stopLoading();
        }
        ServerProfiles.DeviceRecord active = profiles.activeDevice();
        ServerProfiles.EndpointRecord activeEp = profiles.activeEndpoint();
        if (activeEp != null) {
            endpointLiveStatuses.put(activeEp.id, "offline");
        }
        LocalHubPage.Notice notice = new LocalHubPage.Notice(
            active != null ? active.id : "",
            active != null ? active.label : profiles.activeLabel(),
            targetOrigin,
            errorCode != null ? errorCode : "device_offline",
            reason,
            permissionDenied,
            !"webview_update_required".equals(errorCode)
        );
        showLocalHub("connections", false, notice);
    }

    private boolean isLocalHubVisible() {
        return localHub != null && localHubVisible;
    }

    private int dpToPx(int dp) {
        return Math.round(
            TypedValue.applyDimension(
                TypedValue.COMPLEX_UNIT_DIP,
                dp,
                getResources().getDisplayMetrics()
            )
        );
    }

    private void revealLocalHubWhenPainted(long transitionGen, String normalizedView) {
        if (isFinishing()
            || isDestroyed()
            || localHub == null
            || !localHubVisible
            || transitionGen != localHubTransitionGen) {
            return;
        }
        if ("connections".equals(normalizedView) && connectionController != null) {
            connectionController.probeAllEndpointsForStatus();
        }
        if (coldSplash.isActive()) {
            localHub.animate().cancel();
            localHub.setVisibility(View.VISIBLE);
            localHub.setAlpha(1f);
            localHub.setTranslationY(0f);
            if (bridge != null && bridge.getWebView() != null) {
                bridge.getWebView().setVisibility(View.INVISIBLE);
            }
            coldSplash.bringToFront();
            coldSplash.dismiss(true);
            return;
        }
        localHub.animate().cancel();
        localHub.setVisibility(View.VISIBLE);
        localHub.setAlpha(0f);
        localHub.setTranslationY(dpToPx(HUB_ENTER_OFFSET_DP));
        localHub.animate()
            .alpha(1f)
            .translationY(0f)
            .setDuration(HUB_ENTER_DURATION_MS)
            .setInterpolator(new DecelerateInterpolator())
            .withEndAction(() -> {
                if (isFinishing()
                    || isDestroyed()
                    || !localHubVisible
                    || transitionGen != localHubTransitionGen) {
                    return;
                }
                if (bridge != null && bridge.getWebView() != null) {
                    bridge.getWebView().setVisibility(View.INVISIBLE);
                }
            })
            .start();
    }

    private void showLocalHub(String view, boolean canReturn, LocalHubPage.Notice notice) {
        loadTimeout.cancel();
        if (isFinishing() || isDestroyed()) {
            return;
        }
        String normalizedView = LocalHubPage.normalizeView(view);
        boolean wasVisible = isLocalHubVisible();
        localHubVisible = true;
        pendingLocalHubView = normalizedView;
        long transitionGen = ++localHubTransitionGen;

        if (localHub != null) {
            localHub.setBackgroundColor(surfaceColorForTheme(profiles.theme()));
            if (wasVisible) {
                localHub.showHub(normalizedView, canReturn, notice);
                if ("connections".equals(normalizedView) && connectionController != null) {
                    connectionController.probeAllEndpointsForStatus();
                }
                if (coldSplash.isActive()) {
                    coldSplash.bringToFront();
                    coldSplash.dismiss(true);
                }
                return;
            }
            localHub.animate().cancel();
            localHub.setAlpha(0f);
            localHub.setTranslationY(0f);
            localHub.setVisibility(View.VISIBLE);
            if (coldSplash.isActive()) {
                coldSplash.bringToFront();
            }
            localHub.showHub(
                normalizedView,
                canReturn,
                notice,
                () -> revealLocalHubWhenPainted(transitionGen, normalizedView)
            );
            return;
        }

        localHub = new LocalHubPage(
            this,
            profiles,
            surfaceColorForTheme(profiles.theme()),
            normalizedView,
            canReturn,
            notice,
            appVersionName(),
            defaultDeviceLabel(),
            () -> {
                AppUpdateManager manager = ensureUpdateManager();
                return manager != null ? manager.getStateJson() : null;
            },
            () -> new LinkedHashMap<>(endpointLiveStatuses),
            () -> revealLocalHubWhenPainted(localHubTransitionGen, pendingLocalHubView),
            this::hubAction
        );
        localHub.setAlpha(0f);
        ViewGroup content = findViewById(android.R.id.content);
        content.addView(
            localHub,
            new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        );
        if (coldSplash.isActive()) {
            coldSplash.bringToFront();
        }
    }

    private void dismissLocalHub() {
        dismissLocalHub(true);
    }

    private void dismissLocalHub(boolean animate) {
        boolean wasVisible = isLocalHubVisible();
        localHubVisible = false;
        long transitionGen = ++localHubTransitionGen;
        if (connectionController != null) {
            connectionController.cancelPendingPanelRequests();
            connectionController.cancelStatusProbes();
        }
        failedUrl = null;
        if (bridge != null && bridge.getWebView() != null) {
            bridge.getWebView().setVisibility(View.VISIBLE);
        }
        if (localHub == null) {
            return;
        }
        localHub.animate().cancel();
        if (!animate || !wasVisible) {
            localHub.setVisibility(View.GONE);
            localHub.setAlpha(1f);
            localHub.setTranslationY(0f);
            return;
        }
        localHub.animate()
            .alpha(0f)
            .translationY(dpToPx(HUB_EXIT_OFFSET_DP))
            .setDuration(HUB_EXIT_DURATION_MS)
            .setInterpolator(new AccelerateInterpolator())
            .withEndAction(() -> {
                if (localHub != null && !localHubVisible && transitionGen == localHubTransitionGen) {
                    localHub.setVisibility(View.GONE);
                    localHub.setAlpha(1f);
                    localHub.setTranslationY(0f);
                }
            })
            .start();
    }

    private void destroyLocalHub() {
        localHubVisible = false;
        localHubTransitionGen++;
        if (connectionController != null) {
            connectionController.cancelPendingPanelRequests();
            connectionController.cancelStatusProbes();
        }
        failedUrl = null;
        if (localHub == null) {
            return;
        }
        localHub.animate().cancel();
        if (localHub.getParent() instanceof ViewGroup parent) {
            parent.removeView(localHub);
        }
        localHub.destroy();
        localHub = null;
    }

    private void retryHubDevice(String requestedDeviceId) {
        if (!isLocalHubVisible() || localHub == null || isFinishing() || isDestroyed()) {
            return;
        }
        LocalHubPage.Notice notice = localHub.currentNotice();
        String candidateId = (requestedDeviceId != null && !requestedDeviceId.trim().isEmpty())
            ? requestedDeviceId.trim()
            : (notice != null && notice.deviceId != null && !notice.deviceId.isEmpty()
                ? notice.deviceId
                : profiles.activeDeviceId());
        ServerProfiles.DeviceRecord target = profiles.findDeviceByIdOrServerDeviceId(candidateId);
        if (target == null) {
            return;
        }
        connectionController.connectDevice(target.id, null, true);
    }

    private void reloadActiveDevicePage() {
        if (isFinishing() || isDestroyed()) {
            return;
        }
        boolean dark = isDarkAppearance(profiles.theme());
        boolean animateCurtainIn = !coldSplash.isActive();
        coldSplash.showTransitionCurtain(this, dark, animateCurtainIn, () -> {
            if (isFinishing() || isDestroyed() || bridge == null || bridge.getWebView() == null) {
                return;
            }
            dismissLocalHub(false);
            if (!networkReady) {
                startServer();
                return;
            }
            lastRootBackAt = -1;
            pageLoadFailed = false;
            sessionLoaded = false;
            WebView webView = bridge.getWebView();
            webView.clearCache(true);
            String target = webView.getUrl();
            if (target == null || target.isEmpty() || "about:blank".equals(target)) {
                target = profiles.activeEntryUrl();
                loadTimeout.start(target);
                webView.loadUrl(target);
                return;
            }
            loadTimeout.start(target);
            webView.reload();
        });
    }

    private void hubAction(String action, Uri url) {
        if (!isLocalHubVisible() || localHub == null || isFinishing() || isDestroyed() || action == null) {
            return;
        }
        switch (action) {
            case "/close" -> {
                if (localHub.canReturn()) {
                    lastRootBackAt = -1;
                    dismissLocalHub();
                }
            }
            case "/retry" -> retryHubDevice(url.getQueryParameter("id"));
            case "/refresh" -> {
                String requestedId = url.getQueryParameter("id");
                String requestedEndpointId = url.getQueryParameter("endpointId");
                boolean hasDeviceParam = requestedId != null && !requestedId.trim().isEmpty();
                boolean hasEndpointParam = requestedEndpointId != null && !requestedEndpointId.trim().isEmpty();
                boolean matchesActive = (!hasDeviceParam || requestedId.trim().equals(profiles.activeDeviceId()))
                    && (!hasEndpointParam || requestedEndpointId.trim().equals(profiles.activeEndpointId()));
                if (matchesActive
                    && failedUrl == null
                    && sessionLoaded
                    && networkReady
                    && localHub.currentNotice() == null) {
                    reloadActiveDevicePage();
                } else if (hasDeviceParam) {
                    connectionController.probeSingleEndpointForStatus(
                        requestedId.trim(),
                        hasEndpointParam ? requestedEndpointId.trim() : null
                    );
                } else {
                    connectionController.probeAllEndpointsForStatus();
                }
            }
            case "/add-device" -> {
                String response = connectionController.addDeviceAddress(
                    url.getQueryParameter("address"),
                    url.getQueryParameter("label"),
                    parseConnectParam(url.getQueryParameter("connect")),
                    true
                );
                Map<String, Object> result = SimpleJson.parseObject(response);
                if (result != null && Boolean.FALSE.equals(result.get("ok"))) {
                    localHub.showInvalidDeviceAddress("missing_server_device_id".equals(result.get("error")));
                }
            }
            case "/connect-device" -> connectionController.connectDevice(
                url.getQueryParameter("id"), null, true
            );
            case "/connect-endpoint" -> connectionController.connectDevice(
                url.getQueryParameter("id"), url.getQueryParameter("endpointId"), true
            );
            case "/rename-device" -> {
                if (profiles.renameDevice(url.getQueryParameter("id"), url.getQueryParameter("label"))) {
                    localHub.showProfiles(profiles);
                }
            }
            case "/delete-device" -> {
                if (profiles.removeDevice(url.getQueryParameter("id")) == null) {
                    localHub.showProfiles(profiles);
                }
            }
            case "/delete-endpoint" -> {
                if (profiles.removeDeviceEndpoint(
                    url.getQueryParameter("id"), url.getQueryParameter("endpointId")
                ) == null) {
                    localHub.showProfiles(profiles);
                }
            }
            case "/save-preferences" -> {
                String theme = url.getQueryParameter("theme");
                String language = url.getQueryParameter("language");
                String locale = ServerProfiles.resolveLocaleForLanguage(
                    language, url.getQueryParameter("locale")
                );
                boolean autoReadAloud = parseBoolParam(url.getQueryParameter("autoReadAloud"));
                String deviceLabel = url.getQueryParameter("deviceLabel");
                profiles.syncClientPreferences(theme, language, locale, autoReadAloud, deviceLabel);
                applySystemBarAppearance(profiles.theme());
                if (localHub != null) {
                    localHub.applyClientPreferences(profiles);
                }
                dispatchClientPreferencesChangedToWebView();
            }
            case "/update-check" -> {
                AppUpdateManager manager = ensureUpdateManager();
                if (manager != null) {
                    localHub.updateAppUpdateState(manager.checkForUpdate(true));
                }
            }
            case "/update-download" -> {
                AppUpdateManager manager = ensureUpdateManager();
                if (manager != null) {
                    localHub.updateAppUpdateState(manager.downloadUpdate());
                }
            }
            case "/update-cancel" -> {
                AppUpdateManager manager = ensureUpdateManager();
                if (manager != null) {
                    localHub.updateAppUpdateState(manager.cancelDownload());
                }
            }
            case "/update-install" -> {
                AppUpdateManager manager = ensureUpdateManager();
                if (manager != null) {
                    localHub.updateAppUpdateState(manager.installUpdate());
                }
            }
            case "/open-github" -> openExternal(
                Uri.parse("https://github.com/" + GitHubReleaseUpdateChecker.GITHUB_REPO)
            );
            default -> {}
        }
    }

    private void handleSystemBack() {
        if (bridge == null) {
            handleRootBack();
            return;
        }
        WebView webView = bridge.getWebView();
        if (isLocalHubVisible()) {
            if (backInProgress) {
                return;
            }
            backInProgress = true;
            boolean canReturn = localHub.canReturn();
            localHub.handleBack(consumed -> {
                backInProgress = false;
                if (isFinishing() || isDestroyed() || !isLocalHubVisible()) {
                    return;
                }
                if (consumed) {
                    lastRootBackAt = -1;
                } else if (canReturn) {
                    lastRootBackAt = -1;
                    dismissLocalHub();
                } else {
                    handleRootBack();
                }
            });
            return;
        }
        if (backInProgress) {
            return;
        }
        backInProgress = true;
        webView.evaluateJavascript(HANDLE_BACK, result -> {
            backInProgress = false;
            if (isFinishing() || isDestroyed() || isLocalHubVisible()) {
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
