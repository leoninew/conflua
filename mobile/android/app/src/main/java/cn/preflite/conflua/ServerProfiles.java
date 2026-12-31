package cn.preflite.conflua;

import android.content.SharedPreferences;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

final class ServerProfiles {

    interface Store {
        String getString(String key, String fallback);

        void save(Map<String, String> values, String... removals);
    }

    private static final String KEY_DEVICES = "devices";
    private static final String KEY_ACTIVE_DEVICE_ID = "active_device_id";
    private static final String KEY_ACTIVE_ENDPOINT_ID = "active_endpoint_id";
    private static final String KEY_BOOTSTRAP_ORIGIN = "bootstrap_origin";

    private final Store store;
    private final ClientPreferencesStore preferences;
    private final DeviceProjectIndexStore projectIndex;
    private final Map<String, DeviceRecords.DeviceRecord> devices = new LinkedHashMap<>();
    private String activeDeviceId;
    private String activeEndpointId;
    private String bootstrapOrigin;

    ServerProfiles(SharedPreferences preferences) {
        this(new SharedPreferencesStore(preferences));
    }

    ServerProfiles(Store store) {
        this.store = store;
        this.preferences = new ClientPreferencesStore(store);
        this.projectIndex = new DeviceProjectIndexStore(store);
        String storedBootstrap = DeviceRecords.normalizeBootstrapOrigin(
            store.getString(KEY_BOOTSTRAP_ORIGIN, null)
        );
        this.bootstrapOrigin = storedBootstrap != null ? storedBootstrap : GateUrlPolicy.DEFAULT_ORIGIN;

        boolean dirty = false;
        String savedDevicesRaw = store.getString(KEY_DEVICES, null);
        if (savedDevicesRaw != null) {
            List<Map<String, Object>> parsedDevices = SimpleJson.parseObjectArray(savedDevicesRaw);
            for (Map<String, Object> raw : parsedDevices) {
                DeviceRecords.DeviceRecord device = DeviceRecords.decodeDevice(raw);
                if (device != null && !device.endpoints.isEmpty()) {
                    mergeStoredDevice(device);
                } else {
                    dirty = true;
                }
            }
            if (devices.size() != parsedDevices.size()) {
                dirty = true;
            }
            String storedDeviceValue = store.getString(KEY_ACTIVE_DEVICE_ID, null);
            String storedEndpointValue = store.getString(KEY_ACTIVE_ENDPOINT_ID, null);
            String storedDevice = storedDeviceValue == null || storedDeviceValue.isEmpty() ? null : storedDeviceValue;
            String storedEndpoint = storedEndpointValue == null || storedEndpointValue.isEmpty()
                ? null
                : storedEndpointValue;
            DeviceRecords.DeviceRecord selected = devices.get(storedDevice);
            if (selected != null && selected.endpoint(storedEndpoint) != null) {
                activeDeviceId = storedDevice;
                activeEndpointId = storedEndpoint;
            } else if (!"".equals(storedDeviceValue) && !devices.isEmpty()) {
                DeviceRecords.DeviceRecord first = listDevices().get(0);
                activeDeviceId = first.id;
                activeEndpointId = first.endpoints.get(0).id;
                dirty = true;
            } else if (storedDevice != null || storedEndpoint != null) {
                dirty = true;
            }
        } else {
            LegacyGatewayMigrator.Result migration = LegacyGatewayMigrator.migrate(store, storedBootstrap != null);
            for (DeviceRecords.DeviceRecord migrated : migration.migratedLanDevices) {
                mergeStoredDevice(migrated);
            }
            if (migration.bootstrapOriginOverride != null) {
                bootstrapOrigin = migration.bootstrapOriginOverride;
            }
            if (migration.matchedActiveLanId != null && devices.containsKey(migration.matchedActiveLanId)) {
                activeDeviceId = migration.matchedActiveLanId;
                activeEndpointId = migration.matchedActiveLanId;
            } else if (!migration.matchedActiveHttps && !devices.isEmpty()) {
                DeviceRecords.DeviceRecord first = listDevices().get(0);
                activeDeviceId = first.id;
                activeEndpointId = first.endpoints.get(0).id;
            }
            dirty = true;
        }
        if (projectIndex.retainDevices(devices.keySet())) {
            dirty = true;
        }
        if (dirty) {
            persist();
        }
    }

