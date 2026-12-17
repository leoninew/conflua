package cn.preflite.conflua;

import java.util.Locale;
import java.util.Map;

final class ClientPreferencesStore {

    private static final int MAX_CLIENT_DEVICE_LABEL_LENGTH = 64;
    private static final String KEY_UI_THEME = "ui_theme";
    private static final String KEY_UI_LOCALE = "ui_locale";
    private static final String KEY_UI_LANGUAGE = "ui_language";
    private static final String KEY_AUTO_READ_ALOUD = "auto_read_aloud";
    private static final String KEY_CLIENT_DEVICE_LABEL = "client_device_label";
    private static final String KEY_CLIENT_PREFS_SYNCED = "client_prefs_synced";
    private static final String KEY_BACKGROUND_KEEP_ALIVE = "background_keep_alive";

    private String theme;
    private String locale;
    private String language;
    private boolean autoReadAloud;
    private String clientDeviceLabel;
    private boolean clientPrefsSynced;
    private boolean backgroundKeepAlive;

    ClientPreferencesStore(ServerProfiles.Store store) {
        this.theme = normalizeTheme(store.getString(KEY_UI_THEME, "system"));
        this.locale = normalizeLocale(store.getString(KEY_UI_LOCALE, defaultLocale()));
        this.language = normalizeLanguage(store.getString(KEY_UI_LANGUAGE, "system"));
        this.autoReadAloud = "true".equalsIgnoreCase(store.getString(KEY_AUTO_READ_ALOUD, "false"));
        this.clientDeviceLabel = sanitizeClientDeviceLabel(store.getString(KEY_CLIENT_DEVICE_LABEL, ""));
        this.clientPrefsSynced = "true".equalsIgnoreCase(store.getString(KEY_CLIENT_PREFS_SYNCED, "false"));
        this.backgroundKeepAlive = "true".equalsIgnoreCase(store.getString(KEY_BACKGROUND_KEEP_ALIVE, "false"));
    }

    String theme() {
        return theme;
    }

    String locale() {
        return locale;
    }

    String language() {
        return language;
    }

    boolean autoReadAloud() {
        return autoReadAloud;
    }

    String clientDeviceLabel() {
        return clientDeviceLabel;
    }

    boolean clientPrefsSynced() {
        return clientPrefsSynced;
    }

    boolean backgroundKeepAlive() {
        return backgroundKeepAlive;
    }

    boolean setBackgroundKeepAlive(boolean enabled) {
        if (backgroundKeepAlive == enabled) {
            return false;
        }
        backgroundKeepAlive = enabled;
        return true;
    }

    boolean reloadBackgroundKeepAlive(ServerProfiles.Store store) {
        boolean stored = "true".equalsIgnoreCase(store.getString(KEY_BACKGROUND_KEEP_ALIVE, "false"));
        if (stored == backgroundKeepAlive) {
            return false;
        }
        backgroundKeepAlive = stored;
        return true;
    }

    boolean sync(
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
        return true;
    }

    void writeTo(Map<String, String> values) {
        values.put(KEY_UI_THEME, theme);
        values.put(KEY_UI_LOCALE, locale);
        values.put(KEY_UI_LANGUAGE, language);
        values.put(KEY_AUTO_READ_ALOUD, Boolean.toString(autoReadAloud));
        values.put(KEY_CLIENT_DEVICE_LABEL, clientDeviceLabel);
        values.put(KEY_CLIENT_PREFS_SYNCED, Boolean.toString(clientPrefsSynced));
        values.put(KEY_BACKGROUND_KEEP_ALIVE, Boolean.toString(backgroundKeepAlive));
    }

    String buildPreferencesJson() {
        return "{"
            + "\"synced\":" + clientPrefsSynced + ","
            + "\"theme\":" + SimpleJson.quote(theme) + ","
            + "\"language\":" + SimpleJson.quote(language) + ","
            + "\"autoReadAloud\":" + autoReadAloud + ","
            + "\"deviceLabel\":" + SimpleJson.quote(clientDeviceLabel) + ","
            + "\"backgroundKeepAlive\":" + backgroundKeepAlive
            + "}";
    }

    String buildEventJson() {
        return "{"
            + "\"theme\":" + SimpleJson.quote(theme) + ","
            + "\"language\":" + SimpleJson.quote(language) + ","
            + "\"locale\":" + SimpleJson.quote(locale) + ","
            + "\"autoReadAloud\":" + autoReadAloud + ","
            + "\"deviceLabel\":" + SimpleJson.quote(clientDeviceLabel) + ","
            + "\"backgroundKeepAlive\":" + backgroundKeepAlive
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

    static String sanitizeClientDeviceLabel(String raw) {
        return DeviceRecords.sanitizeText(raw, MAX_CLIENT_DEVICE_LABEL_LENGTH);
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
}
