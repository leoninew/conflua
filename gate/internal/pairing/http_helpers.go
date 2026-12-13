package pairing

import (
	"encoding/json"
	"io"
	"log/slog"
	"net/http"
	"strings"
	"time"

	"conflua/gate/internal/registry"
	v1 "conflua/gate/protocol/v1"
)

func (b *Broker) resolveTarget(
	w http.ResponseWriter,
	r *http.Request,
	method string,
	checkOrigin bool,
	requireOnline bool,
	originRejectLog string,
) (string, *registry.TunnelSession, bool) {
	w.Header().Set("Cache-Control", "no-store")
	if r.Method != method {
		w.WriteHeader(http.StatusMethodNotAllowed)
		return "", nil, false
	}
	if checkOrigin && !b.cfg.OriginAllowed(r) {
		slog.Warn(originRejectLog, "reason", v1.CodeOriginForbidden, "origin", r.Header.Get("Origin"), "clientIP", b.cfg.ClientIP(r))
		v1.WriteError(w, r, v1.CodeOriginForbidden)
		return "", nil, false
	}
	serverDeviceID, errCode, ok := v1.ResolveTargetDevice(r)
	if !ok {
		v1.WriteError(w, r, errCode)
		return "", nil, false
	}
	if !b.registry.HasInstance(serverDeviceID) {
		v1.WriteError(w, r, v1.CodeDeviceNotFound)
		return "", nil, false
	}
	tunnel := b.registry.Get(serverDeviceID)
	if requireOnline && tunnel == nil {
		v1.WriteError(w, r, v1.CodeDeviceOffline)
		return "", nil, false
	}
	return serverDeviceID, tunnel, true
}

func (b *Broker) resolveOnlineTarget(
	w http.ResponseWriter,
	r *http.Request,
	originRejectLog string,
) (string, *registry.TunnelSession, bool) {
	return b.resolveTarget(w, r, http.MethodPost, true, true, originRejectLog)
}

func readJSONObject(r *http.Request, maxBytes int64, allowEmpty bool) (map[string]any, bool) {
	bodyBytes, err := io.ReadAll(io.LimitReader(r.Body, maxBytes+1))
	if err != nil || int64(len(bodyBytes)) > maxBytes {
		return nil, false
	}
	if len(strings.TrimSpace(string(bodyBytes))) == 0 {
		return nil, allowEmpty
	}
	var rawMap map[string]any
	if err := json.Unmarshal(bodyBytes, &rawMap); err != nil || rawMap == nil {
		return nil, false
	}
	return rawMap, true
}

func parseOptionalStringField(rawMap map[string]any, key string, maxLen int) (string, bool) {
	val, exists := rawMap[key]
	if !exists || val == nil {
		return "", true
	}
	s, ok := val.(string)
	if !ok {
		return "", false
	}
	trimmed := strings.TrimSpace(s)
	if maxLen > 0 && len(trimmed) > maxLen {
		return "", false
	}
	return trimmed, true
}

func parseRequiredStringField(rawMap map[string]any, key string, maxLen int) (string, bool) {
	val, exists := rawMap[key]
	if !exists || val == nil {
		return "", false
	}
	s, ok := val.(string)
	if !ok {
		return "", false
	}
	trimmed := strings.TrimSpace(s)
	if trimmed == "" || (maxLen > 0 && len(trimmed) > maxLen) {
		return "", false
	}
	return trimmed, true
}

func (b *Broker) setCookie(w http.ResponseWriter, r *http.Request, name, value string, maxAge int) {
	c := &http.Cookie{
		Name:     name,
		Value:    value,
		Path:     "/",
		MaxAge:   maxAge,
		HttpOnly: true,
		Secure:   b.cfg.IsSecureRequest(r),
		SameSite: http.SameSiteLaxMode,
	}
	if maxAge <= 0 {
		c.Expires = time.Unix(0, 0).UTC()
	}
	http.SetCookie(w, c)
}

func writeJSON(w http.ResponseWriter, status int, payload any) {
	w.Header().Set("Content-Type", v1.ContentTypeJSON)
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(payload)
}
