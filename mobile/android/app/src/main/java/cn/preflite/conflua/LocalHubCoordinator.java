package cn.preflite.conflua;

import android.app.Activity;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.util.TypedValue;
import android.view.View;
import android.view.ViewGroup;
import android.view.animation.AccelerateInterpolator;
import android.view.animation.DecelerateInterpolator;
import java.util.LinkedHashMap;
import java.util.Map;

final class LocalHubCoordinator {

    private static final long HUB_ENTER_DURATION_MS = 180L;
    private static final long HUB_EXIT_DURATION_MS = 150L;
    private static final int HUB_ENTER_OFFSET_DP = 14;
    private static final int HUB_EXIT_OFFSET_DP = 10;
    static final long IDLE_RECLAIM_DELAY_MS = 60_000L;

    interface Scheduler {
        void schedule(Runnable task, long delayMs);

        void cancel(Runnable task);
    }

    static final class IdleReclaimer {
        private final Scheduler scheduler;
        private final long delayMs;
        private long generation;
        private Runnable pendingTask;

        IdleReclaimer(Scheduler scheduler, long delayMs) {
            if (scheduler == null) {
                throw new IllegalArgumentException("scheduler is required");
            }
            if (delayMs <= 0L) {
                throw new IllegalArgumentException("delayMs must be positive");
            }
            this.scheduler = scheduler;
            this.delayMs = delayMs;
        }

        void schedule(Runnable onIdle) {
            cancel();
            if (onIdle == null) {
                return;
            }
            long expectedGen = ++generation;
            Runnable task = () -> {
                if (generation != expectedGen) {
                    return;
                }
                pendingTask = null;
                onIdle.run();
            };
            pendingTask = task;
            scheduler.schedule(task, delayMs);
        }

        void cancel() {
            generation++;
            if (pendingTask != null) {
                scheduler.cancel(pendingTask);
                pendingTask = null;
            }
        }

        boolean isScheduled() {
            return pendingTask != null;
        }

        long delayMs() {
            return delayMs;
        }
    }

    interface Host {
        DeviceConnectionController connectionController();

        int surfaceColorForTheme(String theme);

        String appVersionName();

        String defaultDeviceLabel();

        AppUpdateManager ensureUpdateManager();

        void cancelLoadTimeout();

        void cancelBackgroundReload();

        boolean isBackgroundReloadActive();

        void clearProvisionalAdd();

        void stopMainWebViewLoading();

        void setMainWebViewVisibility(int visibility);

        void markPageLoadFailed();

        void markSessionUnloaded();

        boolean isSessionLoaded();

        boolean isNetworkReady();

        void resetRootBackTimer();

        void reloadActiveDevicePage();

        void applySystemBarAppearance(String theme);

        void dispatchClientPreferencesChangedToWebView();

        void openExternal(Uri url);

        void startQrScan();

        default boolean setBackgroundKeepAlive(boolean enabled) {
            return false;
        }
    }

    private final Activity activity;
    private final ServerProfiles profiles;
    private final ColdSplashOverlay coldSplash;
    private final Host host;
    private final IdleReclaimer idleReclaimer;
    private final Map<String, String> endpointLiveStatuses = new LinkedHashMap<>();
    private LocalHubPage localHub;
    private boolean localHubVisible;
    private long localHubTransitionGen;
    private String pendingLocalHubView = "connections";
    private volatile String failedUrl;
    private boolean localNetworkPermissionDenied;

    LocalHubCoordinator(
        Activity activity,
        ServerProfiles profiles,
        ColdSplashOverlay coldSplash,
        Host host
    ) {
        this(activity, profiles, coldSplash, host, createMainLooperScheduler(), IDLE_RECLAIM_DELAY_MS);
    }

    LocalHubCoordinator(
        Activity activity,
        ServerProfiles profiles,
        ColdSplashOverlay coldSplash,
        Host host,
        Scheduler scheduler,
        long idleReclaimDelayMs
    ) {
        this.activity = activity;
        this.profiles = profiles;
        this.coldSplash = coldSplash;
        this.host = host;
        this.idleReclaimer = new IdleReclaimer(scheduler, idleReclaimDelayMs);
    }

