package cn.preflite.conflua;

import android.annotation.SuppressLint;
import android.content.Context;
import android.net.Uri;
import android.webkit.WebResourceRequest;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import java.util.Collections;
import java.util.Map;
import java.util.function.BiConsumer;
import java.util.function.Consumer;
import java.util.function.Supplier;

final class LocalHubPage extends WebView {

    private static final String PAGE_URL = "file:///android_asset/public/index.html";

    static final class Notice {
        final String deviceId;
        final String deviceLabel;
        final String origin;
        final String errorCode;
        final String message;
        final boolean permissionDenied;
        final boolean retryable;

        Notice(
            String deviceId,
            String deviceLabel,
            String origin,
            String errorCode,
            String message,
            boolean permissionDenied,
            boolean retryable
        ) {
            this.deviceId = deviceId != null ? deviceId : "";
            this.deviceLabel = deviceLabel != null ? deviceLabel : "";
            this.origin = origin != null ? origin : "";
            this.errorCode = errorCode != null ? errorCode : "";
            this.message = message != null ? message : "";
            this.permissionDenied = permissionDenied;
            this.retryable = retryable;
        }

        String toJson() {
            return "{"
                + "\"deviceId\":" + SimpleJson.quote(deviceId) + ","
                + "\"deviceLabel\":" + SimpleJson.quote(deviceLabel) + ","
                + "\"origin\":" + SimpleJson.quote(origin) + ","
                + "\"errorCode\":" + SimpleJson.quote(errorCode) + ","
                + "\"message\":" + SimpleJson.quote(message) + ","
                + "\"permissionDenied\":" + permissionDenied + ","
                + "\"retryable\":" + retryable
                + "}";
        }
    }

    private final ServerProfiles profiles;
    private final String appVersion;
    private final String defaultDeviceLabel;
    private final Supplier<String> appUpdateSupplier;
    private final Supplier<Map<String, String>> endpointStatusesSupplier;
    private final Runnable onReadyCallback;

    private long visualStateRequestId = 1L;
    private boolean pageReady;
    private String currentView;
    private boolean canReturn;
    private Notice currentNotice;

