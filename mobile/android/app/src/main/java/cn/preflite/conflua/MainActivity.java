package cn.preflite.conflua;

import android.Manifest;
import android.content.ActivityNotFoundException;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.SharedPreferences;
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
import android.view.View;
import android.webkit.CookieManager;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.widget.Toast;
import androidx.activity.EdgeToEdge;
import androidx.activity.OnBackPressedCallback;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.core.app.NotificationManagerCompat;
import androidx.core.content.ContextCompat;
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
import java.util.Map;
import org.json.JSONObject;

public class MainActivity extends BridgeActivity {

    private static final String TAG = "ConfluaMainActivity";
    private static final String PREFERENCES = "conflua_android";
    private static final String IDENTITY_PREFERENCES = "conflua_device_identity";
    private static final String KEY_NOTIFICATION_PERMISSION_ASKED = "notification_permission_asked";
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
    private final BackgroundReloadTracker backgroundReload = new BackgroundReloadTracker(
        new BackgroundReloadTracker.Scheduler() {
            @Override
            public void schedule(Runnable task, long delayMs) {
                mainHandler.postDelayed(task, delayMs);
            }

            @Override
            public void cancel(Runnable task) {
                mainHandler.removeCallbacks(task);
            }
        }
    );

    private static final long SOFT_REFRESH_TIMEOUT_MS = 3_000L;

    private ServerProfiles profiles;
    private DeviceIdentityStore deviceIdentityStore;
    private DeviceConnectionController connectionController;
    private LocalHubCoordinator localHubCoordinator;
    private CookieManager profileCookies;
    private boolean networkReady;
    private boolean sessionLoaded;
    private boolean pageLoadFailed;
    private String gateOrigin;
    private volatile DeviceConnectionController.ProvisionalEndpoint activeProvisionalAdd;
    private volatile String pendingTargetEntryPath;
    private long lastRootBackAt = -1;
    private boolean backInProgress;
    private long pendingSoftRefreshGeneration = -1L;
    private Runnable pendingSoftRefreshTimeoutTask;
    private AndroidSpeechBridge speechBridge;
    private AppUpdateManager updateManager;
    private volatile boolean appInForeground;
    private boolean keepAliveReceiverRegistered;
    private final Object voiceLock = new Object();
    private String pendingVoiceRequestId;

    private final ActivityResultLauncher<Intent> voiceInputLauncher =
        registerForActivityResult(
            new ActivityResultContracts.StartActivityForResult(),
            result -> {
                String requestId;
                synchronized (voiceLock) {
                    requestId = pendingVoiceRequestId;
                    pendingVoiceRequestId = null;
                }
                if (requestId == null || isFinishing() || isDestroyed()) {
                    return;
                }
                if (result.getResultCode() == RESULT_OK) {
                    String text = AndroidSpeechBridge.extractFirstSpeechResult(result.getData());
                    if (text != null) {
                        dispatchVoiceInputEvent(requestId, "result", text, "");
                    } else {
                        dispatchVoiceInputEvent(requestId, "error", "", "no_match");
                    }
                } else if (result.getResultCode() == RESULT_CANCELED) {
                    dispatchVoiceInputEvent(requestId, "cancelled", "", "");
                } else {
                    dispatchVoiceInputEvent(requestId, "error", "", "recognition_failed");
                }
            }
        );

