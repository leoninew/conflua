package cn.preflite.conflua;

import android.content.SharedPreferences;
import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.UUID;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

final class ServerProfiles {
    private final SharedPreferences preferences;
    private final Map<String, JSONObject> entries = new LinkedHashMap<>();
    private final String legacyOrigin;
    private String activeOrigin;

    ServerProfiles(SharedPreferences preferences) {
        this.preferences = preferences;
        legacyOrigin = GateUrlPolicy.configuredOrigin(preferences.getString("legacy_cookie_origin", preferences.getString("gate_origin", null)));
        activeOrigin = GateUrlPolicy.configuredOrigin(preferences.getString("active_origin", legacyOrigin));
        try {
            JSONArray saved = new JSONArray(preferences.getString("server_profiles", "[]"));
            for (int index = 0; index < saved.length(); index++) {
                JSONObject record = saved.optJSONObject(index);
                if (record == null) continue;
                String origin = GateUrlPolicy.normalize(record.optString("origin"));
                if (origin != null) put(origin, record.optString("label"), record.optLong("lastUsedAt"));
            }
        } catch (JSONException invalidProfiles) {
            entries.clear();
        }
        activate(activeOrigin, null);
    }

    String activeOrigin() {
        return activeOrigin;
    }

    String webViewProfile() {
        return activeOrigin.equals(legacyOrigin) ? null : id(activeOrigin);
    }

    JSONArray list() {
        return new JSONArray(entries.values());
    }

    boolean contains(String origin) {
        return entries.containsKey(origin);
    }

    void activate(String origin, String label) {
        JSONObject existing = entries.get(origin);
        if (existing != null && (label == null || label.trim().isEmpty())) label = existing.optString("label");
        put(origin, label, System.currentTimeMillis());
        activeOrigin = origin;
        persist();
    }

    void remove(String origin) {
        if (!activeOrigin.equals(origin) && entries.remove(origin) != null) persist();
    }

    private static String id(String origin) {
        return UUID.nameUUIDFromBytes(origin.getBytes(StandardCharsets.UTF_8)).toString();
    }

    private void put(String origin, String label, long timestamp) {
        String name = label == null || label.trim().isEmpty() ? origin : label.trim();
        try {
            entries.put(origin, new JSONObject().put("origin", origin).put("id", id(origin)).put("label", name)
                .put("kind", GateUrlPolicy.isPrivateLanOrigin(origin) ? "lan" : "gate").put("lastUsedAt", timestamp));
        } catch (JSONException invalidKey) {
            throw new IllegalStateException(invalidKey);
        }
    }

    private void persist() {
        preferences.edit().putString("server_profiles", list().toString()).putString("active_origin", activeOrigin)
            .putString("legacy_cookie_origin", legacyOrigin).remove("gate_origin").apply();
    }
}