    @SuppressLint("SetJavaScriptEnabled")
    LocalHubPage(
        Context context,
        ServerProfiles profiles,
        int surfaceColor,
        String initialView,
        boolean initialCanReturn,
        Notice initialNotice,
        String appVersion,
        String defaultDeviceLabel,
        Supplier<String> appUpdateSupplier,
        Supplier<Map<String, String>> endpointStatusesSupplier,
        Runnable onReadyCallback,
        BiConsumer<String, Uri> action
    ) {
        super(context);
        setBackgroundColor(surfaceColor);
        this.profiles = profiles;
        this.currentView = normalizeView(initialView);
        this.canReturn = initialCanReturn;
        this.currentNotice = initialNotice;
        this.appVersion = appVersion;
        this.defaultDeviceLabel = defaultDeviceLabel;
        this.appUpdateSupplier = appUpdateSupplier;
        this.endpointStatusesSupplier = endpointStatusesSupplier;
        this.onReadyCallback = onReadyCallback;

        getSettings().setJavaScriptEnabled(true);
        getSettings().setAllowFileAccess(false);
        getSettings().setAllowContentAccess(false);
        getSettings().setBlockNetworkLoads(true);
        setWebViewClient(new WebViewClient() {
            @Override
            public void onPageFinished(WebView view, String url) {
                if (PAGE_URL.equals(url)) {
                    pageReady = true;
                    view.evaluateJavascript(
                        "window.showHub(" + buildCurrentPayload() + ")",
                        ignored -> notifyAfterNextPaint(LocalHubPage.this.onReadyCallback)
                    );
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

    boolean canReturn() {
        return canReturn;
    }

    Notice currentNotice() {
        return currentNotice;
    }

    void showHub(String view, boolean canReturn, Notice notice) {
        showHub(view, canReturn, notice, null);
    }

    void showHub(String view, boolean canReturn, Notice notice, Runnable onPainted) {
        this.currentView = normalizeView(view);
        this.canReturn = canReturn;
        this.currentNotice = notice;
        if (!pageReady) {
            return;
        }
        evaluateJavascript(
            "window.showHub(" + buildCurrentPayload() + ")",
            ignored -> notifyAfterNextPaint(onPainted)
        );
    }

    private void notifyAfterNextPaint(Runnable callback) {
        if (callback == null) {
            return;
        }
        long requestId = visualStateRequestId++;
        postVisualStateCallback(requestId, new VisualStateCallback() {
            @Override
            public void onComplete(long completedId) {
                postOnAnimation(callback);
            }
        });
    }

    void showProfiles(ServerProfiles profiles) {
        if (!pageReady) {
            return;
        }
        evaluateJavascript(
            "window.updateDeviceState("
                + profiles.devicesJson() + ","
                + SimpleJson.quote(profiles.activeDeviceId()) + ","
                + SimpleJson.quote(profiles.activeEndpointId())
                + ")",
            null
        );
    }

    void showActionResult(String detailJson) {
        if (pageReady && detailJson != null && !detailJson.isEmpty()) {
            evaluateJavascript("window.showDeviceActionResult(" + detailJson + ")", null);
        }
    }

    void showDevicePending(String deviceId) {
        if (!pageReady) {
            return;
        }
        evaluateJavascript("window.setDeviceActionPending(" + SimpleJson.quote(deviceId) + ")", null);
    }

    void showDeviceRefreshing(String deviceId, String endpointId) {
        if (!pageReady) {
            return;
        }
        evaluateJavascript(buildSetDeviceRefreshingScript(deviceId, endpointId), null);
    }

    static String buildSetDeviceRefreshingScript(String deviceId, String endpointId) {
        return "window.setDeviceRefreshing("
            + SimpleJson.quote(deviceId) + ","
            + SimpleJson.quote(endpointId)
            + ")";
    }

    void showInvalidDeviceAddress(boolean missingServerDeviceId) {
        if (!pageReady) {
            return;
        }
        evaluateJavascript("window.showInvalidDeviceAddress(" + missingServerDeviceId + ")", null);
    }

    void applyScannedDeviceAddress(String normalizedAddress) {
        if (!pageReady || normalizedAddress == null || normalizedAddress.trim().isEmpty()) {
            return;
        }
        evaluateJavascript(buildApplyScannedDeviceAddressScript(normalizedAddress.trim()), null);
    }

    void showQrScanError(String errorCode, String message) {
        if (!pageReady) {
            return;
        }
        evaluateJavascript(buildShowQrScanErrorScript(errorCode, message), null);
    }

    static String buildApplyScannedDeviceAddressScript(String normalizedAddress) {
        String safe = normalizedAddress != null ? normalizedAddress.trim() : "";
        return "window.applyScannedDeviceAddress(" + SimpleJson.quote(safe) + ")";
    }

    static String buildShowQrScanErrorScript(String errorCode, String message) {
        return "window.showQrScanError("
            + SimpleJson.quote(errorCode != null ? errorCode : "") + ","
            + SimpleJson.quote(message != null ? message : "")
            + ")";
    }

    void applyClientPreferences(ServerProfiles profiles) {
        if (!pageReady || profiles == null) {
            return;
        }
        evaluateJavascript(
            "window.applyClientPreferences(" + profiles.buildClientPreferencesEventJson() + ")",
            null
        );
    }

    void updateAppUpdateState(String snapshotJson) {
        if (!pageReady || snapshotJson == null || snapshotJson.trim().isEmpty()) {
            return;
        }
        evaluateJavascript("window.updateAppUpdateState(" + snapshotJson + ")", null);
    }

    void updateEndpointStatus(String endpointId, String status) {
        if (!pageReady || endpointId == null || endpointId.trim().isEmpty()) {
            return;
        }
        evaluateJavascript(
            "window.updateEndpointStatus("
                + SimpleJson.quote(endpointId.trim()) + ","
                + SimpleJson.quote(status != null ? status : "")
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

    private String buildCurrentPayload() {
        String appUpdateJson = appUpdateSupplier != null ? appUpdateSupplier.get() : null;
        Map<String, String> statuses = endpointStatusesSupplier != null
            ? endpointStatusesSupplier.get()
            : Collections.emptyMap();
        return buildShowHubPayload(
            profiles,
            currentView,
            canReturn,
            currentNotice,
            appVersion,
            defaultDeviceLabel,
            appUpdateJson,
            statuses
        );
    }

    static String normalizeView(String view) {
        return "settings".equals(view) ? "settings" : "connections";
    }

    static String buildShowHubPayload(
        ServerProfiles profiles,
        String view,
        boolean canReturn,
        Notice notice,
        String appVersion,
        String defaultDeviceLabel,
        String appUpdateJson,
        Map<String, String> endpointStatuses
    ) {
        String normalizedView = normalizeView(view);
        String resolvedAppUpdate = (appUpdateJson != null && !appUpdateJson.trim().isEmpty())
            ? appUpdateJson
            : "null";
        return "{"
            + "\"view\":" + SimpleJson.quote(normalizedView) + ","
            + "\"canReturn\":" + canReturn + ","
            + "\"notice\":" + (notice != null ? notice.toJson() : "null") + ","
            + "\"appVersion\":" + SimpleJson.quote(appVersion) + ","
            + "\"defaultDeviceLabel\":" + SimpleJson.quote(defaultDeviceLabel) + ","
            + "\"theme\":" + SimpleJson.quote(profiles.theme()) + ","
            + "\"language\":" + SimpleJson.quote(profiles.language()) + ","
            + "\"locale\":" + SimpleJson.quote(profiles.locale()) + ","
            + "\"autoReadAloud\":" + profiles.autoReadAloud() + ","
            + "\"backgroundKeepAlive\":" + profiles.backgroundKeepAlive() + ","
            + "\"deviceLabel\":" + SimpleJson.quote(profiles.clientDeviceLabel()) + ","
            + "\"devices\":" + profiles.devicesJson() + ","
            + "\"activeDeviceId\":" + SimpleJson.quote(profiles.activeDeviceId()) + ","
            + "\"activeEndpointId\":" + SimpleJson.quote(profiles.activeEndpointId()) + ","
            + "\"endpointStatuses\":" + buildEndpointStatusesJson(endpointStatuses) + ","
            + "\"appUpdate\":" + resolvedAppUpdate
            + "}";
    }

    private static String buildEndpointStatusesJson(Map<String, String> endpointStatuses) {
        if (endpointStatuses == null || endpointStatuses.isEmpty()) {
            return "{}";
        }
        StringBuilder out = new StringBuilder("{");
        boolean first = true;
        for (Map.Entry<String, String> entry : endpointStatuses.entrySet()) {
            String key = entry.getKey();
            String value = entry.getValue();
            if (key == null || key.isEmpty() || value == null || value.isEmpty()) {
                continue;
            }
            if (!first) {
                out.append(',');
            }
            first = false;
            out.append(SimpleJson.quote(key)).append(':').append(SimpleJson.quote(value));
        }
        out.append('}');
        return out.toString();
    }
}
