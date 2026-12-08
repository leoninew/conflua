package cn.preflite.conflua;

import android.content.SharedPreferences;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Comparator;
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

    static final class HostRecord {
        final String id;
        final String label;
        final String mode;
        final String origin;
        final String instanceId;
        final long lastUsedAt;
        final boolean labelCustomized;

        HostRecord(
            String id,
            String label,
            String mode,
            String origin,
            String instanceId,
            long lastUsedAt,
            boolean labelCustomized
        ) {
            this.id = id;
            this.label = label;
            this.mode = mode;
            this.origin = origin;
            this.instanceId = instanceId;
            this.lastUsedAt = lastUsedAt;
            this.labelCustomized = labelCustomized;
        }

        String entryUrl() {
            if (GateUrlPolicy.MODE_GATE.equals(mode) && instanceId != null) {
                return origin + "/remote/pair?instance=" + instanceId;
            }
            return origin;
        }

        String toJson() {
            return "{"
                + "\"id\":" + SimpleJson.quote(id) + ","
                + "\"label\":" + SimpleJson.quote(label) + ","
                + "\"mode\":" + SimpleJson.quote(mode) + ","
                + "\"origin\":" + SimpleJson.quote(origin) + ","
                + "\"instanceId\":" + SimpleJson.quote(instanceId) + ","
                + "\"lastUsedAt\":" + lastUsedAt + ","
                + "\"labelCustomized\":" + labelCustomized
                + "}";
        }
    }

    static final class ActivationResult {
        final HostRecord host;
        final String origin;
        final String entryUrl;
        final boolean originChanged;
        final boolean entryChanged;

        ActivationResult(
            HostRecord host,
            String origin,
            String entryUrl,
            boolean originChanged,
            boolean entryChanged
        ) {
            this.host = host;
            this.origin = origin;
            this.entryUrl = entryUrl;
            this.originChanged = originChanged;
            this.entryChanged = entryChanged;
        }
    }

    private static final int MAX_LABEL_LENGTH = 80;
    private static final String KEY_GATE_ORIGIN = "gate_origin";
    private static final String KEY_HOSTS = "hosts";
    private static final String KEY_ACTIVE_HOST_ID = "active_host_id";
    private static final String KEY_UI_THEME = "ui_theme";
    private static final String KEY_UI_LOCALE = "ui_locale";

    private final Store store;
    private final Map<String, HostRecord> hosts = new LinkedHashMap<>();
    private String gateOrigin;
    private String activeHostId;
    private String theme;
    private String locale;

    ServerProfiles(SharedPreferences preferences) {
        this(new SharedPreferencesStore(preferences));
    }

    ServerProfiles(Store store) {
        this.store = store;
        String storedGate = GateUrlPolicy.normalizeGateOrigin(store.getString(KEY_GATE_ORIGIN, null));
        this.gateOrigin = storedGate != null ? storedGate : GateUrlPolicy.DEFAULT_ORIGIN;
        this.theme = normalizeTheme(store.getString(KEY_UI_THEME, "system"));
        this.locale = normalizeLocale(store.getString(KEY_UI_LOCALE, defaultLocale()));

        List<Map<String, Object>> saved = SimpleJson.parseObjectArray(store.getString(KEY_HOSTS, "[]"));
        for (Map<String, Object> raw : saved) {
            HostRecord record = decodeRecord(raw);
            if (record != null) {
                hosts.put(record.id, record);
            }
        }

        String storedActive = store.getString(KEY_ACTIVE_HOST_ID, null);
        this.activeHostId = (storedActive != null && hosts.containsKey(storedActive)) ? storedActive : null;
        persist();
    }

    synchronized String gateOrigin() {
        return gateOrigin;
    }

    synchronized HostRecord activeHost() {
        return activeHostId == null ? null : hosts.get(activeHostId);
    }

    synchronized String activeHostId() {
        return activeHost() != null ? activeHostId : null;
    }

    synchronized String activeOrigin() {
        HostRecord active = activeHost();
        return active != null ? active.origin : gateOrigin;
    }

    synchronized String activeEntryUrl() {
        HostRecord active = activeHost();
        return active != null ? active.entryUrl() : gateOrigin;
    }

    synchronized String activeMode() {
        HostRecord active = activeHost();
        return active != null ? active.mode : GateUrlPolicy.MODE_GATE;
    }

    synchronized String activeLabel() {
        HostRecord active = activeHost();
        return active != null ? active.label : hostLabelForOrigin(gateOrigin);
    }

    synchronized int count() {
        return hosts.size();
    }

    synchronized String theme() {
        return theme;
    }

    synchronized String locale() {
        return locale;
    }

    synchronized String webViewProfile() {
        return uuidOf(activeOrigin());
    }

    synchronized boolean containsId(String id) {
        return id != null && hosts.containsKey(id);
    }

    synchronized List<HostRecord> listRecords() {
        List<HostRecord> list = new ArrayList<>(hosts.values());
        list.sort(Comparator.comparingLong((HostRecord r) -> r.lastUsedAt).reversed());
        return list;
    }

    synchronized String listJson() {
        StringBuilder sb = new StringBuilder("[");
        List<HostRecord> list = listRecords();
        for (int i = 0; i < list.size(); i++) {
            if (i > 0) sb.append(',');
            sb.append(list.get(i).toJson());
        }
        return sb.append(']').toString();
    }

    synchronized ActivationResult setGateOrigin(String rawOrigin, boolean connectNow) {
        String trimmed = rawOrigin == null ? "" : rawOrigin.trim();
        String nextGate;
        if (trimmed.isEmpty()) {
            nextGate = GateUrlPolicy.DEFAULT_ORIGIN;
        } else {
            nextGate = GateUrlPolicy.normalizeGateOrigin(trimmed);
            if (nextGate == null) {
                return null;
            }
        }
        String prevOrigin = activeOrigin();
        String prevEntry = activeEntryUrl();
        gateOrigin = nextGate;
        if (connectNow) {
            activeHostId = null;
        }
        persist();
        String nextOrigin = activeOrigin();
        String nextEntry = activeEntryUrl();
        return new ActivationResult(
            activeHost(),
            nextOrigin,
            nextEntry,
            !prevOrigin.equals(nextOrigin),
            !prevEntry.equals(nextEntry)
        );
    }

    synchronized ActivationResult connectGateOrigin() {
        String prevOrigin = activeOrigin();
        String prevEntry = activeEntryUrl();
        activeHostId = null;
        persist();
        return new ActivationResult(
            null,
            gateOrigin,
            gateOrigin,
            !prevOrigin.equals(gateOrigin),
            !prevEntry.equals(gateOrigin)
        );
    }

    synchronized ActivationResult addHost(GateUrlPolicy.ParsedHost parsed, String rawLabel, boolean connectNow) {
        if (parsed == null) {
            return null;
        }
        if (!parsed.isDevice()) {
            return setGateOrigin(parsed.origin, connectNow);
        }

        String prevOrigin = activeOrigin();
        String prevEntry = activeEntryUrl();
        String id = uuidOf(parsed.hostKey());
        HostRecord existing = hosts.get(id);
        String sanitized = sanitizeLabel(rawLabel);

        String resolvedLabel;
        boolean customized;
        if (!sanitized.isEmpty()) {
            resolvedLabel = sanitized;
            customized = true;
        } else if (existing != null) {
            resolvedLabel = existing.label;
            customized = existing.labelCustomized;
        } else {
            resolvedLabel = parsed.defaultLabel();
            customized = false;
        }

        HostRecord saved = new HostRecord(
            id,
            resolvedLabel,
            parsed.mode,
            parsed.origin,
            parsed.instanceId,
            System.currentTimeMillis(),
            customized
        );
        hosts.put(id, saved);
        if (connectNow) {
            activeHostId = id;
        }
        persist();

        String nextOrigin = activeOrigin();
        String nextEntry = activeEntryUrl();
        return new ActivationResult(
            saved,
            nextOrigin,
            nextEntry,
            !prevOrigin.equals(nextOrigin),
            !prevEntry.equals(nextEntry)
        );
    }

    synchronized ActivationResult selectById(String id) {
        HostRecord target = id == null ? null : hosts.get(id);
        if (target == null) {
            return null;
        }
        String prevOrigin = activeOrigin();
        String prevEntry = activeEntryUrl();
        HostRecord touched = new HostRecord(
            target.id,
            target.label,
            target.mode,
            target.origin,
            target.instanceId,
            System.currentTimeMillis(),
            target.labelCustomized
        );
        hosts.put(touched.id, touched);
        activeHostId = touched.id;
        persist();
        return new ActivationResult(
            touched,
            touched.origin,
            touched.entryUrl(),
            !prevOrigin.equals(touched.origin),
            !prevEntry.equals(touched.entryUrl())
        );
    }

    synchronized boolean rename(String id, String rawLabel) {
        HostRecord target = id == null ? null : hosts.get(id);
        String sanitized = sanitizeLabel(rawLabel);
        if (target == null || sanitized.isEmpty()) {
            return false;
        }
        hosts.put(
            id,
            new HostRecord(
                target.id,
                sanitized,
                target.mode,
                target.origin,
                target.instanceId,
                target.lastUsedAt,
                true
            )
        );
        persist();
        return true;
    }

    synchronized String removeById(String id) {
        if (id == null || !hosts.containsKey(id)) {
            return "not_found";
        }
        if (id.equals(activeHostId)) {
            return "cannot_remove_active";
        }
        hosts.remove(id);
        persist();
        return null;
    }

    synchronized boolean reportHostLabel(String rawLabel) {
        HostRecord active = activeHost();
        if (active == null || active.labelCustomized) {
            return false;
        }
        String sanitized = sanitizeLabel(rawLabel);
        if (sanitized.isEmpty() || sanitized.equals(active.label)) {
            return false;
        }
        hosts.put(
            active.id,
            new HostRecord(
                active.id,
                sanitized,
                active.mode,
                active.origin,
                active.instanceId,
                active.lastUsedAt,
                false
            )
        );
        persist();
        return true;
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

    synchronized String buildShellInfoJson(String appVersion, String deviceLabel) {
        HostRecord active = activeHost();
        String activeJson;
        if (active != null) {
            activeJson = "{"
                + "\"id\":" + SimpleJson.quote(active.id) + ","
                + "\"label\":" + SimpleJson.quote(active.label) + ","
                + "\"mode\":" + SimpleJson.quote(active.mode) + ","
                + "\"origin\":" + SimpleJson.quote(active.origin) + ","
                + "\"instanceId\":" + SimpleJson.quote(active.instanceId)
                + "}";
        } else {
            activeJson = "{"
                + "\"id\":" + SimpleJson.quote(uuidOf(gateOrigin)) + ","
                + "\"label\":" + SimpleJson.quote(hostLabelForOrigin(gateOrigin)) + ","
                + "\"mode\":" + SimpleJson.quote(GateUrlPolicy.MODE_GATE) + ","
                + "\"origin\":" + SimpleJson.quote(gateOrigin) + ","
                + "\"instanceId\":null"
                + "}";
        }
        return "{"
            + "\"apiVersion\":2,"
            + "\"platform\":\"android\","
            + "\"appVersion\":" + SimpleJson.quote(appVersion) + ","
            + "\"deviceLabel\":" + SimpleJson.quote(deviceLabel) + ","
            + "\"gateOrigin\":" + SimpleJson.quote(gateOrigin) + ","
            + "\"defaultGateOrigin\":" + SimpleJson.quote(GateUrlPolicy.DEFAULT_ORIGIN) + ","
            + "\"activeHost\":" + activeJson + ","
            + "\"hosts\":" + listJson() + ","
            + "\"hostCount\":" + hosts.size() + ","
            + "\"canScanQr\":false"
            + "}";
    }

    private HostRecord decodeRecord(Map<String, Object> raw) {
        String origin = GateUrlPolicy.normalize(asString(raw.get("origin")));
        if (origin == null) {
            return null;
        }
        String rawInstance = asString(raw.get("instanceId"));
        String instanceId = GateUrlPolicy.isValidInstanceId(rawInstance) ? rawInstance : null;
        String rawMode = asString(raw.get("mode"));
        String mode;
        if (GateUrlPolicy.isPrivateLanOrigin(origin)) {
            mode = GateUrlPolicy.MODE_LAN;
            instanceId = null;
        } else if (GateUrlPolicy.MODE_LAN.equals(rawMode) && instanceId == null && GateUrlPolicy.isLocalNetworkOrigin(origin)) {
            mode = GateUrlPolicy.MODE_LAN;
        } else {
            mode = GateUrlPolicy.MODE_GATE;
        }

        GateUrlPolicy.ParsedHost parsed = new GateUrlPolicy.ParsedHost(mode, origin, instanceId);
        if (!parsed.isDevice()) {
            return null;
        }
        String storedLabel = sanitizeLabel(asString(raw.get("label")));
        boolean customized = raw.get("labelCustomized") instanceof Boolean flag && flag;
        String label = storedLabel.isEmpty() ? parsed.defaultLabel() : storedLabel;
        long lastUsedAt = asLong(raw.get("lastUsedAt"));
        return new HostRecord(uuidOf(parsed.hostKey()), label, mode, origin, instanceId, lastUsedAt, customized);
    }

    private void persist() {
        Map<String, String> values = new LinkedHashMap<>();
        values.put(KEY_GATE_ORIGIN, gateOrigin);
        values.put(KEY_HOSTS, listJson());
        values.put(KEY_UI_THEME, theme);
        values.put(KEY_UI_LOCALE, locale);
        if (activeHostId != null) {
            values.put(KEY_ACTIVE_HOST_ID, activeHostId);
            store.save(values);
        } else {
            store.save(values, KEY_ACTIVE_HOST_ID);
        }
    }

    private static String hostLabelForOrigin(String origin) {
        return new GateUrlPolicy.ParsedHost(GateUrlPolicy.MODE_GATE, origin, null).defaultLabel();
    }

    static String uuidOf(String key) {
        return UUID.nameUUIDFromBytes(key.getBytes(StandardCharsets.UTF_8)).toString();
    }

    static String sanitizeLabel(String raw) {
        if (raw == null) {
            return "";
        }
        String trimmed = raw.trim();
        if (trimmed.length() > MAX_LABEL_LENGTH) {
            return trimmed.substring(0, MAX_LABEL_LENGTH).trim();
        }
        return trimmed;
    }

    static String normalizeTheme(String raw) {
        if ("light".equals(raw) || "dark".equals(raw) || "system".equals(raw)) {
            return raw;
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
        if (value instanceof Long l) return l;
        if (value instanceof Number n) return n.longValue();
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
