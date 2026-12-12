package cn.preflite.conflua;

import android.content.SharedPreferences;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;

final class ServerProfiles {

    interface Store {
        String getString(String key, String fallback);

        void save(Map<String, String> values, String... removals);
    }

    static final class EndpointRecord {
        final String id;
        final String mode;
        final String origin;
        final String serverDeviceId;
        final long lastUsedAt;
        final String authState;

        EndpointRecord(
            String id,
            String mode,
            String origin,
            String serverDeviceId,
            long lastUsedAt,
            String authState
        ) {
            this.id = id;
            this.mode = mode;
            this.origin = origin;
            this.serverDeviceId = serverDeviceId;
            this.lastUsedAt = lastUsedAt;
            this.authState = normalizeAuthState(authState);
        }

        String entryUrl() {
            return "gate".equals(mode) ? origin + "/?device=" + serverDeviceId : origin;
        }

        String toJson() {
            return "{\"id\":" + SimpleJson.quote(id)
                + ",\"mode\":" + SimpleJson.quote(mode)
                + ",\"origin\":" + SimpleJson.quote(origin)
                + ",\"serverDeviceId\":" + SimpleJson.quote(serverDeviceId)
                + ",\"lastUsedAt\":" + lastUsedAt
                + ",\"authState\":" + SimpleJson.quote(authState) + "}";
        }
    }

    static final class DeviceRecord {
        final String id;
        final String serverDeviceId;
        final String label;
        final boolean labelCustomized;
        final long lastUsedAt;
        final List<EndpointRecord> endpoints;

        DeviceRecord(
            String id,
            String serverDeviceId,
            String label,
            boolean labelCustomized,
            long lastUsedAt,
            List<EndpointRecord> endpoints
        ) {
            this.id = id;
            this.serverDeviceId = serverDeviceId;
            this.label = label;
            this.labelCustomized = labelCustomized;
            this.lastUsedAt = lastUsedAt;
            this.endpoints = new ArrayList<>(endpoints);
        }

        EndpointRecord endpoint(String endpointId) {
            for (EndpointRecord endpoint : endpoints) {
                if (endpoint.id.equals(endpointId)) {
                    return endpoint;
                }
            }
            return null;
        }

        String toJson() {
            StringBuilder json = new StringBuilder("{\"id\":").append(SimpleJson.quote(id))
                .append(",\"serverDeviceId\":").append(SimpleJson.quote(serverDeviceId))
                .append(",\"label\":").append(SimpleJson.quote(label))
                .append(",\"labelCustomized\":").append(labelCustomized)
                .append(",\"lastUsedAt\":").append(lastUsedAt)
                .append(",\"endpoints\":[");
            for (int index = 0; index < endpoints.size(); index++) {
                if (index > 0) {
                    json.append(',');
                }
                json.append(endpoints.get(index).toJson());
            }
            return json.append("]}").toString();
        }
    }

    static final class DeviceSelection {
        final DeviceRecord device;
        final EndpointRecord endpoint;
        final boolean originChanged;

        DeviceSelection(DeviceRecord device, EndpointRecord endpoint, boolean originChanged) {
            this.device = device;
            this.endpoint = endpoint;
            this.originChanged = originChanged;
        }
    }

    private static final int MAX_LABEL_LENGTH = 80;
    private static final int MAX_CLIENT_DEVICE_LABEL_LENGTH = 64;
    private static final String KEY_DEVICES = "devices";
    private static final String KEY_ACTIVE_DEVICE_ID = "active_device_id";
    private static final String KEY_ACTIVE_ENDPOINT_ID = "active_endpoint_id";
    private static final String KEY_BOOTSTRAP_ORIGIN = "bootstrap_origin";
    private static final String KEY_UI_THEME = "ui_theme";
    private static final String KEY_UI_LOCALE = "ui_locale";
    private static final String KEY_UI_LANGUAGE = "ui_language";
    private static final String KEY_AUTO_READ_ALOUD = "auto_read_aloud";
    private static final String KEY_CLIENT_DEVICE_LABEL = "client_device_label";
    private static final String KEY_CLIENT_PREFS_SYNCED = "client_prefs_synced";

    private static final String LEGACY_KEY_GATEWAYS = "gateways";
    private static final String LEGACY_KEY_ACTIVE_GATEWAY_ID = "active_gateway_id";
    private static final String[] LEGACY_KEYS = {
        LEGACY_KEY_GATEWAYS,
        LEGACY_KEY_ACTIVE_GATEWAY_ID,
        "gate_origin",
        "hosts",
        "active_host_id",
    };