    synchronized DeviceRecords.DeviceRecord activeDevice() {
        return activeDeviceId == null ? null : devices.get(activeDeviceId);
    }

    synchronized DeviceRecords.EndpointRecord activeEndpoint() {
        DeviceRecords.DeviceRecord device = activeDevice();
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

    synchronized DeviceRecords.DeviceRecord getDevice(String deviceId) {
        return deviceId == null ? null : devices.get(deviceId);
    }

    synchronized DeviceRecords.DeviceRecord findDeviceByIdOrServerDeviceId(String idOrServerDeviceId) {
        if (idOrServerDeviceId == null || idOrServerDeviceId.trim().isEmpty()) {
            return activeDevice();
        }
        String trimmed = idOrServerDeviceId.trim();
        DeviceRecords.DeviceRecord byId = getDevice(trimmed);
        if (byId != null) {
            return byId;
        }
        DeviceRecords.DeviceRecord byServerDeviceId = findDeviceByServerDeviceId(trimmed);
        return byServerDeviceId != null ? byServerDeviceId : activeDevice();
    }

    synchronized List<DeviceRecords.DeviceRecord> listDevices() {
        return new ArrayList<>(devices.values());
    }

    synchronized String devicesJson() {
        return DeviceRecords.devicesToJson(listDevices());
    }

    synchronized DeviceRecords.DeviceSelection addOrMergeDeviceEndpoint(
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
        String resolvedServerDeviceId = "gate".equals(mode)
            ? serverDeviceId
            : DeviceRecords.validServerDeviceIdOrEmpty(serverDeviceId);
        String endpointId = DeviceRecords.endpointIdOf(mode, origin, resolvedServerDeviceId);
        DeviceRecords.DeviceRecord target = findDeviceByServerDeviceId(resolvedServerDeviceId);
        DeviceRecords.DeviceRecord endpointOwner = findDeviceByEndpoint(endpointId);
        if (target == null) {
            target = endpointOwner;
        } else if (endpointOwner != null && !endpointOwner.id.equals(target.id)) {
            boolean combinedCustom = target.labelCustomized || endpointOwner.labelCustomized;
            String combinedLabel = target.labelCustomized
                ? target.label
                : (endpointOwner.labelCustomized ? endpointOwner.label : target.label);
            DeviceRecords.DeviceRecord merged = target;
            for (DeviceRecords.EndpointRecord owned : endpointOwner.endpoints) {
                merged = DeviceRecords.withEndpoint(
                    merged,
                    owned,
                    combinedLabel,
                    combinedCustom,
                    Math.max(merged.lastUsedAt, endpointOwner.lastUsedAt),
                    false
                );
            }
            devices.put(merged.id, merged);
            devices.remove(endpointOwner.id);
            projectIndex.mergeDevices(merged.id, endpointOwner.id);
            if (endpointOwner.id.equals(activeDeviceId)) {
                activeDeviceId = merged.id;
            }
            target = merged;
        }

        String label = DeviceRecords.sanitizeLabel(rawLabel);
        boolean customized = explicitLabel && !label.isEmpty();
        long timestamp = System.currentTimeMillis();
        String previousAuthState = "unknown";
        if (target == null) {
            String defaultLabel = "gate".equals(mode)
                ? resolvedServerDeviceId
                : GateUrlPolicy.defaultLabelForOrigin(origin);
            label = !label.isEmpty() ? label : defaultLabel;
            target = new DeviceRecords.DeviceRecord(
                !resolvedServerDeviceId.isEmpty()
                    ? DeviceRecords.uuidOf("device:" + resolvedServerDeviceId)
                    : endpointId,
                resolvedServerDeviceId,
                label,
                customized,
                timestamp,
                new ArrayList<>()
            );
        } else {
            DeviceRecords.EndpointRecord existingEndpoint = target.endpoint(endpointId);
            if (existingEndpoint != null) {
                previousAuthState = existingEndpoint.authState;
            }
            if (customized && !resolvedServerDeviceId.isEmpty()) {
                for (DeviceRecords.DeviceRecord other : listDevices()) {
                    if (resolvedServerDeviceId.equals(other.serverDeviceId)) {
                        devices.put(other.id, DeviceRecords.withLabel(other, label, true));
                    }
                }
                target = devices.get(target.id);
            }
            label = customized ? label : target.label;
            customized |= target.labelCustomized;
            if (!resolvedServerDeviceId.isEmpty() && !resolvedServerDeviceId.equals(target.serverDeviceId)) {
                target = new DeviceRecords.DeviceRecord(
                    target.id, resolvedServerDeviceId, label, customized, target.lastUsedAt, target.endpoints
                );
            }
        }
        DeviceRecords.EndpointRecord endpoint = new DeviceRecords.EndpointRecord(
            endpointId, mode, origin, resolvedServerDeviceId, timestamp, previousAuthState
        );
        target = DeviceRecords.withEndpoint(target, endpoint, label, customized, activate ? timestamp : target.lastUsedAt);
        devices.put(target.id, target);
        mergeMatchingDevices(target);
        target = findDeviceByEndpoint(endpointId);
        if (activate) {
            activeDeviceId = target.id;
            activeEndpointId = endpointId;
        } else if (target.id.equals(activeDeviceId) && target.endpoint(activeEndpointId) == null) {
            activeEndpointId = endpointId;
        }
        persist();
        return new DeviceRecords.DeviceSelection(
            target, target.endpoint(endpointId), !previousOrigin.equals(activeOrigin())
        );
    }

    private static final class SyncEndpointOutcome {
        final DeviceRecords.DeviceSelection selection;
        final boolean changed;

        SyncEndpointOutcome(DeviceRecords.DeviceSelection selection, boolean changed) {
            this.selection = selection;
            this.changed = changed;
        }
    }

    synchronized DeviceRecords.DeviceSelection syncEndpointState(
        String mode,
        String rawOrigin,
        String serverDeviceId,
        String remoteLabel,
        String authState
    ) {
        SyncEndpointOutcome outcome = syncEndpointStateInternal(
            mode, rawOrigin, serverDeviceId, remoteLabel, authState
        );
        return outcome != null ? outcome.selection : null;
    }

    synchronized boolean syncEndpointStateIfChanged(
        String mode,
        String rawOrigin,
        String serverDeviceId,
        String remoteLabel,
        String authState
    ) {
        SyncEndpointOutcome outcome = syncEndpointStateInternal(
            mode, rawOrigin, serverDeviceId, remoteLabel, authState
        );
        return outcome != null && outcome.changed;
    }

    private SyncEndpointOutcome syncEndpointStateInternal(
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
        String resolvedServerDeviceId = DeviceRecords.validServerDeviceIdOrEmpty(serverDeviceId);
        if ("gate".equals(mode) && resolvedServerDeviceId.isEmpty()) {
            return null;
        }
        String endpointId = DeviceRecords.endpointIdOf(mode, origin, resolvedServerDeviceId);
        DeviceRecords.DeviceRecord target = findDeviceByEndpoint(endpointId);
        boolean changed = false;
        if (target == null) {
            if (!"authorized".equals(DeviceRecords.normalizeAuthState(authState))) {
                return null;
            }
            DeviceRecords.DeviceSelection created = addOrMergeDeviceEndpoint(
                mode, origin, resolvedServerDeviceId, remoteLabel, false, false
            );
            if (created == null) {
                return null;
            }
            target = created.device;
            changed = true;
        }
        DeviceRecords.EndpointRecord previous = target.endpoint(endpointId);
        if (previous == null) {
            return null;
        }
        String label = DeviceRecords.sanitizeLabel(remoteLabel);
        String nextLabel = (!target.labelCustomized && !label.isEmpty()) ? label : target.label;
        String nextAuthState = (authState == null || authState.isEmpty())
            ? previous.authState
            : DeviceRecords.normalizeAuthState(authState);
        String nextServerDeviceId = !resolvedServerDeviceId.isEmpty()
            ? resolvedServerDeviceId
            : previous.serverDeviceId;

        boolean labelChanged = !nextLabel.equals(target.label);
        boolean endpointChanged = !nextAuthState.equals(previous.authState)
            || !nextServerDeviceId.equals(previous.serverDeviceId);
        boolean deviceServerIdChanged = !nextServerDeviceId.isEmpty()
            && !nextServerDeviceId.equals(target.serverDeviceId);

        if (labelChanged || endpointChanged || deviceServerIdChanged) {
            changed = true;
            if (labelChanged) {
                target = DeviceRecords.withLabel(target, nextLabel, false);
            }
            DeviceRecords.EndpointRecord updated = new DeviceRecords.EndpointRecord(
                endpointId,
                mode,
                origin,
                nextServerDeviceId,
                previous.lastUsedAt,
                nextAuthState
            );
            target = DeviceRecords.withEndpoint(
                target, updated, target.label, target.labelCustomized, target.lastUsedAt
            );
            if (!updated.serverDeviceId.isEmpty()) {
                target = new DeviceRecords.DeviceRecord(
                    target.id,
                    updated.serverDeviceId,
                    target.label,
                    target.labelCustomized,
                    target.lastUsedAt,
                    target.endpoints
                );
            }
            devices.put(target.id, target);
        }

        if (!nextServerDeviceId.isEmpty() && mergeMatchingDevices(target)) {
            changed = true;
            target = findDeviceByEndpoint(endpointId);
        }
        if (target != null && target.id.equals(activeDeviceId) && target.endpoint(activeEndpointId) == null) {
            activeEndpointId = endpointId;
            changed = true;
        }
        if (changed) {
            persist();
        }
        if (target == null) {
            return null;
        }
        return new SyncEndpointOutcome(
            new DeviceRecords.DeviceSelection(target, target.endpoint(endpointId), false),
            changed
        );
    }

    synchronized DeviceRecords.DeviceRecord findDeviceByEndpointId(String endpointId) {
        if (endpointId == null || endpointId.isEmpty()) {
            return null;
        }
        return findDeviceByEndpoint(endpointId);
    }

    synchronized DeviceRecords.DeviceSelection selectEndpoint(String deviceId, String endpointId) {
        DeviceRecords.DeviceRecord device = getDevice(deviceId);
        DeviceRecords.EndpointRecord endpoint = device == null ? null : device.endpoint(endpointId);
        if (endpoint == null) {
            return null;
        }
        String previousOrigin = activeOrigin();
        long timestamp = System.currentTimeMillis();
        DeviceRecords.EndpointRecord touched = new DeviceRecords.EndpointRecord(
            endpoint.id, endpoint.mode, endpoint.origin, endpoint.serverDeviceId, timestamp, endpoint.authState
        );
        device = DeviceRecords.withEndpoint(device, touched, device.label, device.labelCustomized, timestamp);
        devices.put(device.id, device);
        activeDeviceId = device.id;
        activeEndpointId = endpoint.id;
        persist();
        return new DeviceRecords.DeviceSelection(device, touched, !previousOrigin.equals(activeOrigin()));
    }

    synchronized boolean renameDevice(String deviceId, String rawLabel) {
        DeviceRecords.DeviceRecord device = getDevice(deviceId);
        String label = DeviceRecords.sanitizeLabel(rawLabel);
        if (device == null || label.isEmpty()) {
            return false;
        }
        devices.put(device.id, DeviceRecords.withLabel(device, label, true));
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
        projectIndex.removeDevice(deviceId);
        persist();
        return null;
    }

    synchronized String removeDeviceEndpoint(String deviceId, String endpointId) {
        DeviceRecords.DeviceRecord device = getDevice(deviceId);
        if (device == null || device.endpoint(endpointId) == null) {
            return "not_found";
        }
        if (endpointId.equals(activeEndpointId)) {
            return "cannot_remove_active";
        }
        List<DeviceRecords.EndpointRecord> remaining = new ArrayList<>(device.endpoints);
        remaining.removeIf(endpoint -> endpoint.id.equals(endpointId));
        if (remaining.isEmpty()) {
            devices.remove(device.id);
            projectIndex.removeDevice(device.id);
        } else {
            devices.put(device.id, new DeviceRecords.DeviceRecord(
                device.id, device.serverDeviceId, device.label, device.labelCustomized, device.lastUsedAt, remaining
            ));
        }
        persist();
        return null;
    }

    private void mergeStoredDevice(DeviceRecords.DeviceRecord incoming) {
        DeviceRecords.DeviceRecord existing = findDeviceByServerDeviceId(incoming.serverDeviceId);
        if (existing == null) {
            existing = findDeviceByEndpoint(incoming.endpoints.get(0).id);
        }
        if (existing == null) {
            devices.put(incoming.id, incoming);
            return;
        }
        DeviceRecords.DeviceRecord merged = existing;
        for (DeviceRecords.EndpointRecord endpoint : incoming.endpoints) {
            merged = DeviceRecords.withEndpoint(
                merged, endpoint, merged.label, merged.labelCustomized, merged.lastUsedAt, false
            );
        }
        if (incoming.labelCustomized && !merged.labelCustomized) {
            merged = DeviceRecords.withLabel(merged, incoming.label, true);
        }
        if (merged.serverDeviceId.isEmpty() && !incoming.serverDeviceId.isEmpty()) {
            merged = new DeviceRecords.DeviceRecord(
                merged.id,
                incoming.serverDeviceId,
                merged.label,
                merged.labelCustomized,
                merged.lastUsedAt,
                merged.endpoints
            );
        }
        devices.put(merged.id, merged);
        if (!merged.id.equals(incoming.id)) {
            projectIndex.mergeDevices(merged.id, incoming.id);
        }
        mergeMatchingDevices(merged);
    }

    private boolean mergeMatchingDevices(DeviceRecords.DeviceRecord target) {
        if (target.serverDeviceId.isEmpty()) {
            return false;
        }
        boolean mutated = false;
        String canonicalId = DeviceRecords.uuidOf("device:" + target.serverDeviceId);
        for (DeviceRecords.DeviceRecord other : listDevices()) {
            if (other.id.equals(target.id) || !target.serverDeviceId.equals(other.serverDeviceId)) {
                continue;
            }
            mutated = true;
            boolean custom = target.labelCustomized || other.labelCustomized;
            String label = target.labelCustomized
                ? target.label
                : (other.labelCustomized ? other.label : target.label);
            DeviceRecords.DeviceRecord merged = target;
            DeviceRecords.EndpointRecord previousActive = other.id.equals(activeDeviceId)
                ? other.endpoint(activeEndpointId)
                : null;
            for (DeviceRecords.EndpointRecord endpoint : other.endpoints) {
                merged = DeviceRecords.withEndpoint(
                    merged, endpoint, label, custom, Math.max(merged.lastUsedAt, other.lastUsedAt), false
                );
            }
            merged = DeviceRecords.withLabel(merged, label, custom);
            devices.put(merged.id, merged);
            devices.remove(other.id);
            projectIndex.mergeDevices(merged.id, other.id);
            if (other.id.equals(activeDeviceId)) {
                activeDeviceId = merged.id;
                if (merged.endpoint(activeEndpointId) == null && !merged.endpoints.isEmpty()) {
                    DeviceRecords.EndpointRecord replacement = null;
                    if (previousActive != null) {
                        for (DeviceRecords.EndpointRecord candidate : merged.endpoints) {
                            if (DeviceRecords.isSameLanIpv4SubnetEndpoint(previousActive, candidate)) {
                                replacement = candidate;
                                break;
                            }
                        }
                    }
                    activeEndpointId = replacement != null ? replacement.id : merged.endpoints.get(0).id;
                }
            }
            target = merged;
        }
        if (!canonicalId.equals(target.id)) {
            mutated = true;
            devices.remove(target.id);
            projectIndex.mergeDevices(canonicalId, target.id);
            if (target.id.equals(activeDeviceId)) {
                activeDeviceId = canonicalId;
            }
            target = new DeviceRecords.DeviceRecord(
                canonicalId, target.serverDeviceId, target.label, target.labelCustomized, target.lastUsedAt, target.endpoints
            );
            devices.put(canonicalId, target);
        }
        return mutated;
    }

    private DeviceRecords.DeviceRecord findDeviceByServerDeviceId(String serverDeviceId) {
        if (serverDeviceId == null || serverDeviceId.isEmpty()) {
            return null;
        }
        for (DeviceRecords.DeviceRecord device : devices.values()) {
            if (serverDeviceId.equals(device.serverDeviceId)) {
                return device;
            }
        }
        return null;
    }

    private DeviceRecords.DeviceRecord findDeviceByEndpoint(String endpointId) {
        for (DeviceRecords.DeviceRecord device : devices.values()) {
            if (device.endpoint(endpointId) != null) {
                return device;
            }
        }
        return null;
    }

    synchronized String activeOrigin() {
        DeviceRecords.EndpointRecord endpoint = activeEndpoint();
        return endpoint != null ? endpoint.origin : bootstrapOrigin;
    }

    synchronized String activeEntryUrl() {
        DeviceRecords.EndpointRecord endpoint = activeEndpoint();
        return endpoint != null ? endpoint.entryUrl() : bootstrapOrigin + "/connections";
    }

    synchronized String activeLabel() {
        DeviceRecords.DeviceRecord device = activeDevice();
        return device != null ? device.label : GateUrlPolicy.defaultLabelForOrigin(bootstrapOrigin);
    }

    synchronized String theme() {
        return preferences.theme();
    }

    synchronized String locale() {
        return preferences.locale();
    }

    synchronized String language() {
        return preferences.language();
    }

    synchronized boolean autoReadAloud() {
        return preferences.autoReadAloud();
    }

    synchronized String clientDeviceLabel() {
        return preferences.clientDeviceLabel();
    }

    synchronized boolean clientPrefsSynced() {
        return preferences.clientPrefsSynced();
    }

    synchronized boolean backgroundKeepAlive() {
        return preferences.backgroundKeepAlive();
    }

    synchronized boolean setBackgroundKeepAlive(boolean enabled) {
        if (!preferences.setBackgroundKeepAlive(enabled)) {
            return false;
        }
        persist();
        return true;
    }

    synchronized boolean reloadBackgroundKeepAliveFromStore() {
        return preferences.reloadBackgroundKeepAlive(store);
    }

    synchronized boolean syncClientPreferences(
        String rawTheme,
        String rawLanguage,
        String rawLocale,
        boolean nextAutoReadAloud,
        String rawDeviceLabel
    ) {
        if (!preferences.sync(rawTheme, rawLanguage, rawLocale, nextAutoReadAloud, rawDeviceLabel)) {
            return false;
        }
        persist();
        return true;
    }

    synchronized String syncDeviceProjects(String deviceIdOrServerDeviceId, String projectsJson) {
        List<DeviceProjectIndexStore.ProjectRecord> parsed =
            DeviceProjectIndexStore.parseProjectsJson(projectsJson);
        if (parsed == null) {
            return "invalid_projects_json";
        }
        DeviceRecords.DeviceRecord target = resolveDeviceForProjectSync(deviceIdOrServerDeviceId);
        if (target == null) {
            return "not_found";
        }
        projectIndex.replaceDeviceProjects(target.id, parsed);
        persist();
        return null;
    }

    synchronized List<DeviceProjectIndexStore.ProjectRecord> getDeviceProjects(String deviceId) {
        return projectIndex.getDeviceProjects(deviceId);
    }

    synchronized String buildDeviceProjectsIndexJson() {
        return buildDeviceProjectsIndexJson(null);
    }

    synchronized String buildDeviceProjectsIndexJson(Map<String, String> deviceLiveStatuses) {
        StringBuilder json = new StringBuilder("{\"ok\":true,\"devices\":[");
        int index = 0;
        for (DeviceRecords.DeviceRecord device : devices.values()) {
            if (index > 0) {
                json.append(',');
            }
            index++;
            String liveStatus = normalizeDeviceLiveStatus(
                deviceLiveStatuses != null ? deviceLiveStatuses.get(device.id) : null
            );
            json.append("{\"deviceId\":").append(SimpleJson.quote(device.id))
                .append(",\"serverDeviceId\":").append(SimpleJson.quote(device.serverDeviceId))
                .append(",\"label\":").append(SimpleJson.quote(device.label))
                .append(",\"isActive\":").append(device.id.equals(activeDeviceId))
                .append(",\"liveStatus\":").append(SimpleJson.quote(liveStatus))
                .append(",\"projects\":")
                .append(DeviceProjectIndexStore.projectsToJson(projectIndex.getDeviceProjects(device.id)))
                .append('}');
        }
        return json.append("]}").toString();
    }

    private static String normalizeDeviceLiveStatus(String raw) {
        if ("online".equals(raw) || "offline".equals(raw) || "checking".equals(raw)) {
            return raw;
        }
        return "unknown";
    }

    private DeviceRecords.DeviceRecord resolveDeviceForProjectSync(String deviceIdOrServerDeviceId) {
        if (deviceIdOrServerDeviceId == null || deviceIdOrServerDeviceId.trim().isEmpty()) {
            return activeDevice();
        }
        String trimmed = deviceIdOrServerDeviceId.trim();
        DeviceRecords.DeviceRecord byId = getDevice(trimmed);
        if (byId != null) {
            return byId;
        }
        DeviceRecords.DeviceRecord byServerDeviceId = findDeviceByServerDeviceId(trimmed);
        if (byServerDeviceId != null) {
            return byServerDeviceId;
        }
        DeviceRecords.DeviceRecord active = activeDevice();
        if (active != null && active.serverDeviceId.isEmpty()) {
            return active;
        }
        return null;
    }

    synchronized String buildShellInfoJson(String appVersion, String deviceLabel) {
        DeviceRecords.DeviceRecord device = activeDevice();
        DeviceRecords.EndpointRecord endpoint = activeEndpoint();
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
            + "\"clientPreferences\":" + preferences.buildPreferencesJson()
            + "}";
    }

    synchronized String buildClientPreferencesEventJson() {
        return preferences.buildEventJson();
    }

    private void persist() {
        Map<String, String> values = new LinkedHashMap<>();
        values.put(KEY_DEVICES, devicesJson());
        values.put(KEY_ACTIVE_DEVICE_ID, activeDeviceId == null ? "" : activeDeviceId);
        values.put(KEY_ACTIVE_ENDPOINT_ID, activeEndpointId == null ? "" : activeEndpointId);
        values.put(KEY_BOOTSTRAP_ORIGIN, bootstrapOrigin);
        preferences.writeTo(values);
        projectIndex.writeTo(values);
        store.save(values, LegacyGatewayMigrator.LEGACY_KEYS);
    }

    static String webViewProfileForOrigin(String origin) {
        return DeviceRecords.uuidOf(origin != null ? origin : "");
    }

    static String endpointIdOf(String mode, String origin, String serverDeviceId) {
        return DeviceRecords.endpointIdOf(mode, origin, serverDeviceId);
    }

    static String uuidOf(String key) {
        return DeviceRecords.uuidOf(key);
    }

    static String sanitizeLabel(String raw) {
        return DeviceRecords.sanitizeLabel(raw);
    }

    static String normalizeAuthState(String value) {
        return DeviceRecords.normalizeAuthState(value);
    }

    static String sanitizeClientDeviceLabel(String raw) {
        return ClientPreferencesStore.sanitizeClientDeviceLabel(raw);
    }

    static String normalizeTheme(String raw) {
        return ClientPreferencesStore.normalizeTheme(raw);
    }

    static String normalizeLanguage(String raw) {
        return ClientPreferencesStore.normalizeLanguage(raw);
    }

    static String normalizeLocale(String raw) {
        return ClientPreferencesStore.normalizeLocale(raw);
    }

    static String resolveLocaleForLanguage(String rawLanguage, String rawLocale) {
        return ClientPreferencesStore.resolveLocaleForLanguage(rawLanguage, rawLocale);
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
