package cn.preflite.conflua;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

final class LegacyGatewayMigrator {

    private static final String LEGACY_KEY_GATEWAYS = "gateways";
    private static final String LEGACY_KEY_ACTIVE_GATEWAY_ID = "active_gateway_id";
    static final String[] LEGACY_KEYS = {
        LEGACY_KEY_GATEWAYS,
        LEGACY_KEY_ACTIVE_GATEWAY_ID,
        "gate_origin",
        "hosts",
        "active_host_id",
    };

    static final class Result {
        final List<DeviceRecords.DeviceRecord> migratedLanDevices;
        final String matchedActiveLanId;
        final boolean matchedActiveHttps;
        final String bootstrapOriginOverride;

        Result(
            List<DeviceRecords.DeviceRecord> migratedLanDevices,
            String matchedActiveLanId,
            boolean matchedActiveHttps,
            String bootstrapOriginOverride
        ) {
            this.migratedLanDevices = migratedLanDevices;
            this.matchedActiveLanId = matchedActiveLanId;
            this.matchedActiveHttps = matchedActiveHttps;
            this.bootstrapOriginOverride = bootstrapOriginOverride;
        }
    }

    private LegacyGatewayMigrator() {}

    static Result migrate(ServerProfiles.Store store, boolean hasExplicitBootstrap) {
        String legacyRaw = store.getString(LEGACY_KEY_GATEWAYS, null);
        String legacyActiveId = store.getString(LEGACY_KEY_ACTIVE_GATEWAY_ID, null);
        if (legacyActiveId != null && legacyActiveId.isEmpty()) {
            legacyActiveId = null;
        }
        List<DeviceRecords.DeviceRecord> migratedLanDevices = new ArrayList<>();
        String matchedActiveLanId = null;
        boolean matchedActiveHttps = false;
        String bootstrapOriginOverride = null;

        if (legacyRaw != null) {
            for (Map<String, Object> raw : SimpleJson.parseObjectArray(legacyRaw)) {
                String origin = GateUrlPolicy.normalizeGatewayInput(DeviceRecords.asString(raw.get("origin")));
                if (origin == null) {
                    continue;
                }
                String storedLabel = DeviceRecords.sanitizeLabel(DeviceRecords.asString(raw.get("label")));
                boolean customized = raw.get("labelCustomized") instanceof Boolean flag && flag;
                String label = customized && !storedLabel.isEmpty()
                    ? storedLabel
                    : GateUrlPolicy.defaultLabelForOrigin(origin);
                long lastUsedAt = DeviceRecords.asLong(raw.get("lastUsedAt"));
                String canonicalId = DeviceRecords.uuidOf(origin);
                String rawId = DeviceRecords.asString(raw.get("id"));
                boolean isActiveEntry = legacyActiveId != null
                    && (legacyActiveId.equals(canonicalId) || legacyActiveId.equals(rawId));
                if (origin.startsWith("http://")) {
                    String endpointId = DeviceRecords.endpointIdOf("lan", origin, "");
                    List<DeviceRecords.EndpointRecord> endpoints = new ArrayList<>();
                    endpoints.add(new DeviceRecords.EndpointRecord(
                        endpointId, "lan", origin, "", lastUsedAt, "unknown"
                    ));
                    migratedLanDevices.add(new DeviceRecords.DeviceRecord(
                        endpointId, "", label, customized, lastUsedAt, endpoints
                    ));
                    if (isActiveEntry) {
                        matchedActiveLanId = endpointId;
                    }
                } else if (isActiveEntry && origin.startsWith("https://")) {
                    matchedActiveHttps = true;
                    if (!hasExplicitBootstrap) {
                        bootstrapOriginOverride = origin;
                    }
                }
            }
        }

        return new Result(
            migratedLanDevices,
            matchedActiveLanId,
            matchedActiveHttps,
            bootstrapOriginOverride
        );
    }
}