    private final Store store;
    private final Map<String, DeviceRecord> devices = new LinkedHashMap<>();
    private String activeDeviceId;
    private String activeEndpointId;
    private String bootstrapOrigin;
    private String theme;
    private String locale;
    private String language;
    private boolean autoReadAloud;
    private String clientDeviceLabel;
    private boolean clientPrefsSynced;

    ServerProfiles(SharedPreferences preferences) {
        this(new SharedPreferencesStore(preferences));
    }

    ServerProfiles(Store store) {
        this.store = store;
        this.theme = normalizeTheme(store.getString(KEY_UI_THEME, "system"));
        this.locale = normalizeLocale(store.getString(KEY_UI_LOCALE, defaultLocale()));
        this.language = normalizeLanguage(store.getString(KEY_UI_LANGUAGE, "system"));
        this.autoReadAloud = "true".equalsIgnoreCase(store.getString(KEY_AUTO_READ_ALOUD, "false"));
        this.clientDeviceLabel = sanitizeClientDeviceLabel(store.getString(KEY_CLIENT_DEVICE_LABEL, ""));
        this.clientPrefsSynced = "true".equalsIgnoreCase(store.getString(KEY_CLIENT_PREFS_SYNCED, "false"));
        String storedBootstrap = normalizeBootstrapOrigin(store.getString(KEY_BOOTSTRAP_ORIGIN, null));
        this.bootstrapOrigin = storedBootstrap != null ? storedBootstrap : GateUrlPolicy.DEFAULT_ORIGIN;

        String savedDevicesRaw = store.getString(KEY_DEVICES, null);
        if (savedDevicesRaw != null) {
            for (Map<String, Object> raw : SimpleJson.parseObjectArray(savedDevicesRaw)) {
                DeviceRecord device = decodeDevice(raw);
                if (device != null && !device.endpoints.isEmpty()) {
                    mergeStoredDevice(device);
                }
            }
            String storedDeviceValue = store.getString(KEY_ACTIVE_DEVICE_ID, null);
            String storedEndpointValue = store.getString(KEY_ACTIVE_ENDPOINT_ID, null);
            String storedDevice = storedDeviceValue == null || storedDeviceValue.isEmpty() ? null : storedDeviceValue;
            String storedEndpoint = storedEndpointValue == null || storedEndpointValue.isEmpty() ? null : storedEndpointValue;
            DeviceRecord selected = devices.get(storedDevice);
            if (selected != null && selected.endpoint(storedEndpoint) != null) {
                activeDeviceId = storedDevice;
                activeEndpointId = storedEndpoint;
            } else if (!"".equals(storedDeviceValue) && !devices.isEmpty()) {
                DeviceRecord first = listDevices().get(0);
                activeDeviceId = first.id;
                activeEndpointId = first.endpoints.get(0).id;
            }
        } else {
            migrateLegacyGateways(storedBootstrap != null);
        }
        persist();
    }

    private void migrateLegacyGateways(boolean hasExplicitBootstrap) {
        String legacyRaw = store.getString(LEGACY_KEY_GATEWAYS, null);
        String legacyActiveId = store.getString(LEGACY_KEY_ACTIVE_GATEWAY_ID, null);
        if (legacyActiveId != null && legacyActiveId.isEmpty()) {
            legacyActiveId = null;
        }
        String matchedActiveLanId = null;
        boolean matchedActiveHttps = false;
        if (legacyRaw != null) {
            for (Map<String, Object> raw : SimpleJson.parseObjectArray(legacyRaw)) {
                String origin = GateUrlPolicy.normalizeGatewayInput(asString(raw.get("origin")));
                if (origin == null) {
                    continue;
                }
                String storedLabel = sanitizeLabel(asString(raw.get("label")));
                boolean customized = raw.get("labelCustomized") instanceof Boolean flag && flag;
                String label = customized && !storedLabel.isEmpty()
                    ? storedLabel
                    : GateUrlPolicy.defaultLabelForOrigin(origin);
                long lastUsedAt = asLong(raw.get("lastUsedAt"));
                String canonicalId = uuidOf(origin);
                String rawId = asString(raw.get("id"));
                boolean isActiveEntry = legacyActiveId != null
                    && (legacyActiveId.equals(canonicalId) || legacyActiveId.equals(rawId));
                if (origin.startsWith("http://")) {
                    String endpointId = endpointIdOf("lan", origin, "");
                    List<EndpointRecord> endpoints = new ArrayList<>();
                    endpoints.add(new EndpointRecord(
                        endpointId, "lan", origin, "", lastUsedAt, "unknown"
                    ));
                    mergeStoredDevice(new DeviceRecord(
                        endpointId, "", label, customized, lastUsedAt, endpoints
                    ));
                    if (isActiveEntry) {
                        matchedActiveLanId = endpointId;
                    }
                } else if (isActiveEntry && origin.startsWith("https://")) {
                    matchedActiveHttps = true;
                    if (!hasExplicitBootstrap) {
                        bootstrapOrigin = origin;
                    }
                }
            }
        }
        if (matchedActiveLanId != null && devices.containsKey(matchedActiveLanId)) {
            activeDeviceId = matchedActiveLanId;
            activeEndpointId = matchedActiveLanId;
        } else if (!matchedActiveHttps && !devices.isEmpty()) {
            DeviceRecord first = listDevices().get(0);
            activeDeviceId = first.id;
            activeEndpointId = first.endpoints.get(0).id;
        }
    }

