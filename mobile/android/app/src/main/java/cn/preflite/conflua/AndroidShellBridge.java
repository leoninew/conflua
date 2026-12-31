package cn.preflite.conflua;

import android.webkit.JavascriptInterface;

public final class AndroidShellBridge {

    interface Host {
        String shellInfoJson();

        ServerProfiles profiles();

        DeviceConnectionController connectionController();

        DeviceIdentityStore ensureDeviceIdentityStore();

        AndroidSpeechBridge ensureSpeechBridge();

        AndroidSpeechBridge currentSpeechBridge();

        AppUpdateManager ensureUpdateManager();

        DeviceConnectionController.ProvisionalEndpoint activeProvisionalAdd();

        void clearProvisionalAdd();

        void refreshOfflineProfiles();

        void applyAppearanceToShellViews();

        void notifyAppReady();

        default void onSoftRefreshResult(long generation, String outcome) {}

        void openConnections();

        void openConnectionsWithNotice(String deviceId, String errorCode, String message);

        void openClientSettings();

        void logWarning(String message);

        default String getNotificationPermissionState() {
            return "unsupported";
        }

        default String requestNotificationPermission() {
            return "{\"ok\":true,\"permission\":\"unsupported\",\"pending\":false}";
        }

        default boolean notifyIncomingMessage(String payloadJson) {
            return false;
        }

        default boolean setBackgroundKeepAlive(boolean enabled) {
            return false;
        }

        default String saveImageToGallery(String base64Data, String mimeType, String fileName) {
            return "{\"ok\":false,\"error\":\"save_failed\"}";
        }

        default String shareImage(String base64Data, String mimeType, String fileName) {
            return "{\"ok\":false,\"error\":\"share_failed\"}";
        }

        default String consumePendingShare() {
            return "";
        }

        default boolean isVoiceInputSupported() {
            return false;
        }

        default String startVoiceInput(String requestId, String lang) {
            return "{\"ok\":false,\"error\":\"unsupported\"}";
        }
    }

    private final Host host;

    AndroidShellBridge(Host host) {
        this.host = host;
    }

    @JavascriptInterface
    public String getShellInfo() {
        return host.shellInfoJson();
    }

    @JavascriptInterface
    public String getDeviceIdentity() {
        try {
            DeviceIdentityStore store = host.ensureDeviceIdentityStore();
            if (store == null) {
                host.logWarning("getDeviceIdentity rejected: store unavailable");
                return "";
            }
            return store.getIdentityJsonSafe(host::logWarning);
        } catch (RuntimeException error) {
            host.logWarning("getDeviceIdentity failed: " + error.getClass().getSimpleName());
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
            DeviceIdentityStore store = host.ensureDeviceIdentityStore();
            if (store == null) {
                host.logWarning("signDevicePairingProof rejected: store unavailable");
                return "";
            }
            return store.signPairingProofJsonSafe(
                targetServerDeviceId,
                accessMode,
                issuedAt,
                host::logWarning
            );
        } catch (RuntimeException error) {
            host.logWarning("signDevicePairingProof failed: " + error.getClass().getSimpleName());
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
            DeviceIdentityStore store = host.ensureDeviceIdentityStore();
            if (store == null) {
                host.logWarning("signDeviceAuthChallenge rejected: store unavailable");
                return "";
            }
            return store.signAuthChallengeJsonSafe(
                challengeId,
                nonce,
                targetServerDeviceId,
                accessMode,
                host::logWarning
            );
        } catch (RuntimeException error) {
            host.logWarning("signDeviceAuthChallenge failed: " + error.getClass().getSimpleName());
            return "";
        }
    }

    @JavascriptInterface
    public String syncDeviceEndpointState(
        String mode, String origin, String serverDeviceId, String label, String authState
    ) {
        String normalizedOrigin = GateUrlPolicy.normalizeGatewayInput(origin);
        if (normalizedOrigin == null || (!"lan".equals(mode) && !"gate".equals(mode))) {
            return DeviceConnectionController.errorJson("invalid_device_address");
        }
        String normalizedAuthState = DeviceRecords.normalizeAuthState(authState);
        DeviceConnectionController.ProvisionalEndpoint provisional = host.activeProvisionalAdd();
        ServerProfiles profiles = host.profiles();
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
            DeviceRecords.DeviceSelection saved = profiles.addOrMergeDeviceEndpoint(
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
            host.clearProvisionalAdd();
            host.refreshOfflineProfiles();
            return "{\"ok\":true,\"shellInfo\":" + host.shellInfoJson() + "}";
        }
        DeviceRecords.DeviceSelection result = profiles.syncEndpointState(
            mode, normalizedOrigin, serverDeviceId, label, authState
        );
        if (result != null) {
            host.refreshOfflineProfiles();
        }
        return "{\"ok\":true,\"shellInfo\":" + host.shellInfoJson() + "}";
    }

