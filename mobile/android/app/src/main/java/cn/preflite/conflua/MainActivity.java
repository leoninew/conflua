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
import java.util.Map;
import org.json.JSONObject;

public class MainActivity extends BridgeActivity {

    private static final String PREFERENCES = "conflua_android";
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
    private DeviceConnectionController connectionController;
    private CookieManager profileCookies;
    private boolean networkReady;
    private String gateOrigin;
    private GateOfflinePage offlinePage;
    private volatile String failedUrl;
    private boolean localNetworkPermissionDenied;
    private long lastRootBackAt = -1;
    private boolean backInProgress;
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
            if (connectionController != null && connectionController.onLocalNetworkPermissionResult(granted)) {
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
        coldSplash.arm(savedInstanceState == null);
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
    public void onConfigurationChanged(Configuration newConfig) {
        super.onConfigurationChanged(newConfig);
        if (profiles != null) {
            applySystemBarAppearance(profiles.theme());
        }
    }

    @Override
    protected void load() {
        profiles = new ServerProfiles(getSharedPreferences(PREFERENCES, MODE_PRIVATE));
        connectionController = new DeviceConnectionController(
            profiles,
            new ControllerHost(),
            new GatewayReachabilityProbe()
        );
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
                if (isFinishing() || isDestroyed()) {
                    return;
                }
                networkReady = true;
                loadTimeout.start(origin);
                webView.start(gateOrigin, profiles.activeEntryUrl());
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
            if (offlinePage != null) {
                offlinePage.showDevicePending(deviceId);
            }
        }

        @Override
        public void applyActivation(ServerProfiles.DeviceSelection selection) {
            applyDeviceActivation(selection);
        }

        @Override
        public void dispatchActionResult(String detailJson) {
            if (offlinePage != null) {
                offlinePage.showDevicePending(null);
                offlinePage.showProfiles(profiles);
                offlinePage.showActionResult(detailJson);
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
            String mode, String origin, String instanceId, String label, String authState
        ) {
            ServerProfiles.DeviceSelection result = profiles.syncEndpointState(
                mode, origin, instanceId, label, authState
            );
            if (result == null) {
                return DeviceConnectionController.errorJson("invalid_device_address");
            }
            refreshOfflineProfilesOnUiThread();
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

    private void applyDeviceActivation(ServerProfiles.DeviceSelection selection) {
        if (selection == null
            || isFinishing()
            || isDestroyed()
            || bridge == null
            || bridge.getWebView() == null) {
            return;
        }
        loadTimeout.cancel();
        if (selection.originChanged || !networkReady) {
            flushCookies();
            dismissOfflinePage();
            recreate();
            return;
        }
        dismissOfflinePage();
        lastRootBackAt = -1;
        String entryUrl = profiles.activeEntryUrl();
        loadTimeout.start(entryUrl);
        bridge.getWebView().loadUrl(entryUrl);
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

    private String shellInfoJson() {
        return profiles.buildShellInfoJson(
            appVersionName(),
            DeviceLabelResolver.resolveDefaultDeviceLabel(getContentResolver())
        );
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
        if (getWindow() == null) {
            return;
        }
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
        if (isFinishing() || isDestroyed()) {
            return;
        }
        if (offlinePage != null && failedUrl != null) {
            return;
        }
        dismissOfflinePage();
        failedUrl = url;
        localNetworkPermissionDenied = permissionDenied;
        bridge.getWebView().stopLoading();
        showPanel(reason, "offline", permissionDenied);
    }

    private void showPanel(String reason, String mode, boolean permissionDenied) {
        loadTimeout.cancel();
        coldSplash.dismiss(false);
        if (offlinePage != null || isFinishing() || isDestroyed()) {
            return;
        }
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
        if (connectionController != null) {
            connectionController.cancelPendingPanelRequests();
        }
        ((ViewGroup) offlinePage.getParent()).removeView(offlinePage);
        offlinePage.destroy();
        offlinePage = null;
        failedUrl = null;
        bridge.getWebView().setVisibility(View.VISIBLE);
    }

    private void retryActiveDevice() {
        if (offlinePage == null || isFinishing() || isDestroyed()) {
            return;
        }
        if (localNetworkPermissionDenied && needsLocalNetworkPermission(gateOrigin)) {
            localNetworkPermission.launch(Manifest.permission.ACCESS_LOCAL_NETWORK);
            return;
        }
        String retryUrl = failedUrl != null ? failedUrl : profiles.activeEntryUrl();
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

    private void reloadActiveDevicePage() {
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
            target = profiles.activeEntryUrl();
            loadTimeout.start(target);
            webView.loadUrl(target);
            return;
        }
        loadTimeout.start(target);
        webView.reload();
    }

    private void panelAction(String action, Uri url) {
        if (offlinePage == null || isFinishing() || isDestroyed() || action == null) {
            return;
        }
        switch (action) {
            case "/retry" -> {
                if (failedUrl != null) {
                    retryActiveDevice();
                }
            }
            case "/refresh" -> {
                if (failedUrl != null) {
                    retryActiveDevice();
                } else {
                    reloadActiveDevicePage();
                }
            }
            case "/cancel" -> {
                if (failedUrl == null) {
                    dismissOfflinePage();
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
                    offlinePage.showInvalidDeviceAddress("missing_instance_id".equals(result.get("error")));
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
                    offlinePage.showProfiles(profiles);
                }
            }
            case "/delete-device" -> {
                if (profiles.removeDevice(url.getQueryParameter("id")) == null) {
                    offlinePage.showProfiles(profiles);
                }
            }
            case "/delete-endpoint" -> {
                if (profiles.removeDeviceEndpoint(
                    url.getQueryParameter("id"), url.getQueryParameter("endpointId")
                ) == null) {
                    offlinePage.showProfiles(profiles);
                }
            }
            default -> {}
        }
    }

    private void handleSystemBack() {
        if (bridge == null) {
            handleRootBack();
            return;
        }
        WebView webView = bridge.getWebView();
        if (offlinePage != null) {
            if (backInProgress) {
                return;
            }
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
        if (backInProgress) {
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