    synchronized DeviceRecord activeDevice() {
        return activeDeviceId == null ? null : devices.get(activeDeviceId);
    }

    synchronized EndpointRecord activeEndpoint() {
        DeviceRecord device = activeDevice();
        return device == null ? null : device.endpoint(activeEndpointId);
    }

    synchronized String activeDeviceId() {
        return activeDeviceId;
    }

    synchronized String activeEndpointId() {
        return activeEndpointId;
    }

    synchronized String bootstrapOrigin() {
        return bootstrapOrigin;
    }

    synchronized boolean hasDevices() {
        return !devices.isEmpty();
    }

    synchronized boolean hasActiveEndpoint() {
        return activeEndpoint() != null;
    }

    synchronized int deviceCount() {
        return devices.size();
    }

    synchronized DeviceRecord getDevice(String deviceId) {
        return deviceId == null ? null : devices.get(deviceId);
    }

    synchronized DeviceRecord findDeviceByIdOrServerDeviceId(String idOrServerDeviceId) {
        if (idOrServerDeviceId == null || idOrServerDeviceId.trim().isEmpty()) {
            return activeDevice();
        }
        String trimmed = idOrServerDeviceId.trim();
        DeviceRecord byId = getDevice(trimmed);
        if (byId != null) {
            return byId;
        }
        DeviceRecord byServerDeviceId = findDeviceByServerDeviceId(trimmed);
        return byServerDeviceId != null ? byServerDeviceId : activeDevice();
    }

    synchronized List<DeviceRecord> listDevices() {
        return new ArrayList<>(devices.values());
    }

    synchronized String devicesJson() {
        StringBuilder json = new StringBuilder("[");
        List<DeviceRecord> list = listDevices();
        for (int index = 0; index < list.size(); index++) {
            if (index > 0) {
                json.append(',');
            }
            json.append(list.get(index).toJson());
        }
        return json.append(']').toString();
    }

    synchronized DeviceSelection addOrMergeDeviceEndpoint(
        String mode,
        String rawOrigin,
        String serverDeviceId,
        String rawLabel,
        boolean explicitLabel,
        boolean activate
    ) {
        String origin = GateUrlPolicy.normalizeGatewayInput(rawOrigin);
        if (origin == null
            || (!"lan".equals(mode) && !"gate".equals(mode))
            || ("gate".equals(mode) && !GateUrlPolicy.isValidServerDeviceId(serverDeviceId))) {
            return null;
        }
        String previousOrigin = activeOrigin();
        String resolvedServerDeviceId = "gate".equals(mode) ? serverDeviceId : validServerDeviceIdOrEmpty(serverDeviceId);
        String endpointId = endpointIdOf(mode, origin, resolvedServerDeviceId);
        DeviceRecord target = findDeviceByServerDeviceId(resolvedServerDeviceId);
        DeviceRecord endpointOwner = findDeviceByEndpoint(endpointId);
        if (target == null) {
            target = endpointOwner;
        } else if (endpointOwner != null && !endpointOwner.id.equals(target.id)) {
            boolean combinedCustom = target.labelCustomized || endpointOwner.labelCustomized;
            String combinedLabel = target.labelCustomized
                ? target.label
                : (endpointOwner.labelCustomized ? endpointOwner.label : target.label);
            DeviceRecord merged = target;
            for (EndpointRecord owned : endpointOwner.endpoints) {
                merged = withEndpoint(
                    merged,
                    owned,
                    combinedLabel,
                    combinedCustom,
                    Math.max(merged.lastUsedAt, endpointOwner.lastUsedAt)
                );
            }
            devices.put(merged.id, merged);
            devices.remove(endpointOwner.id);
            if (endpointOwner.id.equals(activeDeviceId)) {
                activeDeviceId = merged.id;
            }
            target = merged;
        }

        String label = sanitizeLabel(rawLabel);
        boolean customized = explicitLabel && !label.isEmpty();
        long timestamp = System.currentTimeMillis();
        String previousAuthState = "unknown";
        if (target == null) {
            String defaultLabel = "gate".equals(mode)
                ? resolvedServerDeviceId
                : GateUrlPolicy.defaultLabelForOrigin(origin);
            label = !label.isEmpty() ? label : defaultLabel;
            target = new DeviceRecord(
                !resolvedServerDeviceId.isEmpty() ? uuidOf("device:" + resolvedServerDeviceId) : endpointId,
                resolvedServerDeviceId,
                label,
                customized,
                timestamp,
                new ArrayList<>()
            );
        } else {
            EndpointRecord existingEndpoint = target.endpoint(endpointId);
            if (existingEndpoint != null) {
                previousAuthState = existingEndpoint.authState;
            }
            if (customized && !resolvedServerDeviceId.isEmpty()) {
                for (DeviceRecord other : listDevices()) {
                    if (resolvedServerDeviceId.equals(other.serverDeviceId)) {
                        devices.put(other.id, withLabel(other, label, true));
                    }
                }
                target = devices.get(target.id);
            }
            label = customized ? label : target.label;
            customized |= target.labelCustomized;
            if (!resolvedServerDeviceId.isEmpty() && !resolvedServerDeviceId.equals(target.serverDeviceId)) {
                target = new DeviceRecord(
                    target.id, resolvedServerDeviceId, label, customized, target.lastUsedAt, target.endpoints
                );
            }
        }
        EndpointRecord endpoint = new EndpointRecord(
            endpointId, mode, origin, resolvedServerDeviceId, timestamp, previousAuthState
        );
        target = withEndpoint(target, endpoint, label, customized, activate ? timestamp : target.lastUsedAt);
        devices.put(target.id, target);
        mergeMatchingDevices(target);
        target = findDeviceByEndpoint(endpointId);
        if (activate) {
            activeDeviceId = target.id;
            activeEndpointId = endpointId;
        }
        persist();
        return new DeviceSelection(target, target.endpoint(endpointId), !previousOrigin.equals(activeOrigin()));
    }

