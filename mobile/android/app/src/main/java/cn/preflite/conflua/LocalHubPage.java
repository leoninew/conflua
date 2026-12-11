package cn.preflite.conflua;

import android.annotation.SuppressLint;
import android.content.Context;
import android.net.Uri;
import android.webkit.WebResourceRequest;
import android.webkit.WebView;
import android.webkit.WebViewClient;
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

    private boolean pageReady;
    private String currentView;
    private boolean canReturn;
    private Notice currentNotice;

    @SuppressLint("SetJavaScriptEnabled")
    LocalHubPage(
        Context context,
        ServerProfiles profiles,
        String initialView,
        boolean initialCanReturn,
        Notice initialNotice,
        String appVersion,
        String defaultDeviceLabel,
        Supplier<String> appUpdateSupplier,
        BiConsumer<String, Uri> action
    ) {
        super(context);
        this.profiles = profiles;
        this.currentView = normalizeView(initialView);
        this.canReturn = initialCanReturn;
        this.currentNotice = initialNotice;
        this.appVersion = appVersion;
        this.defaultDeviceLabel = defaultDeviceLabel;
        this.appUpdateSupplier = appUpdateSupplier;

        getSettings().setJavaScriptEnabled(true);
        getSettings().setAllowFileAccess(false);
        getSettings().setAllowContentAccess(false);
        getSettings().setBlockNetworkLoads(true);
        setWebViewClient(new WebViewClient() {
            @Override
            public void onPageFinished(WebView view, String url) {
                if (PAGE_URL.equals(url)) {
                    pageReady = true;
                    view.evaluateJavascript("window.showHub(" + buildCurrentPayload() + ")", null);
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
        this.currentView = normalizeView(view);
        this.canReturn = canReturn;
        this.currentNotice = notice;
        if (!pageReady) {
            return;
        }
        evaluateJavascript("window.showHub(" + buildCurrentPayload() + ")", null);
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

    void showInvalidDeviceAddress(boolean missingInstanceId) {
        if (!pageReady) {
            return;
        }
        evaluateJavascript("window.showInvalidDeviceAddress(" + missingInstanceId + ")", null);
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
        return buildShowHubPayload(
            profiles,
            currentView,
            canReturn,
            currentNotice,
            appVersion,
            defaultDeviceLabel,
            appUpdateJson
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
        String appUpdateJson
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
            + "\"deviceLabel\":" + SimpleJson.quote(profiles.clientDeviceLabel()) + ","
            + "\"devices\":" + profiles.devicesJson() + ","
            + "\"activeDeviceId\":" + SimpleJson.quote(profiles.activeDeviceId()) + ","
            + "\"activeEndpointId\":" + SimpleJson.quote(profiles.activeEndpointId()) + ","
            + "\"appUpdate\":" + resolvedAppUpdate
            + "}";
    }
}