    @JavascriptInterface
    public String syncDeviceProjects(String deviceIdOrServerDeviceId, String projectsJson) {
        try {
            ServerProfiles profiles = host.profiles();
            if (profiles == null) {
                return DeviceConnectionController.errorJson("unavailable");
            }
            String error = profiles.syncDeviceProjects(deviceIdOrServerDeviceId, projectsJson);
            if (error != null) {
                return DeviceConnectionController.errorJson(error);
            }
            return "{\"ok\":true}";
        } catch (RuntimeException error) {
            host.logWarning("syncDeviceProjects failed: " + error.getClass().getSimpleName());
            return DeviceConnectionController.errorJson("internal_error");
        }
    }

    @JavascriptInterface
    public String getDeviceProjectsIndex() {
        try {
            ServerProfiles profiles = host.profiles();
            if (profiles == null) {
                return DeviceConnectionController.errorJson("unavailable");
            }
            DeviceConnectionController controller = host.connectionController();
            return profiles.buildDeviceProjectsIndexJson(
                controller != null ? controller.snapshotDeviceLiveStatuses() : null
            );
        } catch (RuntimeException error) {
            host.logWarning("getDeviceProjectsIndex failed: " + error.getClass().getSimpleName());
            return DeviceConnectionController.errorJson("internal_error");
        }
    }

    @JavascriptInterface
    public String probeDeviceStatuses() {
        try {
            DeviceConnectionController controller = host.connectionController();
            if (controller == null) {
                return DeviceConnectionController.errorJson("unavailable");
            }
            controller.probeAllEndpointsForStatus();
            return "{\"ok\":true}";
        } catch (RuntimeException error) {
            host.logWarning("probeDeviceStatuses failed: " + error.getClass().getSimpleName());
            return DeviceConnectionController.errorJson("internal_error");
        }
    }

    @JavascriptInterface
    public String connectDeviceProject(String deviceId, String roomId, String repositoryKey) {
        try {
            DeviceConnectionController controller = host.connectionController();
            if (controller == null) {
                return DeviceConnectionController.errorJson("unavailable");
            }
            return controller.connectDeviceProject(deviceId, roomId, repositoryKey);
        } catch (RuntimeException error) {
            host.logWarning("connectDeviceProject failed: " + error.getClass().getSimpleName());
            return DeviceConnectionController.errorJson("internal_error");
        }
    }

    @JavascriptInterface
    public void syncClientPreferences(
        String theme,
        String language,
        String locale,
        boolean autoReadAloud,
        String deviceLabel
    ) {
        host.profiles().syncClientPreferences(theme, language, locale, autoReadAloud, deviceLabel);
        host.applyAppearanceToShellViews();
    }

    @JavascriptInterface
    public void notifyAppReady() {
        host.notifyAppReady();
    }

    @JavascriptInterface
    public void onSoftRefreshResult(long generation, String outcome) {
        try {
            host.onSoftRefreshResult(generation, outcome);
        } catch (RuntimeException error) {
            host.logWarning("onSoftRefreshResult failed: " + error.getClass().getSimpleName());
        }
    }

    @JavascriptInterface
    public boolean speakText(String utteranceId, String text, String lang) {
        AndroidSpeechBridge tts = host.ensureSpeechBridge();
        return tts != null && tts.speak(utteranceId, text, lang);
    }

    @JavascriptInterface
    public void stopSpeaking() {
        AndroidSpeechBridge tts = host.currentSpeechBridge();
        if (tts != null) {
            tts.stop();
        }
    }

    @JavascriptInterface
    public String getAppUpdateState() {
        AppUpdateManager manager = host.ensureUpdateManager();
        return manager != null
            ? manager.getStateJson()
            : DeviceConnectionController.errorJson("unavailable");
    }

    @JavascriptInterface
    public String checkForAppUpdate(boolean manual) {
        AppUpdateManager manager = host.ensureUpdateManager();
        return manager != null
            ? manager.checkForUpdate(manual)
            : DeviceConnectionController.errorJson("unavailable");
    }