    synchronized DeviceSelection syncEndpointState(
        String mode,
        String rawOrigin,
        String serverDeviceId,
        String remoteLabel,
        String authState
    ) {
        String origin = GateUrlPolicy.normalizeGatewayInput(rawOrigin);
        if (origin == null || (!"lan".equals(mode) && !"gate".equals(mode))) {
            return null;
        }
        String resolvedServerDeviceId = validServerDeviceIdOrEmpty(serverDeviceId);
        if ("gate".equals(mode) && resolvedServerDeviceId.isEmpty()) {
            return null;
        }
        String endpointId = endpointIdOf(mode, origin, resolvedServerDeviceId);
        DeviceRecord target = findDeviceByEndpoint(endpointId);
        if (target == null) {
            if (!"authorized".equals(normalizeAuthState(authState))) {
                return null;
            }
            DeviceSelection created = addOrMergeDeviceEndpoint(
                mode, origin, resolvedServerDeviceId, remoteLabel, false, false
            );
            if (created == null) {
                return null;
            }
            target = created.device;
        }
        EndpointRecord previous = target.endpoint(endpointId);
        String label = sanitizeLabel(remoteLabel);
        if (!target.labelCustomized && !label.isEmpty()) {
            target = withLabel(target, label, false);
        }
        String nextAuthState = (authState == null || authState.isEmpty())
            ? previous.authState
            : normalizeAuthState(authState);
        EndpointRecord updated = new EndpointRecord(
            endpointId,
            mode,
            origin,
            !resolvedServerDeviceId.isEmpty() ? resolvedServerDeviceId : previous.serverDeviceId,
            previous.lastUsedAt,
            nextAuthState
        );
        target = withEndpoint(target, updated, target.label, target.labelCustomized, target.lastUsedAt);
        devices.put(target.id, target);
        if (!updated.serverDeviceId.isEmpty()) {
            target = new DeviceRecord(
                target.id, updated.serverDeviceId, target.label, target.labelCustomized, target.lastUsedAt, target.endpoints
            );
            devices.put(target.id, target);
            mergeMatchingDevices(target);
            target = findDeviceByEndpoint(endpointId);
        }
        persist();
        return new DeviceSelection(target, target.endpoint(endpointId), false);
    }

    synchronized DeviceRecord findDeviceByEndpointId(String endpointId) {
        if (endpointId == null || endpointId.isEmpty()) {
            return null;
        }
        return findDeviceByEndpoint(endpointId);
    }