    private static Scheduler createMainLooperScheduler() {
        Handler handler = new Handler(Looper.getMainLooper());
        return new Scheduler() {
            @Override
            public void schedule(Runnable task, long delayMs) {
                handler.postDelayed(task, delayMs);
            }

            @Override
            public void cancel(Runnable task) {
                handler.removeCallbacks(task);
            }
        };
    }

    private boolean isUiAlive() {
        return !activity.isFinishing() && !activity.isDestroyed();
    }

    boolean isVisible() {
        return localHub != null && localHubVisible;
    }

    String failedUrl() {
        return failedUrl;
    }

    void clearFailedUrl() {
        failedUrl = null;
    }

    boolean isLocalNetworkPermissionDenied() {
        return localNetworkPermissionDenied;
    }

    void setLocalNetworkPermissionDenied(boolean denied) {
        this.localNetworkPermissionDenied = denied;
    }

    void setBackgroundColor(int surfaceColor) {
        if (localHub != null) {
            localHub.setBackgroundColor(surfaceColor);
        }
    }

    void refreshProfilesOnUiThread() {
        activity.runOnUiThread(() -> {
            if (localHub != null) {
                localHub.showProfiles(profiles);
            }
        });
    }

    void applyClientPreferences() {
        if (localHub != null) {
            localHub.applyClientPreferences(profiles);
        }
    }

    void updateAppUpdateState(String snapshotJson) {
        if (localHub != null) {
            localHub.updateAppUpdateState(snapshotJson);
        }
    }

    void setDevicePending(String deviceId) {
        if (localHub != null) {
            localHub.showDevicePending(deviceId);
        }
    }

    void setDeviceRefreshing(String deviceId, String endpointId) {
        if (localHub != null) {
            localHub.showDeviceRefreshing(deviceId, endpointId);
        }
    }

    void dispatchActionResult(String detailJson) {
        if (localHub != null) {
            localHub.showDevicePending(null);
            localHub.showProfiles(profiles);
            localHub.showActionResult(detailJson);
        }
    }

    void applyScannedAddress(String normalizedAddress) {
        if (!isUiAlive()
            || localHub == null
            || normalizedAddress == null
            || normalizedAddress.trim().isEmpty()) {
            return;
        }
        localHub.applyScannedDeviceAddress(normalizedAddress.trim());
    }

    void showQrScanError(String errorCode, String message) {
        if (!isUiAlive() || localHub == null) {
            return;
        }
        localHub.showQrScanError(errorCode, message);
    }

    void markEndpointOnline(String endpointId) {
        if (endpointId != null && !endpointId.trim().isEmpty()) {
            endpointLiveStatuses.put(endpointId.trim(), "online");
        }
    }

    void onEndpointOnlineStatus(String endpointId, String status) {
        if (endpointId == null || endpointId.trim().isEmpty()) {
            return;
        }
        String trimmedId = endpointId.trim();
        activity.runOnUiThread(() -> {
            if (!isUiAlive()) {
                return;
            }
            if (status == null || status.trim().isEmpty()) {
                endpointLiveStatuses.remove(trimmedId);
            } else {
                endpointLiveStatuses.put(trimmedId, status.trim());
            }
            if (localHub != null) {
                localHub.updateEndpointStatus(trimmedId, status != null ? status.trim() : "");
            }
        });
    }

    void openConnections(boolean wasProvisional, boolean originMatchesActive, boolean sessionLoaded) {
        host.cancelBackgroundReload();
        boolean canReturn = !wasProvisional && originMatchesActive && sessionLoaded && failedUrl == null;
        show("connections", canReturn, null);
    }

    void openClientSettings(boolean hasProvisional, boolean originMatchesActive, boolean sessionLoaded) {
        boolean canReturn = !hasProvisional && originMatchesActive && sessionLoaded && failedUrl == null;
        show("settings", canReturn, null);
    }

