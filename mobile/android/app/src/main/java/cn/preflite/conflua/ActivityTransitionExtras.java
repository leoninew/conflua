package cn.preflite.conflua;

import android.content.Intent;

final class ActivityTransitionExtras {

    static final String EXTRA_SKIP_STARTUP_PROBE = "cn.preflite.conflua.EXTRA_SKIP_STARTUP_PROBE";
    static final String EXTRA_TRANSITION_CURTAIN = "cn.preflite.conflua.EXTRA_TRANSITION_CURTAIN";
    static final String EXTRA_INITIAL_VIEW = "cn.preflite.conflua.EXTRA_INITIAL_VIEW";
    static final String EXTRA_TARGET_ENTRY_PATH = "cn.preflite.conflua.EXTRA_TARGET_ENTRY_PATH";
    static final String EXTRA_NOTIFICATION_DEVICE_ID =
        "cn.preflite.conflua.EXTRA_NOTIFICATION_DEVICE_ID";
    static final String EXTRA_PROVISIONAL_MODE = "cn.preflite.conflua.EXTRA_PROVISIONAL_MODE";
    static final String EXTRA_PROVISIONAL_ORIGIN = "cn.preflite.conflua.EXTRA_PROVISIONAL_ORIGIN";
    static final String EXTRA_PROVISIONAL_SERVER_DEVICE_ID =
        "cn.preflite.conflua.EXTRA_PROVISIONAL_SERVER_DEVICE_ID";
    static final String EXTRA_PROVISIONAL_LABEL = "cn.preflite.conflua.EXTRA_PROVISIONAL_LABEL";
    static final String EXTRA_PROVISIONAL_EXPLICIT_LABEL =
        "cn.preflite.conflua.EXTRA_PROVISIONAL_EXPLICIT_LABEL";
    static final String EXTRA_PROVISIONAL_CONNECT_NOW =
        "cn.preflite.conflua.EXTRA_PROVISIONAL_CONNECT_NOW";

    private ActivityTransitionExtras() {}

    static void writeProvisional(Intent intent, DeviceConnectionController.ProvisionalEndpoint provisional) {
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

    static void clearProvisional(Intent intent) {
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

    static DeviceConnectionController.ProvisionalEndpoint consumeProvisional(Intent intent) {
        if (intent == null || !intent.hasExtra(EXTRA_PROVISIONAL_ORIGIN)) {
            return null;
        }
        String mode = intent.getStringExtra(EXTRA_PROVISIONAL_MODE);
        String rawOrigin = intent.getStringExtra(EXTRA_PROVISIONAL_ORIGIN);
        String serverDeviceId = intent.getStringExtra(EXTRA_PROVISIONAL_SERVER_DEVICE_ID);
        String label = intent.getStringExtra(EXTRA_PROVISIONAL_LABEL);
        boolean explicitLabel = intent.getBooleanExtra(EXTRA_PROVISIONAL_EXPLICIT_LABEL, false);
        boolean connectNow = intent.getBooleanExtra(EXTRA_PROVISIONAL_CONNECT_NOW, true);
        clearProvisional(intent);
        return parseProvisional(mode, rawOrigin, serverDeviceId, label, explicitLabel, connectNow);
    }

    static DeviceConnectionController.ProvisionalEndpoint parseProvisional(
        String mode,
        String rawOrigin,
        String serverDeviceId,
        String label,
        boolean explicitLabel,
        boolean connectNow
    ) {
        String origin = GateUrlPolicy.normalizeGatewayInput(rawOrigin);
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

    static boolean consumeSkipStartupProbe(Intent intent) {
        if (intent == null || !intent.getBooleanExtra(EXTRA_SKIP_STARTUP_PROBE, false)) {
            return false;
        }
        intent.removeExtra(EXTRA_SKIP_STARTUP_PROBE);
        return true;
    }

    static void markSkipStartupProbe(Intent intent) {
        if (intent != null) {
            intent.putExtra(EXTRA_SKIP_STARTUP_PROBE, true);
        }
    }

    static boolean consumeTransitionCurtain(Intent intent) {
        if (intent == null || !intent.getBooleanExtra(EXTRA_TRANSITION_CURTAIN, false)) {
            return false;
        }
        intent.removeExtra(EXTRA_TRANSITION_CURTAIN);
        return true;
    }

    static void markTransitionCurtain(Intent intent) {
        if (intent != null) {
            intent.putExtra(EXTRA_TRANSITION_CURTAIN, true);
        }
    }

    static void writeInitialView(Intent intent, String view) {
        if (intent != null) {
            intent.putExtra(EXTRA_INITIAL_VIEW, parseInitialView(view));
        }
    }

    static String consumeInitialView(Intent intent) {
        if (intent == null || !intent.hasExtra(EXTRA_INITIAL_VIEW)) {
            return null;
        }
        String raw = intent.getStringExtra(EXTRA_INITIAL_VIEW);
        intent.removeExtra(EXTRA_INITIAL_VIEW);
        return parseInitialView(raw);
    }

    static String parseInitialView(String rawView) {
        return LocalHubPage.normalizeView(rawView);
    }

    static void writeTargetEntryPath(Intent intent, String targetPath) {
        if (intent == null) {
            return;
        }
        String safePath = DeviceTargetRoutePolicy.sanitizeTargetEntryPath(targetPath);
        if (safePath != null) {
            intent.putExtra(EXTRA_TARGET_ENTRY_PATH, safePath);
        } else {
            intent.removeExtra(EXTRA_TARGET_ENTRY_PATH);
        }
    }

    static void clearTargetEntryPath(Intent intent) {
        if (intent != null) {
            intent.removeExtra(EXTRA_TARGET_ENTRY_PATH);
        }
    }

    static String consumeTargetEntryPath(Intent intent) {
        if (intent == null || !intent.hasExtra(EXTRA_TARGET_ENTRY_PATH)) {
            return null;
        }
        String raw = intent.getStringExtra(EXTRA_TARGET_ENTRY_PATH);
        intent.removeExtra(EXTRA_TARGET_ENTRY_PATH);
        return DeviceTargetRoutePolicy.sanitizeTargetEntryPath(raw);
    }

    static void writeNotificationTarget(Intent intent, String deviceId, String targetPath) {
        if (intent == null) {
            return;
        }
        String trimmedId = deviceId != null ? deviceId.trim() : "";
        if (!trimmedId.isEmpty()) {
            intent.putExtra(EXTRA_NOTIFICATION_DEVICE_ID, trimmedId);
        } else {
            intent.removeExtra(EXTRA_NOTIFICATION_DEVICE_ID);
        }
        writeTargetEntryPath(intent, targetPath);
    }

    static String consumeNotificationDeviceId(Intent intent) {
        if (intent == null || !intent.hasExtra(EXTRA_NOTIFICATION_DEVICE_ID)) {
            return null;
        }
        String raw = intent.getStringExtra(EXTRA_NOTIFICATION_DEVICE_ID);
        intent.removeExtra(EXTRA_NOTIFICATION_DEVICE_ID);
        if (raw == null) {
            return null;
        }
        String trimmed = raw.trim();
        return trimmed.isEmpty() ? null : trimmed;
    }
}