    synchronized DeviceSelection selectEndpoint(String deviceId, String endpointId) {
        DeviceRecord device = getDevice(deviceId);
        EndpointRecord endpoint = device == null ? null : device.endpoint(endpointId);
        if (endpoint == null) {
            return null;
        }
        String previousOrigin = activeOrigin();
        long timestamp = System.currentTimeMillis();
        EndpointRecord touched = new EndpointRecord(
            endpoint.id, endpoint.mode, endpoint.origin, endpoint.serverDeviceId, timestamp, endpoint.authState
        );
        device = withEndpoint(device, touched, device.label, device.labelCustomized, timestamp);
        devices.put(device.id, device);
        activeDeviceId = device.id;
        activeEndpointId = endpoint.id;
        persist();
        return new DeviceSelection(device, touched, !previousOrigin.equals(activeOrigin()));
    }

    synchronized boolean renameDevice(String deviceId, String rawLabel) {
        DeviceRecord device = getDevice(deviceId);
        String label = sanitizeLabel(rawLabel);
        if (device == null || label.isEmpty()) {
            return false;
        }
        devices.put(device.id, withLabel(device, label, true));
        persist();
        return true;
    }

    synchronized String removeDevice(String deviceId) {
        if (deviceId == null || !devices.containsKey(deviceId)) {
            return "not_found";
        }
        if (deviceId.equals(activeDeviceId)) {
            return "cannot_remove_active";
        }
        devices.remove(deviceId);
        persist();
        return null;
    }

    synchronized String removeDeviceEndpoint(String deviceId, String endpointId) {
        DeviceRecord device = getDevice(deviceId);
        if (device == null || device.endpoint(endpointId) == null) {
            return "not_found";
        }
        if (endpointId.equals(activeEndpointId)) {
            return "cannot_remove_active";
        }
        List<EndpointRecord> remaining = new ArrayList<>(device.endpoints);
        remaining.removeIf(endpoint -> endpoint.id.equals(endpointId));
        if (remaining.isEmpty()) {
            devices.remove(device.id);
        } else {
            devices.put(device.id, new DeviceRecord(
                device.id, device.serverDeviceId, device.label, device.labelCustomized, device.lastUsedAt, remaining
            ));
        }
        persist();
        return null;
    }

    private void mergeStoredDevice(DeviceRecord incoming) {
        DeviceRecord existing = findDeviceByServerDeviceId(incoming.serverDeviceId);
        if (existing == null) {
            existing = findDeviceByEndpoint(incoming.endpoints.get(0).id);
        }
        if (existing == null) {
            devices.put(incoming.id, incoming);
            return;
        }
        DeviceRecord merged = existing;
        for (EndpointRecord endpoint : incoming.endpoints) {
            merged = withEndpoint(merged, endpoint, merged.label, merged.labelCustomized, merged.lastUsedAt);
        }
        if (incoming.labelCustomized && !merged.labelCustomized) {
            merged = withLabel(merged, incoming.label, true);
        }
        if (merged.serverDeviceId.isEmpty() && !incoming.serverDeviceId.isEmpty()) {
            merged = new DeviceRecord(
                merged.id, incoming.serverDeviceId, merged.label, merged.labelCustomized, merged.lastUsedAt, merged.endpoints
            );
        }
        devices.put(merged.id, merged);
        mergeMatchingDevices(merged);
    }

    private void mergeMatchingDevices(DeviceRecord target) {
        if (target.serverDeviceId.isEmpty()) {
            return;
        }
        String canonicalId = uuidOf("device:" + target.serverDeviceId);
        for (DeviceRecord other : listDevices()) {
            if (other.id.equals(target.id) || !target.serverDeviceId.equals(other.serverDeviceId)) {
                continue;
            }
            boolean custom = target.labelCustomized || other.labelCustomized;
            String label = target.labelCustomized
                ? target.label
                : (other.labelCustomized ? other.label : target.label);
            DeviceRecord merged = target;
            for (EndpointRecord endpoint : other.endpoints) {
                merged = withEndpoint(merged, endpoint, label, custom, Math.max(merged.lastUsedAt, other.lastUsedAt));
            }
            merged = withLabel(merged, label, custom);
            devices.put(merged.id, merged);
            devices.remove(other.id);
            if (other.id.equals(activeDeviceId)) {
                activeDeviceId = merged.id;
            }
            target = merged;
        }
        if (!canonicalId.equals(target.id)) {
            devices.remove(target.id);
            if (target.id.equals(activeDeviceId)) {
                activeDeviceId = canonicalId;
            }
            target = new DeviceRecord(
                canonicalId, target.serverDeviceId, target.label, target.labelCustomized, target.lastUsedAt, target.endpoints
            );
            devices.put(canonicalId, target);
        }
    }

    private DeviceRecord findDeviceByServerDeviceId(String serverDeviceId) {
        if (serverDeviceId == null || serverDeviceId.isEmpty()) {
            return null;
        }
        for (DeviceRecord device : devices.values()) {
            if (serverDeviceId.equals(device.serverDeviceId)) {
                return device;
            }
        }
        return null;
    }