    void openConnectionsWithNotice(String deviceId, String errorCode, String message) {
        host.cancelBackgroundReload();
        DeviceRecords.DeviceRecord matched = profiles.findDeviceByIdOrServerDeviceId(deviceId);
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
            : activity.getString(R.string.gateway_probe_unreachable);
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
        show("connections", false, notice);
    }

    void showStartupProbeFailure(
        String deviceId,
        String deviceLabel,
        String origin,
        String errorCode,
        String message,
        boolean permissionDenied
    ) {
        activity.runOnUiThread(() -> {
            if (!isUiAlive()) {
                return;
            }
            host.cancelBackgroundReload();
            host.markSessionUnloaded();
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
            show("connections", false, notice);
        });
    }

    void showWithError(
        String url,
        String errorCode,
        String reason,
        boolean permissionDenied
    ) {
        boolean wasBackgroundReload = host.isBackgroundReloadActive();
        host.cancelBackgroundReload();
        host.cancelLoadTimeout();
        host.clearProvisionalAdd();
        if (!isUiAlive()) {
            return;
        }
        host.markPageLoadFailed();
        host.markSessionUnloaded();
        if (isVisible() && failedUrl != null && !wasBackgroundReload) {
            return;
        }
        String targetOrigin = (url != null && !url.isEmpty()) ? url : profiles.activeOrigin();
        failedUrl = targetOrigin;
        localNetworkPermissionDenied = permissionDenied;
        host.stopMainWebViewLoading();
        DeviceRecords.DeviceRecord active = profiles.activeDevice();
        DeviceRecords.EndpointRecord activeEp = profiles.activeEndpoint();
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
        show("connections", false, notice);
    }