    private final BroadcastReceiver keepAliveStoppedReceiver = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            if (isFinishing() || isDestroyed() || profiles == null) {
                return;
            }
            profiles.reloadBackgroundKeepAliveFromStore();
            applyAppearanceToShellViews();
            dispatchClientPreferencesChangedToWebView();
        }
    };

    private final ActivityResultLauncher<String> notificationPermissionLauncher =
        registerForActivityResult(
            new ActivityResultContracts.RequestPermission(),
            granted -> {
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                String resolved = granted ? getNotificationPermissionState() : "denied";
                dispatchNotificationPermissionToWebView(resolved);
            }
        );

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
                localHubCoordinator.setLocalNetworkPermissionDenied(false);
                localHubCoordinator.dismiss();
                startServer();
            } else {
                pendingTargetEntryPath = null;
                ActivityTransitionExtras.clearTargetEntryPath(getIntent());
                localHubCoordinator.setLocalNetworkPermissionDenied(true);
                localHubCoordinator.showWithError(
                    gateOrigin != null ? gateOrigin : profiles.activeOrigin(),
                    GatewayReachabilityProbe.ERROR_PERMISSION_DENIED,
                    getString(R.string.local_network_permission_required),
                    true
                );
            }
        }
    );

    private final ActivityResultLauncher<String> cameraPermissionLauncher = registerForActivityResult(
        new ActivityResultContracts.RequestPermission(),
        granted -> {
            if (isFinishing() || isDestroyed() || localHubCoordinator == null) {
                return;
            }
            if (granted) {
                launchQrScannerActivity();
            } else {
                localHubCoordinator.showQrScanError(
                    QrScannerActivity.ERROR_CAMERA_PERMISSION_DENIED,
                    getString(R.string.camera_permission_required)
                );
            }
        }
    );

    private final ActivityResultLauncher<Intent> qrScannerLauncher = registerForActivityResult(
        new ActivityResultContracts.StartActivityForResult(),
        result -> {
            if (isFinishing() || isDestroyed() || localHubCoordinator == null) {
                return;
            }
            Intent data = result.getData();
            if (result.getResultCode() == RESULT_OK && data != null) {
                String rawScanned = data.getStringExtra(QrScannerActivity.EXTRA_SCANNED_ADDRESS);
                QrPayloadParser.ParseResult parsed = QrPayloadParser.parseScannedPayload(rawScanned);
                if (parsed.ok) {
                    localHubCoordinator.applyScannedAddress(parsed.normalizedAddress);
                } else {
                    localHubCoordinator.showQrScanError(parsed.errorCode, null);
                }
                return;
            }
            if (data != null) {
                String scanError = data.getStringExtra(QrScannerActivity.EXTRA_SCAN_ERROR);
                if (QrScannerActivity.ERROR_CAMERA_PERMISSION_DENIED.equals(scanError)) {
                    localHubCoordinator.showQrScanError(
                        QrScannerActivity.ERROR_CAMERA_PERMISSION_DENIED,
                        getString(R.string.camera_permission_required)
                    );
                } else if (scanError != null && !scanError.isEmpty()) {
                    localHubCoordinator.showQrScanError(
                        scanError,
                        getString(R.string.qr_scanner_camera_unavailable)
                    );
                }
            }
        }
    );

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        SplashScreen.installSplashScreen(this);
        CookieManager.getInstance().setAcceptCookie(true);
        boolean transitionCurtain = ActivityTransitionExtras.consumeTransitionCurtain(getIntent());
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
        localHubCoordinator = new LocalHubCoordinator(this, profiles, coldSplash, new HubCoordinatorHost());
        connectionController = new DeviceConnectionController(
            profiles,
            new ControllerHost(),
            new GatewayReachabilityProbe()
        );
        activeProvisionalAdd = ActivityTransitionExtras.consumeProvisional(getIntent());
        pendingTargetEntryPath = ActivityTransitionExtras.consumeTargetEntryPath(getIntent());
        String pendingNotificationDeviceId =
            ActivityTransitionExtras.consumeNotificationDeviceId(getIntent());
        ingestIncomingShareIntent(getIntent(), false);
        gateOrigin = activeProvisionalAdd != null ? activeProvisionalAdd.origin : profiles.activeOrigin();
        applySystemBarAppearance(profiles.theme());
        AndroidNotificationHelper.ensureChannels(this);
        registerKeepAliveStoppedReceiver();
        syncKeepAliveServiceState();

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
        webView.addJavascriptInterface(new AndroidShellBridge(new ShellBridgeHost()), "__confluaAndroidShell");
        bridge.setWebViewClient(
            new GateWebViewClient(
                bridge,
                gateOrigin,
                this::openExternal,
                (url, errorCode, reason) -> localHubCoordinator.showWithError(url, errorCode, reason, false),
                this::onMainPageStarted,
                this::onMainPageFinished
            )
        );

        boolean skipStartupProbe = ActivityTransitionExtras.consumeSkipStartupProbe(getIntent());
        String initialView = ActivityTransitionExtras.consumeInitialView(getIntent());
        boolean hasProvisionalTarget = activeProvisionalAdd != null;
        if (!hasProvisionalTarget && (!profiles.hasDevices() || profiles.activeDevice() == null)) {
            pendingTargetEntryPath = null;
            localHubCoordinator.show(initialView != null ? initialView : "connections", false, null);
            return;
        }
        if ((profile != null && !multiProfile)
            || !WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)
            || !WebViewFeature.isFeatureSupported(WebViewFeature.PROXY_OVERRIDE)) {
            activeProvisionalAdd = null;
            pendingTargetEntryPath = null;
            localHubCoordinator.showWithError(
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
        String startupDeviceId = profiles.activeDeviceId();
        if (pendingNotificationDeviceId != null) {
            DeviceRecords.DeviceRecord notifDevice =
                profiles.findDeviceByIdOrServerDeviceId(pendingNotificationDeviceId);
            if (notifDevice != null && !notifDevice.endpoints.isEmpty()) {
                startupDeviceId = notifDevice.id;
            }
        }
        connectionController.connectDeviceForStartup(startupDeviceId, pendingTargetEntryPath);
    }

    private String currentTargetEntryUrl() {
        DeviceConnectionController.ProvisionalEndpoint provisional = activeProvisionalAdd;
        if (provisional != null) {
            return provisional.entryUrl();
        }
        String targetPath = pendingTargetEntryPath;
        pendingTargetEntryPath = null;
        if (targetPath != null) {
            DeviceRecords.EndpointRecord activeEndpoint = profiles.activeEndpoint();
            if (activeEndpoint != null) {
                return DeviceTargetRoutePolicy.buildEntryUrl(activeEndpoint, targetPath);
            }
        }
        return profiles.activeEntryUrl();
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
        localHubCoordinator.clearFailedUrl();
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
            pendingTargetEntryPath = null;
            localHubCoordinator.showWithError(
                origin,
                "webview_policy_failed",
                getString(R.string.webview_policy_failed),
                false
            );
        }
    }

    private void onMainPageStarted(String url) {
        if (isFinishing() || isDestroyed()) {
            return;
        }
        if (backgroundReload.isActive()) {
            pageLoadFailed = false;
            backgroundReload.onPageStarted();
            loadTimeout.onPageStarted(url);
            return;
        }
        if (!isLocalHubVisible()) {
            pageLoadFailed = false;
            loadTimeout.onPageStarted(url);
        }
    }

    private void onMainPageFinished(String url) {
        loadTimeout.onPageFinished(url);
        boolean isBgReload = backgroundReload.isActive();
        boolean gateSuccess = !pageLoadFailed
            && localHubCoordinator.failedUrl() == null
            && url != null
            && GateUrlPolicy.classify(url, gateOrigin) == GateUrlPolicy.Navigation.GATE;
        if (isBgReload) {
            if (gateSuccess) {
                sessionLoaded = true;
                backgroundReload.onPageFinished(this::scheduleBackgroundReloadDismiss);
            }
            return;
        }
        if (gateSuccess && !isLocalHubVisible()) {
            sessionLoaded = true;
        }
        coldSplash.scheduleFallbackReady();
    }

    private void handleLoadTimeout(String url) {
        if (isFinishing() || isDestroyed()) {
            return;
        }
        if (!backgroundReload.isActive() && isLocalHubVisible()) {
            return;
        }
        String target = (url != null && !url.isEmpty()) ? url : profiles.activeOrigin();
        localHubCoordinator.showWithError(target, "timeout", getString(R.string.gate_timeout_error), false);
    }

    private boolean isLocalHubVisible() {
        return localHubCoordinator != null && localHubCoordinator.isVisible();
    }

    private void applyAppearanceToShellViews() {
        runOnUiThread(() -> {
            applySystemBarAppearance(profiles.theme());
            if (localHubCoordinator != null) {
                localHubCoordinator.applyClientPreferences();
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
            if (localHubCoordinator != null) {
                localHubCoordinator.updateAppUpdateState(snapshotJson);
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
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed() || bridge == null || bridge.getWebView() == null) {
                return;
            }
            String script =
                "window.dispatchEvent(new CustomEvent(\"conflua-client-preferences-changed\",{detail:"
                    + profiles.buildClientPreferencesEventJson() + "}))";
            bridge.getWebView().evaluateJavascript(script, null);
        });
    }

    private void dispatchProjectSwitchResultToWebView(String detailJson) {
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed() || bridge == null || bridge.getWebView() == null) {
                return;
            }
            String script =
                "window.dispatchEvent(new CustomEvent(\"conflua-device-project-switch-result\",{detail:"
                    + detailJson + "}))";
            bridge.getWebView().evaluateJavascript(script, null);
        });
    }

    private void dispatchDeviceStatusesToWebView() {
        runOnUiThread(() -> {
            if (isFinishing()
                || isDestroyed()
                || bridge == null
                || bridge.getWebView() == null
                || connectionController == null) {
                return;
            }
            Map<String, String> statuses = connectionController.snapshotDeviceLiveStatuses();
            StringBuilder detail = new StringBuilder("{\"statuses\":{");
            int index = 0;
            for (Map.Entry<String, String> entry : statuses.entrySet()) {
                if (index > 0) {
                    detail.append(',');
                }
                index++;
                detail.append(SimpleJson.quote(entry.getKey()))
                    .append(':')
                    .append(SimpleJson.quote(entry.getValue()));
            }
            detail.append("}}");
            String script =
                "window.dispatchEvent(new CustomEvent(\"conflua-device-statuses-changed\",{detail:"
                    + detail + "}))";
            bridge.getWebView().evaluateJavascript(script, null);
        });
    }

    private void applyDeviceActivation(DeviceRecords.DeviceSelection selection) {
        if (selection == null
            || isFinishing()
            || isDestroyed()
            || bridge == null
            || bridge.getWebView() == null) {
            return;
        }
        activeProvisionalAdd = null;
        ActivityTransitionExtras.clearProvisional(getIntent());
        String safeTargetPath = DeviceTargetRoutePolicy.sanitizeTargetEntryPath(selection.targetEntryPath);
        pendingTargetEntryPath = null;
        ActivityTransitionExtras.clearTargetEntryPath(getIntent());
        loadTimeout.cancel();
        if (selection.endpoint != null) {
            localHubCoordinator.markEndpointOnline(selection.endpoint.id);
        }
        boolean sameOrigin = selection.endpoint.origin.equals(gateOrigin);
        if (!sameOrigin) {
            flushCookies();
            beginCrossOriginRecreate(null, safeTargetPath);
            return;
        }
        pendingTargetEntryPath = safeTargetPath;
        String entryUrl = safeTargetPath != null
            ? DeviceTargetRoutePolicy.buildEntryUrl(selection.endpoint, safeTargetPath)
            : profiles.activeEntryUrl();
        beginSameOriginNavigation(entryUrl);
    }

    private void applyProvisionalActivation(DeviceConnectionController.ProvisionalEndpoint provisional) {
        if (provisional == null
            || isFinishing()
            || isDestroyed()
            || bridge == null
            || bridge.getWebView() == null) {
            return;
        }
        pendingTargetEntryPath = null;
        ActivityTransitionExtras.clearTargetEntryPath(getIntent());
        loadTimeout.cancel();
        boolean sameOrigin = provisional.origin.equals(gateOrigin);
        if (!sameOrigin) {
            flushCookies();
            beginCrossOriginRecreate(provisional, null);
            return;
        }
        activeProvisionalAdd = provisional;
        ActivityTransitionExtras.clearProvisional(getIntent());
        beginSameOriginNavigation(provisional.entryUrl());
    }

    private void beginCrossOriginRecreate(
        DeviceConnectionController.ProvisionalEndpoint provisional,
        String targetEntryPath
    ) {
        boolean dark = isDarkAppearance(profiles.theme());
        coldSplash.showTransitionCurtain(this, dark, false, null);
        localHubCoordinator.dismiss(false);
        if (provisional != null) {
            ActivityTransitionExtras.writeProvisional(getIntent(), provisional);
        } else {
            ActivityTransitionExtras.clearProvisional(getIntent());
        }
        if (targetEntryPath != null) {
            ActivityTransitionExtras.writeTargetEntryPath(getIntent(), targetEntryPath);
        } else {
            ActivityTransitionExtras.clearTargetEntryPath(getIntent());
        }
        ActivityTransitionExtras.markSkipStartupProbe(getIntent());
        ActivityTransitionExtras.markTransitionCurtain(getIntent());
        recreate();
    }

    private void beginSameOriginNavigation(String entryUrl) {
        boolean dark = isDarkAppearance(profiles.theme());
        boolean animateCurtainIn = !coldSplash.isActive();
        coldSplash.showTransitionCurtain(this, dark, animateCurtainIn, () -> {
            if (isFinishing() || isDestroyed() || bridge == null || bridge.getWebView() == null) {
                return;
            }
            localHubCoordinator.dismiss(false);
            lastRootBackAt = -1;
            pageLoadFailed = false;
            sessionLoaded = false;
            if (!networkReady) {
                startServer();
                return;
            }
            pendingTargetEntryPath = null;
            loadTimeout.start(entryUrl);
            WebView webView = bridge.getWebView();
            if (entryUrl.equals(webView.getUrl())) {
                webView.reload();
            } else {
                webView.loadUrl(entryUrl);
            }
        });
    }

    private void reloadActiveDevicePage() {
        if (isFinishing() || isDestroyed() || bridge == null || bridge.getWebView() == null) {
            return;
        }
        String deviceId = profiles.activeDeviceId();
        String endpointId = profiles.activeEndpointId();
        long reloadGen = backgroundReload.begin(deviceId, endpointId);
        if (localHubCoordinator != null) {
            localHubCoordinator.setDeviceRefreshing(deviceId, endpointId);
        }
        WebView webView = bridge.getWebView();
        // Keep the underlying WebView VISIBLE behind the opaque LocalHub so Chromium
        // continues rendering and committing frames for postVisualStateCallback.
        webView.setVisibility(View.VISIBLE);
        lastRootBackAt = -1;
        pageLoadFailed = false;
        sessionLoaded = false;
        if (!networkReady) {
            cancelSoftRefreshTimeout();
            startServer();
            return;
        }
        String target = webView.getUrl();
        if (target == null || target.isEmpty() || "about:blank".equals(target)) {
            cancelSoftRefreshTimeout();
            performHardReloadActiveDevicePage(reloadGen);
            return;
        }
        trySoftRefreshActiveDevicePage(webView, reloadGen);
    }

    private void trySoftRefreshActiveDevicePage(WebView webView, long reloadGen) {
        cancelSoftRefreshTimeout();
        pendingSoftRefreshGeneration = reloadGen;
        Runnable timeoutTask = () -> {
            if (pendingSoftRefreshGeneration != reloadGen) {
                return;
            }
            pendingSoftRefreshTimeoutTask = null;
            pendingSoftRefreshGeneration = -1L;
            performHardReloadActiveDevicePage(reloadGen);
        };
        pendingSoftRefreshTimeoutTask = timeoutTask;
        mainHandler.postDelayed(timeoutTask, SOFT_REFRESH_TIMEOUT_MS);

        String script =
            "(function(){"
                + "if (typeof window.__confluaSoftRefresh !== 'function') return 'missing';"
                + "var done = function(res){"
                + "  try {"
                + "    var b = window.__confluaAndroidShell;"
                + "    if (b && typeof b.onSoftRefreshResult === 'function') {"
                + "      b.onSoftRefreshResult(" + reloadGen + ", String(res || 'reload'));"
                + "    }"
                + "  } catch (_e) {}"
                + "};"
                + "try {"
                + "  Promise.resolve(window.__confluaSoftRefresh()).then(done, function(){ done('reload'); });"
                + "  return 'pending';"
                + "} catch (_e) { return 'reload'; }"
                + "})()";
        webView.evaluateJavascript(script, result -> {
            if (isFinishing() || isDestroyed() || pendingSoftRefreshGeneration != reloadGen) {
                return;
            }
            if (!"\"pending\"".equals(result)) {
                cancelSoftRefreshTimeout();
                performHardReloadActiveDevicePage(reloadGen);
            }
        });
    }

    private void handleSoftRefreshResult(long generation, String outcome) {
        runOnUiThread(() -> {
            if (isFinishing()
                || isDestroyed()
                || pendingSoftRefreshGeneration != generation
                || !backgroundReload.isActive()
                || backgroundReload.generation() != generation) {
                return;
            }
            cancelSoftRefreshTimeout();
            if ("soft".equals(outcome)) {
                backgroundReload.markSoftRefreshStarted();
                scheduleBackgroundReloadDismiss();
            } else {
                performHardReloadActiveDevicePage(generation);
            }
        });
    }

    private void performHardReloadActiveDevicePage(long expectedGen) {
        if (isFinishing()
            || isDestroyed()
            || bridge == null
            || bridge.getWebView() == null
            || !backgroundReload.isActive()
            || backgroundReload.generation() != expectedGen) {
            return;
        }
        WebView webView = bridge.getWebView();
        String target = webView.getUrl();
        if (target == null || target.isEmpty() || "about:blank".equals(target)) {
            target = profiles.activeEntryUrl();
            loadTimeout.start(target);
            webView.loadUrl(target);
            return;
        }
        loadTimeout.start(target);
        webView.reload();
    }

    private void cancelSoftRefreshTimeout() {
        pendingSoftRefreshGeneration = -1L;
        if (pendingSoftRefreshTimeoutTask != null) {
            mainHandler.removeCallbacks(pendingSoftRefreshTimeoutTask);
            pendingSoftRefreshTimeoutTask = null;
        }
    }

    private void scheduleBackgroundReloadDismiss() {
        if (isFinishing() || isDestroyed() || bridge == null || bridge.getWebView() == null) {
            cancelBackgroundReload();
            return;
        }
        long expectedGen = backgroundReload.consumeAppReadyForVisualCommit(
            ignoredGen -> dismissLocalHubAfterBackgroundReload()
        );
        if (expectedGen < 0L) {
            return;
        }
        WebView webView = bridge.getWebView();
        webView.setVisibility(View.VISIBLE);
        webView.postVisualStateCallback(expectedGen, new WebView.VisualStateCallback() {
            @Override
            public void onComplete(long requestId) {
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                if (backgroundReload.completeVisualCommit(expectedGen)) {
                    dismissLocalHubAfterBackgroundReload();
                }
            }
        });
    }

    private void dismissLocalHubAfterBackgroundReload() {
        if (isFinishing() || isDestroyed()) {
            return;
        }
        if (!pageLoadFailed && (localHubCoordinator == null || localHubCoordinator.failedUrl() == null)) {
            sessionLoaded = true;
        }
        if (localHubCoordinator != null) {
            localHubCoordinator.setDeviceRefreshing(null, null);
            localHubCoordinator.dismiss(true);
        }
    }

    private void cancelBackgroundReload() {
        cancelSoftRefreshTimeout();
        boolean wasActive = backgroundReload.cancel();
        if (!wasActive) {
            return;
        }
        loadTimeout.cancel();
        if (bridge != null && bridge.getWebView() != null) {
            bridge.getWebView().stopLoading();
        }
        if (localHubCoordinator != null) {
            localHubCoordinator.setDeviceRefreshing(null, null);
        }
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
        if (localHubCoordinator != null) {
            localHubCoordinator.setBackgroundColor(surfaceColor);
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
    public void onResume() {
        super.onResume();
        appInForeground = true;
        if (profiles != null && profiles.reloadBackgroundKeepAliveFromStore()) {
            applyAppearanceToShellViews();
            dispatchClientPreferencesChangedToWebView();
        }
    }

    @Override
    public void onPause() {
        appInForeground = false;
        super.onPause();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        if (intent == null) {
            return;
        }
        setIntent(intent);
        ingestIncomingShareIntent(intent, true);
        handleIncomingNotificationIntent(intent);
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
        cancelSoftRefreshTimeout();
        backgroundReload.cancel();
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
        if (localHubCoordinator != null) {
            localHubCoordinator.destroy();
        }
        unregisterKeepAliveStoppedReceiver();
        super.onDestroy();
    }

    private void openExternal(Uri url) {
        try {
            startActivity(new Intent(Intent.ACTION_VIEW, url).addCategory(Intent.CATEGORY_BROWSABLE));
        } catch (ActivityNotFoundException error) {
            Toast.makeText(this, R.string.no_external_browser, Toast.LENGTH_SHORT).show();
        }
    }

    private void startQrScan() {
        if (isFinishing() || isDestroyed() || localHubCoordinator == null) {
            return;
        }
        if (!getPackageManager().hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)) {
            localHubCoordinator.showQrScanError(
                QrScannerActivity.ERROR_CAMERA_UNAVAILABLE,
                getString(R.string.qr_scanner_camera_unavailable)
            );
            return;
        }
        if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
            launchQrScannerActivity();
        } else {
            cameraPermissionLauncher.launch(Manifest.permission.CAMERA);
        }
    }

    private void registerKeepAliveStoppedReceiver() {
        if (keepAliveReceiverRegistered) {
            return;
        }
        ContextCompat.registerReceiver(
            this,
            keepAliveStoppedReceiver,
            new IntentFilter(ConnectionKeepAliveService.ACTION_KEEP_ALIVE_STOPPED),
            ContextCompat.RECEIVER_NOT_EXPORTED
        );
        keepAliveReceiverRegistered = true;
    }

    private void unregisterKeepAliveStoppedReceiver() {
        if (!keepAliveReceiverRegistered) {
            return;
        }
        keepAliveReceiverRegistered = false;
        try {
            unregisterReceiver(keepAliveStoppedReceiver);
        } catch (IllegalArgumentException ignored) {
            // Receiver already unregistered.
        }
    }

    private void syncKeepAliveServiceState() {
        if (profiles == null) {
            return;
        }
        if (profiles.backgroundKeepAlive()) {
            if (!ConnectionKeepAliveService.start(this)) {
                profiles.setBackgroundKeepAlive(false);
            }
        } else {
            ConnectionKeepAliveService.stop(this);
        }
    }

    private boolean setBackgroundKeepAliveEnabled(boolean enabled) {
        if (profiles == null) {
            return false;
        }
        if (enabled) {
            AndroidNotificationHelper.ensureChannels(this);
            profiles.setBackgroundKeepAlive(true);
            if (!ConnectionKeepAliveService.start(this)) {
                profiles.setBackgroundKeepAlive(false);
            }
            if (profiles.backgroundKeepAlive() && "prompt".equals(getNotificationPermissionState())) {
                requestNotificationPermission();
            }
        } else {
            profiles.setBackgroundKeepAlive(false);
            ConnectionKeepAliveService.stop(this);
        }
        applyAppearanceToShellViews();
        dispatchClientPreferencesChangedToWebView();
        return profiles.backgroundKeepAlive();
    }

    private String getNotificationPermissionState() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            return NotificationManagerCompat.from(this).areNotificationsEnabled()
                ? "granted"
                : "denied";
        }
        if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) {
            return NotificationManagerCompat.from(this).areNotificationsEnabled()
                ? "granted"
                : "denied";
        }
        SharedPreferences prefs = getSharedPreferences(PREFERENCES, MODE_PRIVATE);
        if (shouldShowRequestPermissionRationale(Manifest.permission.POST_NOTIFICATIONS)
            || prefs.getBoolean(KEY_NOTIFICATION_PERMISSION_ASKED, false)) {
            return "denied";
        }
        return "prompt";
    }

    private String requestNotificationPermission() {
        String current = getNotificationPermissionState();
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU || "granted".equals(current)) {
            return "{\"ok\":true,\"permission\":" + SimpleJson.quote(current) + ",\"pending\":false}";
        }
        getSharedPreferences(PREFERENCES, MODE_PRIVATE)
            .edit()
            .putBoolean(KEY_NOTIFICATION_PERMISSION_ASKED, true)
            .apply();
        runOnUiThread(() -> {
            if (!isFinishing() && !isDestroyed()) {
                notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS);
            }
        });
        return "{\"ok\":true,\"permission\":" + SimpleJson.quote(current) + ",\"pending\":true}";
    }

    private void dispatchNotificationPermissionToWebView(String permission) {
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed() || bridge == null || bridge.getWebView() == null) {
                return;
            }
            String script =
                "window.dispatchEvent(new CustomEvent(\"conflua-android-notification-permission\",{detail:{permission:"
                    + SimpleJson.quote(permission) + "}}))";
            bridge.getWebView().evaluateJavascript(script, null);
        });
    }

    private boolean notifyIncomingMessage(String payloadJson) {
        if (appInForeground || isFinishing() || isDestroyed()) {
            return false;
        }
        AndroidNotificationHelper.NotificationPayload payload =
            AndroidNotificationHelper.parseIncomingPayload(payloadJson);
        if (payload == null) {
            return false;
        }
        String fallbackDeviceId = profiles != null ? profiles.activeDeviceId() : null;
        return AndroidNotificationHelper.showMessageNotification(this, payload, fallbackDeviceId);
    }

    private void handleIncomingNotificationIntent(Intent intent) {
        if (intent == null || profiles == null || connectionController == null) {
            return;
        }
        String rawDeviceId = ActivityTransitionExtras.consumeNotificationDeviceId(intent);
        String safeTargetPath = ActivityTransitionExtras.consumeTargetEntryPath(intent);
        if (safeTargetPath == null) {
            return;
        }
        DeviceRecords.DeviceRecord targetDevice = (rawDeviceId != null && !rawDeviceId.isEmpty())
            ? profiles.findDeviceByIdOrServerDeviceId(rawDeviceId)
            : profiles.activeDevice();
        if (targetDevice == null || targetDevice.endpoints.isEmpty()) {
            if (localHubCoordinator != null) {
                localHubCoordinator.openConnections(false, false, sessionLoaded);
            }
            return;
        }
        boolean sameActiveDevice = targetDevice.id.equals(profiles.activeDeviceId());
        if (sameActiveDevice
            && sessionLoaded
            && localHubCoordinator.failedUrl() == null
            && bridge != null
            && bridge.getWebView() != null) {
            if (localHubCoordinator != null && localHubCoordinator.isVisible()) {
                localHubCoordinator.dismiss(false);
            }
            String script =
                "typeof window.__confluaNavigateTargetPath === 'function' ? window.__confluaNavigateTargetPath("
                    + SimpleJson.quote(safeTargetPath) + ") : false";
            bridge.getWebView().evaluateJavascript(script, result -> {
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                if (!"true".equals(result)) {
                    connectionController.connectDeviceTarget(targetDevice.id, safeTargetPath);
                }
            });
            return;
        }
        connectionController.connectDeviceTarget(targetDevice.id, safeTargetPath);
    }

    private void ingestIncomingShareIntent(Intent intent, boolean notifyIfReady) {
        if (intent == null || isFinishing() || isDestroyed()) {
            return;
        }
        if (!AndroidShareIntake.shared().ingestIntent(this, intent)) {
            return;
        }
        if (notifyIfReady
            && sessionLoaded
            && bridge != null
            && bridge.getWebView() != null) {
            if (localHubCoordinator != null
                && localHubCoordinator.isVisible()
                && localHubCoordinator.failedUrl() == null
                && activeProvisionalAdd == null) {
                localHubCoordinator.dismiss(false);
            }
            dispatchShareReceivedToWebView();
        }
    }

    private void dispatchShareReceivedToWebView() {
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed() || bridge == null || bridge.getWebView() == null) {
                return;
            }
            bridge.getWebView().evaluateJavascript(
                "window.dispatchEvent(new CustomEvent(\"conflua-android-share-received\"))",
                null
            );
        });
    }

    private String startVoiceInput(String requestId, String lang) {
        String normalizedId = AndroidSpeechBridge.normalizeUtteranceId(requestId);
        if (normalizedId == null) {
            return "{\"ok\":false,\"error\":\"launch_failed\"}";
        }
        if (!AndroidSpeechBridge.isSpeechInputSupported(this)) {
            return "{\"ok\":false,\"error\":\"unsupported\"}";
        }
        synchronized (voiceLock) {
            if (pendingVoiceRequestId != null) {
                return "{\"ok\":false,\"error\":\"busy\"}";
            }
            pendingVoiceRequestId = normalizedId;
        }
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed()) {
                synchronized (voiceLock) {
                    if (normalizedId.equals(pendingVoiceRequestId)) {
                        pendingVoiceRequestId = null;
                    }
                }
                return;
            }
            try {
                voiceInputLauncher.launch(
                    AndroidSpeechBridge.createSpeechInputIntent(
                        lang,
                        getString(R.string.voice_input_prompt)
                    )
                );
            } catch (ActivityNotFoundException | SecurityException error) {
                synchronized (voiceLock) {
                    if (normalizedId.equals(pendingVoiceRequestId)) {
                        pendingVoiceRequestId = null;
                    }
                }
                dispatchVoiceInputEvent(normalizedId, "error", "", "launch_failed");
            }
        });
        return "{\"ok\":true,\"pending\":true}";
    }

    private void dispatchVoiceInputEvent(
        String requestId,
        String status,
        String text,
        String error
    ) {
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed() || bridge == null || bridge.getWebView() == null) {
                return;
            }
            String detailJson = AndroidSpeechBridge.buildVoiceInputEventDetailJson(
                requestId, status, text, error
            );
            String script =
                "window.dispatchEvent(new CustomEvent(\"conflua-android-voice-input\",{detail:"
                    + detailJson + "}))";
            bridge.getWebView().evaluateJavascript(script, null);
        });
    }

    private void launchQrScannerActivity() {
        try {
            qrScannerLauncher.launch(new Intent(this, QrScannerActivity.class));
        } catch (ActivityNotFoundException | SecurityException error) {
            localHubCoordinator.showQrScanError(
                QrScannerActivity.ERROR_CAMERA_UNAVAILABLE,
                getString(R.string.qr_scanner_camera_unavailable)
            );
        }
    }

    private void handleSystemBack() {
        if (bridge == null) {
            handleRootBack();
            return;
        }
        if (isLocalHubVisible()) {
            if (backInProgress) {
                return;
            }
            backInProgress = true;
            localHubCoordinator.handleBack(() -> backInProgress = false, this::handleRootBack);
            return;
        }
        if (backInProgress) {
            return;
        }
        backInProgress = true;
        WebView webView = bridge.getWebView();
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

    private final class ControllerHost implements DeviceConnectionController.Host {
        @Override
        public boolean isUiAlive() {
            return !isFinishing() && !isDestroyed();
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
            localHubCoordinator.refreshProfilesOnUiThread();
        }

        @Override
        public void setOfflinePanelPending(String deviceId) {
            localHubCoordinator.setDevicePending(deviceId);
        }

        @Override
        public void applyActivation(DeviceRecords.DeviceSelection selection) {
            applyDeviceActivation(selection);
        }

        @Override
        public void applyProvisionalActivation(DeviceConnectionController.ProvisionalEndpoint provisional) {
            MainActivity.this.applyProvisionalActivation(provisional);
        }

        @Override
        public void dispatchActionResult(String detailJson) {
            if (localHubCoordinator != null && !localHubCoordinator.isVisible()) {
                Map<String, Object> detail = SimpleJson.parseObject(detailJson);
                if (detail != null
                    && "connect_target".equals(detail.get("action"))
                    && Boolean.FALSE.equals(detail.get("ok"))) {
                    Object devObj = detail.get("device");
                    String devId = devObj instanceof Map<?, ?>
                        ? String.valueOf(((Map<?, ?>) devObj).get("id"))
                        : "";
                    String error = detail.get("error") instanceof String
                        ? (String) detail.get("error")
                        : "device_offline";
                    String message = detail.get("message") instanceof String
                        ? (String) detail.get("message")
                        : null;
                    localHubCoordinator.openConnectionsWithNotice(devId, error, message);
                    return;
                }
            }
            localHubCoordinator.dispatchActionResult(detailJson);
        }

        @Override
        public void dispatchProjectSwitchResult(String detailJson) {
            MainActivity.this.dispatchProjectSwitchResultToWebView(detailJson);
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
            localHubCoordinator.showStartupProbeFailure(
                deviceId, deviceLabel, origin, errorCode, message, permissionDenied
            );
        }

        @Override
        public void onEndpointOnlineStatus(String endpointId, String status) {
            localHubCoordinator.onEndpointOnlineStatus(endpointId, status);
            MainActivity.this.dispatchDeviceStatusesToWebView();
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

    private final class ShellBridgeHost implements AndroidShellBridge.Host {
        @Override
        public String shellInfoJson() {
            return MainActivity.this.shellInfoJson();
        }

        @Override
        public ServerProfiles profiles() {
            return profiles;
        }

        @Override
        public DeviceConnectionController connectionController() {
            return connectionController;
        }

        @Override
        public DeviceIdentityStore ensureDeviceIdentityStore() {
            return MainActivity.this.ensureDeviceIdentityStore();
        }

        @Override
        public AndroidSpeechBridge ensureSpeechBridge() {
            return MainActivity.this.ensureSpeechBridge();
        }

        @Override
        public AndroidSpeechBridge currentSpeechBridge() {
            return speechBridge;
        }

        @Override
        public AppUpdateManager ensureUpdateManager() {
            return MainActivity.this.ensureUpdateManager();
        }

        @Override
        public DeviceConnectionController.ProvisionalEndpoint activeProvisionalAdd() {
            return activeProvisionalAdd;
        }

        @Override
        public void clearProvisionalAdd() {
            activeProvisionalAdd = null;
            runOnUiThread(() -> ActivityTransitionExtras.clearProvisional(getIntent()));
        }

        @Override
        public void refreshOfflineProfiles() {
            localHubCoordinator.refreshProfilesOnUiThread();
        }

        @Override
        public void applyAppearanceToShellViews() {
            MainActivity.this.applyAppearanceToShellViews();
        }

        @Override
        public void notifyAppReady() {
            runOnUiThread(() -> {
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                if (backgroundReload.isActive()) {
                    scheduleBackgroundReloadDismiss();
                    return;
                }
                coldSplash.markReady();
            });
        }

        @Override
        public void onSoftRefreshResult(long generation, String outcome) {
            handleSoftRefreshResult(generation, outcome);
        }

        @Override
        public void openConnections() {
            runOnUiThread(() -> {
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                boolean wasProvisional = activeProvisionalAdd != null;
                activeProvisionalAdd = null;
                pendingTargetEntryPath = null;
                ActivityTransitionExtras.clearProvisional(getIntent());
                ActivityTransitionExtras.clearTargetEntryPath(getIntent());
                boolean originMatchesActive = profiles.hasActiveEndpoint()
                    && gateOrigin != null
                    && gateOrigin.equals(profiles.activeOrigin());
                localHubCoordinator.openConnections(wasProvisional, originMatchesActive, sessionLoaded);
            });
        }

        @Override
        public void openConnectionsWithNotice(String deviceId, String errorCode, String message) {
            runOnUiThread(() -> {
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                activeProvisionalAdd = null;
                pendingTargetEntryPath = null;
                ActivityTransitionExtras.clearProvisional(getIntent());
                ActivityTransitionExtras.clearTargetEntryPath(getIntent());
                sessionLoaded = false;
                localHubCoordinator.openConnectionsWithNotice(deviceId, errorCode, message);
            });
        }

        @Override
        public void openClientSettings() {
            runOnUiThread(() -> {
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                boolean originMatchesActive = profiles.hasActiveEndpoint()
                    && gateOrigin != null
                    && gateOrigin.equals(profiles.activeOrigin());
                localHubCoordinator.openClientSettings(
                    activeProvisionalAdd != null, originMatchesActive, sessionLoaded
                );
            });
        }

        @Override
        public void logWarning(String message) {
            Log.w(TAG, message);
        }

        @Override
        public String getNotificationPermissionState() {
            return MainActivity.this.getNotificationPermissionState();
        }

        @Override
        public String requestNotificationPermission() {
            return MainActivity.this.requestNotificationPermission();
        }

        @Override
        public boolean notifyIncomingMessage(String payloadJson) {
            return MainActivity.this.notifyIncomingMessage(payloadJson);
        }

        @Override
        public boolean setBackgroundKeepAlive(boolean enabled) {
            return MainActivity.this.setBackgroundKeepAliveEnabled(enabled);
        }

        @Override
        public String saveImageToGallery(String base64Data, String mimeType, String fileName) {
            return AndroidMediaHelper.saveImageToGallery(
                MainActivity.this, base64Data, mimeType, fileName
            );
        }

        @Override
        public String shareImage(String base64Data, String mimeType, String fileName) {
            return AndroidMediaHelper.shareImage(
                MainActivity.this, base64Data, mimeType, fileName
            );
        }

        @Override
        public String consumePendingShare() {
            return AndroidShareIntake.shared().consumePendingShareJson();
        }

        @Override
        public boolean isVoiceInputSupported() {
            return AndroidSpeechBridge.isSpeechInputSupported(MainActivity.this);
        }

        @Override
        public String startVoiceInput(String requestId, String lang) {
            return MainActivity.this.startVoiceInput(requestId, lang);
        }
    }

    private final class HubCoordinatorHost implements LocalHubCoordinator.Host {
        @Override
        public DeviceConnectionController connectionController() {
            return connectionController;
        }

        @Override
        public int surfaceColorForTheme(String theme) {
            return MainActivity.this.surfaceColorForTheme(theme);
        }

        @Override
        public String appVersionName() {
            return MainActivity.this.appVersionName();
        }

        @Override
        public String defaultDeviceLabel() {
            return MainActivity.this.defaultDeviceLabel();
        }

        @Override
        public AppUpdateManager ensureUpdateManager() {
            return MainActivity.this.ensureUpdateManager();
        }

        @Override
        public void cancelLoadTimeout() {
            loadTimeout.cancel();
        }

        @Override
        public void cancelBackgroundReload() {
            MainActivity.this.cancelBackgroundReload();
        }

        @Override
        public boolean isBackgroundReloadActive() {
            return backgroundReload.isActive();
        }

        @Override
        public void clearProvisionalAdd() {
            activeProvisionalAdd = null;
            pendingTargetEntryPath = null;
            ActivityTransitionExtras.clearProvisional(getIntent());
            ActivityTransitionExtras.clearTargetEntryPath(getIntent());
        }

        @Override
        public void stopMainWebViewLoading() {
            if (bridge != null && bridge.getWebView() != null) {
                bridge.getWebView().stopLoading();
            }
        }

        @Override
        public void setMainWebViewVisibility(int visibility) {
            if (bridge != null && bridge.getWebView() != null) {
                bridge.getWebView().setVisibility(visibility);
            }
        }

        @Override
        public void markPageLoadFailed() {
            pageLoadFailed = true;
        }

        @Override
        public void markSessionUnloaded() {
            sessionLoaded = false;
        }

        @Override
        public boolean isSessionLoaded() {
            return sessionLoaded;
        }

        @Override
        public boolean isNetworkReady() {
            return networkReady;
        }

        @Override
        public void resetRootBackTimer() {
            lastRootBackAt = -1;
        }

        @Override
        public void reloadActiveDevicePage() {
            MainActivity.this.reloadActiveDevicePage();
        }

        @Override
        public void applySystemBarAppearance(String theme) {
            MainActivity.this.applySystemBarAppearance(theme);
        }

        @Override
        public void dispatchClientPreferencesChangedToWebView() {
            MainActivity.this.dispatchClientPreferencesChangedToWebView();
        }

        @Override
        public void openExternal(Uri url) {
            MainActivity.this.openExternal(url);
        }

        @Override
        public void startQrScan() {
            MainActivity.this.startQrScan();
        }

        @Override
        public boolean setBackgroundKeepAlive(boolean enabled) {
            return MainActivity.this.setBackgroundKeepAliveEnabled(enabled);
        }
    }
}