    private DeviceRecord findDeviceByEndpoint(String endpointId) {
        for (DeviceRecord device : devices.values()) {
            if (device.endpoint(endpointId) != null) {
                return device;
            }
        }
        return null;
    }

    private static DeviceRecord withLabel(DeviceRecord device, String label, boolean customized) {
        return new DeviceRecord(device.id, device.serverDeviceId, label, customized, device.lastUsedAt, device.endpoints);
    }

    private static DeviceRecord withEndpoint(
        DeviceRecord device,
        EndpointRecord endpoint,
        String label,
        boolean customized,
        long lastUsedAt
    ) {
        List<EndpointRecord> endpoints = new ArrayList<>();
        boolean replaced = false;
        for (EndpointRecord previous : device.endpoints) {
            if (previous.id.equals(endpoint.id)) {
                endpoints.add(mergeEndpointRecords(previous, endpoint));
                replaced = true;
            } else {
                endpoints.add(previous);
            }
        }
        if (!replaced) {
            endpoints.add(endpoint);
        }
        return new DeviceRecord(device.id, device.serverDeviceId, label, customized, lastUsedAt, endpoints);
    }

    private static EndpointRecord mergeEndpointRecords(EndpointRecord previous, EndpointRecord incoming) {
        String authState = ("unknown".equals(incoming.authState) && !"unknown".equals(previous.authState))
            ? previous.authState
            : incoming.authState;
        String serverDeviceId = !incoming.serverDeviceId.isEmpty() ? incoming.serverDeviceId : previous.serverDeviceId;
        long lastUsedAt = Math.max(previous.lastUsedAt, incoming.lastUsedAt);
        return new EndpointRecord(
            incoming.id, incoming.mode, incoming.origin, serverDeviceId, lastUsedAt, authState
        );
    }

    private DeviceRecord decodeDevice(Map<String, Object> raw) {
        String serverDeviceId = validServerDeviceIdOrEmpty(asString(raw.get("serverDeviceId")));
        List<EndpointRecord> endpoints = new ArrayList<>();
        if (raw.get("endpoints") instanceof List<?> values) {
            for (Object value : values) {
                if (!(value instanceof Map<?, ?> fields)) {
                    continue;
                }
                String mode = asString(fields.get("mode"));
                String origin = GateUrlPolicy.normalizeGatewayInput(asString(fields.get("origin")));
                String endpointServerDeviceId = validServerDeviceIdOrEmpty(asString(fields.get("serverDeviceId")));
                if (origin == null
                    || (!"lan".equals(mode) && !"gate".equals(mode))
                    || ("gate".equals(mode) && endpointServerDeviceId.isEmpty())) {
                    continue;
                }
                if (serverDeviceId.isEmpty()) {
                    serverDeviceId = endpointServerDeviceId;
                }
                endpoints.add(new EndpointRecord(
                    endpointIdOf(mode, origin, endpointServerDeviceId),
                    mode,
                    origin,
                    endpointServerDeviceId,
                    asLong(fields.get("lastUsedAt")),
                    asString(fields.get("authState"))
                ));
            }
        }
        if (endpoints.isEmpty()) {
            return null;
        }
        boolean customized = Boolean.TRUE.equals(raw.get("labelCustomized"));
        String label = sanitizeLabel(asString(raw.get("label")));
        if (label.isEmpty()) {
            label = "gate".equals(endpoints.get(0).mode) && !serverDeviceId.isEmpty()
                ? serverDeviceId
                : GateUrlPolicy.defaultLabelForOrigin(endpoints.get(0).origin);
        }
        String id = !serverDeviceId.isEmpty() ? uuidOf("device:" + serverDeviceId) : endpoints.get(0).id;
        return new DeviceRecord(id, serverDeviceId, label, customized, asLong(raw.get("lastUsedAt")), endpoints);
    }

    private static String normalizeBootstrapOrigin(String raw) {
        String normalized = GateUrlPolicy.normalize(raw);
        return normalized != null && normalized.startsWith("https://") ? normalized : null;
    }

    private static String validServerDeviceIdOrEmpty(String value) {
        return GateUrlPolicy.isValidServerDeviceId(value) ? value : "";
    }

    static String normalizeAuthState(String value) {
        return "authorized".equals(value) || "unpaired".equals(value) || "revoked".equals(value)
            ? value
            : "unknown";
    }

    synchronized String activeOrigin() {
        EndpointRecord endpoint = activeEndpoint();
        return endpoint != null ? endpoint.origin : bootstrapOrigin;
    }