    void show(String view, boolean canReturn, LocalHubPage.Notice notice) {
        idleReclaimer.cancel();
        host.cancelLoadTimeout();
        if (!isUiAlive()) {
            return;
        }
        String normalizedView = LocalHubPage.normalizeView(view);
        boolean wasVisible = isVisible();
        localHubVisible = true;
        pendingLocalHubView = normalizedView;
        long transitionGen = ++localHubTransitionGen;

        if (localHub != null) {
            localHub.setBackgroundColor(host.surfaceColorForTheme(profiles.theme()));
            if (wasVisible) {
                localHub.showHub(normalizedView, canReturn, notice);
                if ("connections".equals(normalizedView) && host.connectionController() != null) {
                    host.connectionController().probeAllEndpointsForStatus();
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
                () -> revealWhenPainted(transitionGen, normalizedView)
            );
            return;
        }

        localHub = new LocalHubPage(
            activity,
            profiles,
            host.surfaceColorForTheme(profiles.theme()),
            normalizedView,
            canReturn,
            notice,
            host.appVersionName(),
            host.defaultDeviceLabel(),
            () -> {
                AppUpdateManager manager = host.ensureUpdateManager();
                return manager != null ? manager.getStateJson() : null;
            },
            () -> new LinkedHashMap<>(endpointLiveStatuses),
            () -> revealWhenPainted(localHubTransitionGen, pendingLocalHubView),
            this::handleAction
        );
        localHub.setAlpha(0f);
        ViewGroup content = activity.findViewById(android.R.id.content);
        content.addView(
            localHub,
            new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        );
        if (coldSplash.isActive()) {
            coldSplash.bringToFront();
        }
    }

    void dismiss() {
        dismiss(true);
    }

    void dismiss(boolean animate) {
        host.cancelBackgroundReload();
        boolean wasVisible = isVisible();
        localHubVisible = false;
        long transitionGen = ++localHubTransitionGen;
        DeviceConnectionController controller = host.connectionController();
        if (controller != null) {
            controller.cancelPendingPanelRequests();
            controller.cancelStatusProbes();
        }
        failedUrl = null;
        host.setMainWebViewVisibility(View.VISIBLE);
        if (localHub == null) {
            idleReclaimer.cancel();
            return;
        }
        idleReclaimer.schedule(this::reclaimIdleHub);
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

    void destroy() {
        idleReclaimer.cancel();
        localHubVisible = false;
        localHubTransitionGen++;
        DeviceConnectionController controller = host.connectionController();
        if (controller != null) {
            controller.cancelPendingPanelRequests();
            controller.cancelStatusProbes();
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

    private void reclaimIdleHub() {
        if (!isUiAlive() || localHub == null || localHubVisible) {
            return;
        }
        if (host.isBackgroundReloadActive()) {
            idleReclaimer.schedule(this::reclaimIdleHub);
            return;
        }
        localHub.animate().cancel();
        if (localHub.getParent() instanceof ViewGroup parent) {
            parent.removeView(localHub);
        }
        localHub.destroy();
        localHub = null;
    }

    boolean handleBack(Runnable onBackComplete, Runnable onRootBack) {
        if (!isVisible()) {
            return false;
        }
        boolean canReturn = localHub.canReturn();
        localHub.handleBack(consumed -> {
            onBackComplete.run();
            if (!isUiAlive() || !isVisible()) {
                return;
            }
            if (consumed) {
                host.resetRootBackTimer();
            } else if (host.isBackgroundReloadActive()) {
                cancelBackgroundReloadAndStay();
            } else if (canReturn && host.isSessionLoaded()) {
                host.resetRootBackTimer();
                dismiss();
            } else {
                onRootBack.run();
            }
        });
        return true;
    }

    private void cancelBackgroundReloadAndStay() {
        host.cancelBackgroundReload();
        host.resetRootBackTimer();
        if (localHub != null && !host.isSessionLoaded()) {
            localHub.showHub("connections", false, localHub.currentNotice());
        }
    }

    private void revealWhenPainted(long transitionGen, String normalizedView) {
        if (!isUiAlive()
            || localHub == null
            || !localHubVisible
            || transitionGen != localHubTransitionGen) {
            return;
        }
        DeviceConnectionController controller = host.connectionController();
        if ("connections".equals(normalizedView) && controller != null) {
            controller.probeAllEndpointsForStatus();
        }
        if (coldSplash.isActive()) {
            localHub.animate().cancel();
            localHub.setVisibility(View.VISIBLE);
            localHub.setAlpha(1f);
            localHub.setTranslationY(0f);
            if (!host.isBackgroundReloadActive()) {
                host.setMainWebViewVisibility(View.INVISIBLE);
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
                if (!isUiAlive()
                    || !localHubVisible
                    || transitionGen != localHubTransitionGen
                    || host.isBackgroundReloadActive()) {
                    return;
                }
                host.setMainWebViewVisibility(View.INVISIBLE);
            })
            .start();
    }

    private void retryDevice(String requestedDeviceId) {
        if (!isVisible() || localHub == null || !isUiAlive()) {
            return;
        }
        LocalHubPage.Notice notice = localHub.currentNotice();
        String candidateId = (requestedDeviceId != null && !requestedDeviceId.trim().isEmpty())
            ? requestedDeviceId.trim()
            : (notice != null && notice.deviceId != null && !notice.deviceId.isEmpty()
                ? notice.deviceId
                : profiles.activeDeviceId());
        DeviceRecords.DeviceRecord target = profiles.findDeviceByIdOrServerDeviceId(candidateId);
        if (target == null) {
            return;
        }
        host.connectionController().connectDevice(target.id, null);
    }

    private void handleAction(String action, Uri url) {
        if (!isVisible() || localHub == null || !isUiAlive() || action == null) {
            return;
        }
        DeviceConnectionController controller = host.connectionController();
        switch (action) {
            case "/close" -> {
                if (host.isBackgroundReloadActive()) {
                    cancelBackgroundReloadAndStay();
                    return;
                }
                if (localHub.canReturn() && host.isSessionLoaded()) {
                    host.resetRootBackTimer();
                    dismiss();
                }
            }
            case "/retry" -> {
                host.cancelBackgroundReload();
                retryDevice(url.getQueryParameter("id"));
            }
            case "/refresh" -> {
                String requestedId = url.getQueryParameter("id");
                String requestedEndpointId = url.getQueryParameter("endpointId");
                boolean hasDeviceParam = requestedId != null && !requestedId.trim().isEmpty();
                boolean hasEndpointParam = requestedEndpointId != null && !requestedEndpointId.trim().isEmpty();
                boolean matchesActive = (!hasDeviceParam || requestedId.trim().equals(profiles.activeDeviceId()))
                    && (!hasEndpointParam || requestedEndpointId.trim().equals(profiles.activeEndpointId()));
                if (matchesActive && host.isBackgroundReloadActive()) {
                    return;
                }
                if (matchesActive
                    && failedUrl == null
                    && host.isSessionLoaded()
                    && host.isNetworkReady()
                    && localHub.currentNotice() == null) {
                    host.reloadActiveDevicePage();
                } else if (hasDeviceParam) {
                    controller.probeSingleEndpointForStatus(
                        requestedId.trim(),
                        hasEndpointParam ? requestedEndpointId.trim() : null
                    );
                } else {
                    controller.probeAllEndpointsForStatus();
                }
            }
            case "/add-device" -> {
                host.cancelBackgroundReload();
                String response = controller.addDeviceAddress(
                    url.getQueryParameter("address"),
                    url.getQueryParameter("label"),
                    parseConnectParam(url.getQueryParameter("connect"))
                );
                Map<String, Object> result = SimpleJson.parseObject(response);
                if (result != null && Boolean.FALSE.equals(result.get("ok"))) {
                    localHub.showInvalidDeviceAddress("missing_server_device_id".equals(result.get("error")));
                }
            }
            case "/connect-device" -> {
                host.cancelBackgroundReload();
                controller.connectDevice(
                    url.getQueryParameter("id"), null
                );
            }
            case "/connect-endpoint" -> {
                host.cancelBackgroundReload();
                controller.connectDevice(
                    url.getQueryParameter("id"), url.getQueryParameter("endpointId")
                );
            }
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
                String locale = ClientPreferencesStore.resolveLocaleForLanguage(
                    language, url.getQueryParameter("locale")
                );
                boolean autoReadAloud = parseBoolParam(url.getQueryParameter("autoReadAloud"));
                String deviceLabel = url.getQueryParameter("deviceLabel");
                profiles.syncClientPreferences(theme, language, locale, autoReadAloud, deviceLabel);
                host.applySystemBarAppearance(profiles.theme());
                if (localHub != null) {
                    localHub.applyClientPreferences(profiles);
                }
                host.dispatchClientPreferencesChangedToWebView();
            }
            case "/update-check" -> {
                AppUpdateManager manager = host.ensureUpdateManager();
                if (manager != null) {
                    localHub.updateAppUpdateState(manager.checkForUpdate(true));
                }
            }
            case "/update-download" -> {
                AppUpdateManager manager = host.ensureUpdateManager();
                if (manager != null) {
                    localHub.updateAppUpdateState(manager.downloadUpdate());
                }
            }
            case "/update-cancel" -> {
                AppUpdateManager manager = host.ensureUpdateManager();
                if (manager != null) {
                    localHub.updateAppUpdateState(manager.cancelDownload());
                }
            }
            case "/update-install" -> {
                AppUpdateManager manager = host.ensureUpdateManager();
                if (manager != null) {
                    localHub.updateAppUpdateState(manager.installUpdate());
                }
            }
            case "/open-github" -> host.openExternal(
                Uri.parse("https://github.com/" + GitHubReleaseUpdateChecker.GITHUB_REPO)
            );
            case "/scan-qr" -> host.startQrScan();
            case "/set-background-keep-alive" -> {
                boolean enabled = parseBoolParam(url.getQueryParameter("enabled"));
                host.setBackgroundKeepAlive(enabled);
                if (localHub != null) {
                    localHub.applyClientPreferences(profiles);
                }
            }
            default -> {}
        }
    }

    private int dpToPx(int dp) {
        return Math.round(
            TypedValue.applyDimension(
                TypedValue.COMPLEX_UNIT_DIP,
                dp,
                activity.getResources().getDisplayMetrics()
            )
        );
    }

    static boolean parseBoolParam(String param) {
        return "1".equals(param) || "true".equalsIgnoreCase(param);
    }

    static boolean parseConnectParam(String connectParam) {
        return connectParam == null || "1".equals(connectParam) || "true".equalsIgnoreCase(connectParam);
    }
}