    @JavascriptInterface
    public String downloadAppUpdate() {
        AppUpdateManager manager = host.ensureUpdateManager();
        return manager != null
            ? manager.downloadUpdate()
            : DeviceConnectionController.errorJson("unavailable");
    }

    @JavascriptInterface
    public String cancelAppUpdateDownload() {
        AppUpdateManager manager = host.ensureUpdateManager();
        return manager != null
            ? manager.cancelDownload()
            : DeviceConnectionController.errorJson("unavailable");
    }

    @JavascriptInterface
    public String installAppUpdate() {
        AppUpdateManager manager = host.ensureUpdateManager();
        return manager != null
            ? manager.installUpdate()
            : DeviceConnectionController.errorJson("unavailable");
    }

    @JavascriptInterface
    public void openConnections() {
        host.openConnections();
    }

    @JavascriptInterface
    public void openConnectionsWithNotice(String deviceId, String errorCode, String message) {
        host.openConnectionsWithNotice(deviceId, errorCode, message);
    }

    @JavascriptInterface
    public void openClientSettings() {
        host.openClientSettings();
    }

    @JavascriptInterface
    public String getNotificationPermissionState() {
        try {
            return host.getNotificationPermissionState();
        } catch (RuntimeException error) {
            host.logWarning("getNotificationPermissionState failed: " + error.getClass().getSimpleName());
            return "unsupported";
        }
    }

    @JavascriptInterface
    public String requestNotificationPermission() {
        try {
            return host.requestNotificationPermission();
        } catch (RuntimeException error) {
            host.logWarning("requestNotificationPermission failed: " + error.getClass().getSimpleName());
            return "{\"ok\":true,\"permission\":\"unsupported\",\"pending\":false}";
        }
    }

    @JavascriptInterface
    public boolean notifyIncomingMessage(String payloadJson) {
        try {
            return host.notifyIncomingMessage(payloadJson);
        } catch (RuntimeException error) {
            host.logWarning("notifyIncomingMessage failed: " + error.getClass().getSimpleName());
            return false;
        }
    }

    @JavascriptInterface
    public boolean isBackgroundKeepAliveEnabled() {
        try {
            ServerProfiles profiles = host.profiles();
            return profiles != null && profiles.backgroundKeepAlive();
        } catch (RuntimeException error) {
            host.logWarning("isBackgroundKeepAliveEnabled failed: " + error.getClass().getSimpleName());
            return false;
        }
    }

    @JavascriptInterface
    public boolean setBackgroundKeepAlive(boolean enabled) {
        try {
            return host.setBackgroundKeepAlive(enabled);
        } catch (RuntimeException error) {
            host.logWarning("setBackgroundKeepAlive failed: " + error.getClass().getSimpleName());
            return false;
        }
    }

    @JavascriptInterface
    public String saveImageToGallery(String base64Data, String mimeType, String fileName) {
        try {
            return host.saveImageToGallery(base64Data, mimeType, fileName);
        } catch (RuntimeException error) {
            host.logWarning("saveImageToGallery failed: " + error.getClass().getSimpleName());
            return "{\"ok\":false,\"error\":\"save_failed\"}";
        }
    }

    @JavascriptInterface
    public String shareImage(String base64Data, String mimeType, String fileName) {
        try {
            return host.shareImage(base64Data, mimeType, fileName);
        } catch (RuntimeException error) {
            host.logWarning("shareImage failed: " + error.getClass().getSimpleName());
            return "{\"ok\":false,\"error\":\"share_failed\"}";
        }
    }

    @JavascriptInterface
    public String consumePendingShare() {
        try {
            String result = host.consumePendingShare();
            return result != null ? result : "";
        } catch (RuntimeException error) {
            host.logWarning("consumePendingShare failed: " + error.getClass().getSimpleName());
            return "";
        }
    }

    @JavascriptInterface
    public boolean isVoiceInputSupported() {
        try {
            return host.isVoiceInputSupported();
        } catch (RuntimeException error) {
            host.logWarning("isVoiceInputSupported failed: " + error.getClass().getSimpleName());
            return false;
        }
    }

    @JavascriptInterface
    public String startVoiceInput(String requestId, String lang) {
        try {
            return host.startVoiceInput(requestId, lang);
        } catch (RuntimeException error) {
            host.logWarning("startVoiceInput failed: " + error.getClass().getSimpleName());
            return "{\"ok\":false,\"error\":\"launch_failed\"}";
        }
    }
}