    synchronized String activeEntryUrl() {
        EndpointRecord endpoint = activeEndpoint();
        return endpoint != null ? endpoint.entryUrl() : bootstrapOrigin + "/connections";
    }

    synchronized String activeLabel() {
        DeviceRecord device = activeDevice();
        return device != null ? device.label : GateUrlPolicy.defaultLabelForOrigin(bootstrapOrigin);
    }

    synchronized String theme() {
        return theme;
    }

    synchronized String locale() {
        return locale;
    }

    synchronized String language() {
        return language;
    }

    synchronized boolean autoReadAloud() {
        return autoReadAloud;
    }

    synchronized String clientDeviceLabel() {
        return clientDeviceLabel;
    }

    synchronized boolean clientPrefsSynced() {
        return clientPrefsSynced;
    }

    static String webViewProfileForOrigin(String origin) {
        return uuidOf(origin != null ? origin : "");
    }

    synchronized String webViewProfile() {
        return webViewProfileForOrigin(activeOrigin());
    }

    synchronized boolean syncAppearance(String rawTheme, String rawLocale) {
        String nextTheme = rawTheme == null || rawTheme.trim().isEmpty() ? theme : normalizeTheme(rawTheme);
        String nextLocale = rawLocale == null || rawLocale.trim().isEmpty() ? locale : normalizeLocale(rawLocale);
        if (nextTheme.equals(theme) && nextLocale.equals(locale)) {
            return false;
        }
        theme = nextTheme;
        locale = nextLocale;
        persist();
        return true;
    }

    synchronized boolean syncClientPreferences(
        String rawTheme,
        String rawLanguage,
        String rawLocale,
        boolean nextAutoReadAloud,
        String rawDeviceLabel
    ) {
        String nextTheme = rawTheme == null || rawTheme.trim().isEmpty() ? theme : normalizeTheme(rawTheme);
        String nextLanguage = rawLanguage == null || rawLanguage.trim().isEmpty()
            ? language
            : normalizeLanguage(rawLanguage);
        String nextLocale = rawLocale == null || rawLocale.trim().isEmpty() ? locale : normalizeLocale(rawLocale);
        String nextDeviceLabel = rawDeviceLabel == null
            ? clientDeviceLabel
            : sanitizeClientDeviceLabel(rawDeviceLabel);
        if (clientPrefsSynced
            && nextTheme.equals(theme)
            && nextLanguage.equals(language)
            && nextLocale.equals(locale)
            && nextAutoReadAloud == autoReadAloud
            && nextDeviceLabel.equals(clientDeviceLabel)) {
            return false;
        }
        theme = nextTheme;
        language = nextLanguage;
        locale = nextLocale;
        autoReadAloud = nextAutoReadAloud;
        clientDeviceLabel = nextDeviceLabel;
        clientPrefsSynced = true;
        persist();
        return true;
    }

    synchronized String buildShellInfoJson(String appVersion, String deviceLabel) {
        DeviceRecord device = activeDevice();
        EndpointRecord endpoint = activeEndpoint();
        return "{"
            + "\"apiVersion\":6,"
            + "\"platform\":\"android\","
            + "\"appVersion\":" + SimpleJson.quote(appVersion) + ","
            + "\"deviceLabel\":" + SimpleJson.quote(deviceLabel) + ","
            + "\"defaultBootstrapOrigin\":" + SimpleJson.quote(GateUrlPolicy.DEFAULT_ORIGIN) + ","
            + "\"activeDeviceId\":" + SimpleJson.quote(device != null ? device.id : null) + ","
            + "\"activeEndpointId\":" + SimpleJson.quote(endpoint != null ? endpoint.id : null) + ","
            + "\"devices\":" + devicesJson() + ","
            + "\"deviceCount\":" + devices.size() + ","
            + "\"canScanQr\":false,"
            + "\"clientPreferences\":" + buildClientPreferencesJson()
            + "}";
    }

    synchronized String buildClientPreferencesEventJson() {
        return "{"
            + "\"theme\":" + SimpleJson.quote(theme) + ","
            + "\"language\":" + SimpleJson.quote(language) + ","
            + "\"locale\":" + SimpleJson.quote(locale) + ","
            + "\"autoReadAloud\":" + autoReadAloud + ","
            + "\"deviceLabel\":" + SimpleJson.quote(clientDeviceLabel)
            + "}";
    }

    static String resolveLocaleForLanguage(String rawLanguage, String rawLocale) {
        if (rawLocale != null && !rawLocale.trim().isEmpty()) {
            return normalizeLocale(rawLocale);
        }
        String normalizedLanguage = normalizeLanguage(rawLanguage);
        if ("en".equals(normalizedLanguage)) {
            return "en";
        }
        if ("zh-CN".equals(normalizedLanguage)) {
            return "zh-CN";
        }
        return defaultLocale();
    }

