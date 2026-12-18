package cn.preflite.conflua;

import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.UUID;

final class DeviceRecords {

    static final int MAX_LABEL_LENGTH = 80;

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
        final String targetEntryPath;

        DeviceSelection(DeviceRecord device, EndpointRecord endpoint, boolean originChanged) {
            this(device, endpoint, originChanged, null);
        }

        DeviceSelection(
            DeviceRecord device,
            EndpointRecord endpoint,
            boolean originChanged,
            String targetEntryPath
        ) {
            this.device = device;
            this.endpoint = endpoint;
            this.originChanged = originChanged;
            this.targetEntryPath = targetEntryPath;
        }

        DeviceSelection withTargetEntryPath(String targetEntryPath) {
            return new DeviceSelection(device, endpoint, originChanged, targetEntryPath);
        }
    }

    private DeviceRecords() {}

    static String devicesToJson(List<DeviceRecord> list) {
        StringBuilder json = new StringBuilder("[");
        for (int index = 0; index < list.size(); index++) {
            if (index > 0) {
                json.append(',');
            }
            json.append(list.get(index).toJson());
        }
        return json.append(']').toString();
    }

    static DeviceRecord withLabel(DeviceRecord device, String label, boolean customized) {
        return new DeviceRecord(
            device.id,
            device.serverDeviceId,
            label,
            customized,
            device.lastUsedAt,
            device.endpoints
        );
    }

    static boolean isSameLanIpv4SubnetEndpoint(EndpointRecord first, EndpointRecord second) {
        if (first == null || second == null || !"lan".equals(first.mode) || !"lan".equals(second.mode)) {
            return false;
        }
        String firstKey = GateUrlPolicy.lanIpv4SubnetKey(first.origin);
        return firstKey != null && firstKey.equals(GateUrlPolicy.lanIpv4SubnetKey(second.origin));
    }

    static DeviceRecord withEndpoint(
        DeviceRecord device,
        EndpointRecord endpoint,
        String label,
        boolean customized,
        long lastUsedAt
    ) {
        return withEndpoint(device, endpoint, label, customized, lastUsedAt, true);
    }

    static DeviceRecord withEndpoint(
        DeviceRecord device,
        EndpointRecord endpoint,
        String label,
        boolean customized,
        long lastUsedAt,
        boolean preferIncomingSameSubnet
    ) {
        List<EndpointRecord> endpoints = new ArrayList<>();
        boolean replaced = false;
        boolean sameDevice = !device.serverDeviceId.isEmpty();
        boolean hasExactMatch = device.endpoint(endpoint.id) != null;
        for (EndpointRecord previous : device.endpoints) {
            if (previous.id.equals(endpoint.id)) {
                endpoints.add(mergeEndpointRecords(previous, endpoint));
                replaced = true;
            } else if (sameDevice && isSameLanIpv4SubnetEndpoint(previous, endpoint)) {
                if (hasExactMatch || replaced) {
                    continue;
                }
                if (preferIncomingSameSubnet) {
                    endpoints.add(mergeSameSubnetEndpointRecords(previous, endpoint));
                } else {
                    endpoints.add(mergeSameSubnetEndpointRecords(endpoint, previous));
                }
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

    static EndpointRecord mergeSameSubnetEndpointRecords(
        EndpointRecord replaced,
        EndpointRecord winner
    ) {
        String serverDeviceId = !winner.serverDeviceId.isEmpty()
            ? winner.serverDeviceId
            : replaced.serverDeviceId;
        long lastUsedAt = Math.max(replaced.lastUsedAt, winner.lastUsedAt);
        return new EndpointRecord(
            winner.id, winner.mode, winner.origin, serverDeviceId, lastUsedAt, winner.authState
        );
    }

    static EndpointRecord mergeEndpointRecords(EndpointRecord previous, EndpointRecord incoming) {
        String authState = ("unknown".equals(incoming.authState) && !"unknown".equals(previous.authState))
            ? previous.authState
            : incoming.authState;
        String serverDeviceId = !incoming.serverDeviceId.isEmpty()
            ? incoming.serverDeviceId
            : previous.serverDeviceId;
        long lastUsedAt = Math.max(previous.lastUsedAt, incoming.lastUsedAt);
        return new EndpointRecord(
            incoming.id, incoming.mode, incoming.origin, serverDeviceId, lastUsedAt, authState
        );
    }

    static DeviceRecord decodeDevice(Map<String, Object> raw) {
        String serverDeviceId = validServerDeviceIdOrEmpty(asString(raw.get("serverDeviceId")));
        List<EndpointRecord> endpoints = new ArrayList<>();
        if (raw.get("endpoints") instanceof List<?> values) {
            for (Object value : values) {
                if (!(value instanceof Map<?, ?> fields)) {
                    continue;
                }
                String mode = asString(fields.get("mode"));
                String origin = GateUrlPolicy.normalizeGatewayInput(asString(fields.get("origin")));
                String endpointServerDeviceId = validServerDeviceIdOrEmpty(
                    asString(fields.get("serverDeviceId"))
                );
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

    static String normalizeBootstrapOrigin(String raw) {
        String normalized = GateUrlPolicy.normalize(raw);
        return normalized != null && normalized.startsWith("https://") ? normalized : null;
    }

    static String validServerDeviceIdOrEmpty(String value) {
        return GateUrlPolicy.isValidServerDeviceId(value) ? value : "";
    }

    static String normalizeAuthState(String value) {
        return "authorized".equals(value) || "unpaired".equals(value) || "revoked".equals(value)
            ? value
            : "unknown";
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

    static String sanitizeText(String raw, int maxLength) {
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

    static String asString(Object value) {
        return value instanceof String s ? s : null;
    }

    static long asLong(Object value) {
        if (value instanceof Long l) {
            return l;
        }
        if (value instanceof Number n) {
            return n.longValue();
        }
        return 0L;
    }
}
