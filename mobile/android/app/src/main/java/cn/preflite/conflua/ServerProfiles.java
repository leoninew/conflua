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

    static final class GatewayRecord {
        final String id;
        final String label;
        final String origin;
        final long lastUsedAt;
        final boolean labelCustomized;

        GatewayRecord(
            String id,
            String label,
            String origin,
            long lastUsedAt,
            boolean labelCustomized
        ) {
            this.id = id;
            this.label = label;
            this.origin = origin;
            this.lastUsedAt = lastUsedAt;
            this.labelCustomized = labelCustomized;
        }

        String toJson() {
            return "{"
                + "\"id\":" + SimpleJson.quote(id) + ","
                + "\"label\":" + SimpleJson.quote(label) + ","
                + "\"origin\":" + SimpleJson.quote(origin) + ","
                + "\"lastUsedAt\":" + lastUsedAt + ","
                + "\"labelCustomized\":" + labelCustomized
                + "}";
        }
    }

    static final class ActivationResult {
        final GatewayRecord gateway;
        final String origin;
        final boolean originChanged;

        ActivationResult(GatewayRecord gateway, String origin, boolean originChanged) {
            this.gateway = gateway;
            this.origin = origin;
            this.originChanged = originChanged;
        }
    }

    private static final int MAX_LABEL_LENGTH = 80;
    private static final int MAX_CLIENT_DEVICE_LABEL_LENGTH = 64;
    private static final String KEY_GATEWAYS = "gateways";
    private static final String KEY_ACTIVE_GATEWAY_ID = "active_gateway_id";
    private static final String KEY_UI_THEME = "ui_theme";
    private static final String KEY_UI_LOCALE = "ui_locale";
    private static final String KEY_UI_LANGUAGE = "ui_language";
    private static final String KEY_AUTO_READ_ALOUD = "auto_read_aloud";
    private static final String KEY_CLIENT_DEVICE_LABEL = "client_device_label";
    private static final String KEY_CLIENT_PREFS_SYNCED = "client_prefs_synced";

    // Legacy keys from previous mixed host/gateway iterations; cleared on persist.
    private static final String[] LEGACY_KEYS = { "gate_origin", "hosts", "active_host_id" };

    private final Store store;
    private final Map<String, GatewayRecord> gateways = new LinkedHashMap<>();
    private String activeGatewayId;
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

        List<Map<String, Object>> saved = SimpleJson.parseObjectArray(store.getString(KEY_GATEWAYS, "[]"));
        for (Map<String, Object> raw : saved) {
            GatewayRecord record = decodeRecord(raw);
            if (record != null) {
                gateways.put(record.id, record);
            }
        }

        if (gateways.isEmpty()) {
            GatewayRecord def = defaultGatewayRecord(System.currentTimeMillis());
            gateways.put(def.id, def);
        }

        String storedActive = store.getString(KEY_ACTIVE_GATEWAY_ID, null);
        if (storedActive != null && gateways.containsKey(storedActive)) {
            this.activeGatewayId = storedActive;
        } else {
            this.activeGatewayId = listRecords().get(0).id;
        }
        persist();
    }

    synchronized GatewayRecord activeGateway() {
        GatewayRecord active = activeGatewayId == null ? null : gateways.get(activeGatewayId);
        if (active != null) {
            return active;
        }
        if (gateways.isEmpty()) {
            GatewayRecord def = defaultGatewayRecord(System.currentTimeMillis());
            gateways.put(def.id, def);
            activeGatewayId = def.id;
            return def;
        }
        GatewayRecord first = listRecords().get(0);
        activeGatewayId = first.id;
        return first;
    }

    synchronized String activeGatewayId() {
        return activeGateway().id;
    }

    synchronized String activeOrigin() {
        return activeGateway().origin;
    }

    synchronized String activeLabel() {
        return activeGateway().label;
    }

    synchronized int count() {
        return gateways.size();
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

    synchronized String webViewProfile() {
        return uuidOf(activeOrigin());
    }

    synchronized boolean containsId(String id) {
        return id != null && gateways.containsKey(id);
    }

    synchronized GatewayRecord getById(String id) {
        return id == null ? null : gateways.get(id);
    }

    synchronized List<GatewayRecord> listRecords() {
        return new ArrayList<>(gateways.values());
    }

    synchronized String listJson() {
        StringBuilder sb = new StringBuilder("[");
        List<GatewayRecord> list = listRecords();
        for (int i = 0; i < list.size(); i++) {
            if (i > 0) sb.append(',');
            sb.append(list.get(i).toJson());
        }
        return sb.append(']').toString();
    }

    synchronized ActivationResult addGateway(String rawOrigin, String rawLabel, boolean connectNow) {
        String origin = GateUrlPolicy.normalizeGatewayInput(rawOrigin);
        if (origin == null) {
            return null;
        }

        String prevOrigin = activeOrigin();
        String id = uuidOf(origin);
        GatewayRecord existing = gateways.get(id);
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
            resolvedLabel = GateUrlPolicy.defaultLabelForOrigin(origin);
            customized = false;
        }

        long timestamp = connectNow || existing == null ? System.currentTimeMillis() : existing.lastUsedAt;
        GatewayRecord saved = new GatewayRecord(id, resolvedLabel, origin, timestamp, customized);
        gateways.put(id, saved);
        if (connectNow) {
            activeGatewayId = id;
        }
        persist();

        String nextOrigin = activeOrigin();
        return new ActivationResult(saved, nextOrigin, !prevOrigin.equals(nextOrigin));
    }

    synchronized ActivationResult selectGateway(String id) {
        GatewayRecord target = id == null ? null : gateways.get(id);
        if (target == null) {
            return null;
        }
        String prevOrigin = activeOrigin();
        GatewayRecord touched = new GatewayRecord(
            target.id,
            target.label,
            target.origin,
            System.currentTimeMillis(),
            target.labelCustomized
        );
        gateways.put(touched.id, touched);
        activeGatewayId = touched.id;
        persist();
        return new ActivationResult(touched, touched.origin, !prevOrigin.equals(touched.origin));
    }

    synchronized boolean renameGateway(String id, String rawLabel) {
        GatewayRecord target = id == null ? null : gateways.get(id);
        String sanitized = sanitizeLabel(rawLabel);
        if (target == null || sanitized.isEmpty()) {
            return false;
        }
        gateways.put(
            id,
            new GatewayRecord(
                target.id,
                sanitized,
                target.origin,
                target.lastUsedAt,
                true
            )
        );
        persist();
        return true;
    }

    synchronized String removeGateway(String id) {
        if (id == null || !gateways.containsKey(id)) {
            return "not_found";
        }
        if (id.equals(activeGatewayId())) {
            return "cannot_remove_active";
        }
        gateways.remove(id);
        persist();
        return null;
    }

    synchronized ActivationResult restoreDefaultGateway(boolean connectNow) {
        String prevOrigin = activeOrigin();
        String defaultId = uuidOf(GateUrlPolicy.DEFAULT_ORIGIN);
        GatewayRecord existing = gateways.get(defaultId);
        GatewayRecord target;
        if (existing != null) {
            target = connectNow
                ? new GatewayRecord(
                    existing.id,
                    existing.label,
                    existing.origin,
                    System.currentTimeMillis(),
                    existing.labelCustomized
                )
                : existing;
        } else {
            target = defaultGatewayRecord(System.currentTimeMillis());
        }
        gateways.put(target.id, target);
        if (connectNow) {
            activeGatewayId = target.id;
        }
        persist();
        String nextOrigin = activeOrigin();
        return new ActivationResult(target, nextOrigin, !prevOrigin.equals(nextOrigin));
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
        if (
            clientPrefsSynced &&
            nextTheme.equals(theme) &&
            nextLanguage.equals(language) &&
            nextLocale.equals(locale) &&
            nextAutoReadAloud == autoReadAloud &&
            nextDeviceLabel.equals(clientDeviceLabel)
        ) {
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
        GatewayRecord active = activeGateway();
        return "{"
            + "\"apiVersion\":3,"
            + "\"platform\":\"android\","
            + "\"appVersion\":" + SimpleJson.quote(appVersion) + ","
            + "\"deviceLabel\":" + SimpleJson.quote(deviceLabel) + ","
            + "\"defaultGatewayOrigin\":" + SimpleJson.quote(GateUrlPolicy.DEFAULT_ORIGIN) + ","
            + "\"activeGateway\":" + active.toJson() + ","
            + "\"gateways\":" + listJson() + ","
            + "\"gatewayCount\":" + gateways.size() + ","
            + "\"canScanQr\":false,"
            + "\"clientPreferences\":" + buildClientPreferencesJson()
            + "}";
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

    private GatewayRecord decodeRecord(Map<String, Object> raw) {
        String origin = GateUrlPolicy.normalizeGatewayInput(asString(raw.get("origin")));
        if (origin == null) {
            return null;
        }
        String storedLabel = sanitizeLabel(asString(raw.get("label")));
        boolean customized = raw.get("labelCustomized") instanceof Boolean flag && flag;
        String label = customized && !storedLabel.isEmpty()
            ? storedLabel
            : GateUrlPolicy.defaultLabelForOrigin(origin);
        long lastUsedAt = asLong(raw.get("lastUsedAt"));
        return new GatewayRecord(uuidOf(origin), label, origin, lastUsedAt, customized);
    }

    private static GatewayRecord defaultGatewayRecord(long timestamp) {
        return new GatewayRecord(
            uuidOf(GateUrlPolicy.DEFAULT_ORIGIN),
            GateUrlPolicy.defaultLabelForOrigin(GateUrlPolicy.DEFAULT_ORIGIN),
            GateUrlPolicy.DEFAULT_ORIGIN,
            timestamp,
            false
        );
    }

    private void persist() {
        Map<String, String> values = new LinkedHashMap<>();
        values.put(KEY_GATEWAYS, listJson());
        values.put(KEY_ACTIVE_GATEWAY_ID, activeGatewayId());
        values.put(KEY_UI_THEME, theme);
        values.put(KEY_UI_LOCALE, locale);
        values.put(KEY_UI_LANGUAGE, language);
        values.put(KEY_AUTO_READ_ALOUD, Boolean.toString(autoReadAloud));
        values.put(KEY_CLIENT_DEVICE_LABEL, clientDeviceLabel);
        values.put(KEY_CLIENT_PREFS_SYNCED, Boolean.toString(clientPrefsSynced));
        store.save(values, LEGACY_KEYS);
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

    static String sanitizeClientDeviceLabel(String raw) {
        if (raw == null) {
            return "";
        }
        String cleaned = raw.replaceAll("[\\u0000-\\u001F\\u007F]", "").trim();
        if (cleaned.length() > MAX_CLIENT_DEVICE_LABEL_LENGTH) {
            return cleaned.substring(0, MAX_CLIENT_DEVICE_LABEL_LENGTH).trim();
        }
        return cleaned;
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