    private String buildClientPreferencesJson() {
        return "{"
            + "\"synced\":" + clientPrefsSynced + ","
            + "\"theme\":" + SimpleJson.quote(theme) + ","
            + "\"language\":" + SimpleJson.quote(language) + ","
            + "\"autoReadAloud\":" + autoReadAloud + ","
            + "\"deviceLabel\":" + SimpleJson.quote(clientDeviceLabel)
            + "}";
    }

    private void persist() {
        Map<String, String> values = new LinkedHashMap<>();
        values.put(KEY_DEVICES, devicesJson());
        values.put(KEY_ACTIVE_DEVICE_ID, activeDeviceId == null ? "" : activeDeviceId);
        values.put(KEY_ACTIVE_ENDPOINT_ID, activeEndpointId == null ? "" : activeEndpointId);
        values.put(KEY_BOOTSTRAP_ORIGIN, bootstrapOrigin);
        values.put(KEY_UI_THEME, theme);
        values.put(KEY_UI_LOCALE, locale);
        values.put(KEY_UI_LANGUAGE, language);
        values.put(KEY_AUTO_READ_ALOUD, Boolean.toString(autoReadAloud));
        values.put(KEY_CLIENT_DEVICE_LABEL, clientDeviceLabel);
        values.put(KEY_CLIENT_PREFS_SYNCED, Boolean.toString(clientPrefsSynced));
        store.save(values, LEGACY_KEYS);
    }

    static String endpointIdOf(String mode, String origin, String serverDeviceId) {
        if ("gate".equals(mode)) {
            return uuidOf("gate:" + origin + ":" + serverDeviceId);
        }
        return uuidOf("lan:" + origin);
    }

    static String uuidOf(String key) {
        return UUID.nameUUIDFromBytes(key.getBytes(StandardCharsets.UTF_8)).toString();
    }

    private static String sanitizeText(String raw, int maxLength) {
        if (raw == null) {
            return "";
        }
        String trimmed = raw.replaceAll("[\\u0000-\\u001F\\u007F]", "").trim();
        if (trimmed.length() > maxLength) {
            return trimmed.substring(0, maxLength).trim();
        }
        return trimmed;
    }

    static String sanitizeLabel(String raw) {
        return sanitizeText(raw, MAX_LABEL_LENGTH);
    }

    static String sanitizeClientDeviceLabel(String raw) {
        return sanitizeText(raw, MAX_CLIENT_DEVICE_LABEL_LENGTH);
    }

    static String normalizeTheme(String raw) {
        if ("light".equals(raw) || "dark".equals(raw) || "system".equals(raw)) {
            return raw;
        }
        return "system";
    }

    static String normalizeLanguage(String raw) {
        if (raw == null || raw.trim().isEmpty()) {
            return "system";
        }
        String lower = raw.trim().toLowerCase(Locale.ROOT);
        if ("system".equals(lower)) {
            return "system";
        }
        if (lower.startsWith("en")) {
            return "en";
        }
        if (lower.startsWith("zh")) {
            return "zh-CN";
        }
        return "system";
    }

    static String normalizeLocale(String raw) {
        if (raw == null || raw.trim().isEmpty()) {
            return defaultLocale();
        }
        String lower = raw.trim().toLowerCase(Locale.ROOT);
        if (lower.startsWith("en")) {
            return "en";
        }
        if (lower.startsWith("zh")) {
            return "zh-CN";
        }
        return defaultLocale();
    }

    private static String defaultLocale() {
        String lang = Locale.getDefault().getLanguage();
        return "en".equalsIgnoreCase(lang) ? "en" : "zh-CN";
    }

    private static String asString(Object value) {
        return value instanceof String s ? s : null;
    }

    private static long asLong(Object value) {
        if (value instanceof Long l) {
            return l;
        }
        if (value instanceof Number n) {
            return n.longValue();
        }
        return 0L;
    }

    private static final class SharedPreferencesStore implements Store {
        private final SharedPreferences preferences;

        SharedPreferencesStore(SharedPreferences preferences) {
            this.preferences = preferences;
        }

        @Override
        public String getString(String key, String fallback) {
            return preferences.getString(key, fallback);
        }

        @Override
        public void save(Map<String, String> values, String... removals) {
            SharedPreferences.Editor editor = preferences.edit();
            for (Map.Entry<String, String> entry : values.entrySet()) {
                editor.putString(entry.getKey(), entry.getValue());
            }
            for (String removal : removals) {
                editor.remove(removal);
            }
            editor.apply();
        }
    }
}
