package pairing

import (
	"context"
	"errors"
	"log/slog"
	"net/http"
	"strings"

	"conflua/gate/internal/registry"
	v1 "conflua/gate/protocol/v1"
)

func (b *Broker) HandleDeviceAuthChallenge(w http.ResponseWriter, r *http.Request) {
	serverDeviceID, tunnel, ok := b.resolveOnlineTarget(w, r, "device auth challenge rejected")
	if !ok {
		return
	}

	rawMap, ok := readJSONObject(r, 16*1024, false)
	if !ok {
		v1.WriteError(w, r, v1.CodeInvalidDeviceAuth)
		return
	}
	clientDeviceID, ok := parseRequiredStringField(rawMap, "clientDeviceId", 64)
	if !ok || !v1.IsValidClientDeviceID(clientDeviceID) {
		v1.WriteError(w, r, v1.CodeInvalidDeviceAuth)
		return
	}

	clientIP := b.cfg.ClientIP(r)
	if !b.allowAuthChallengeAttempt(clientIP, b.nowFn()) {
		slog.Warn("device auth challenge rate limited", "serverDeviceId", serverDeviceID, "clientIP", clientIP)
		v1.WriteError(w, r, v1.CodePairingRateLimited, [2]string{"Retry-After", "30"})
		return
	}

	ctx, cancel := context.WithTimeout(r.Context(), b.cfg.UpstreamTimeout)
	res, err := tunnel.RequestDeviceAuthChallenge(ctx, clientDeviceID, "gate")
	cancel()
	if err != nil {
		if errors.Is(err, registry.ErrInstanceOffline) {
			v1.WriteError(w, r, v1.CodeDeviceOffline)
			return
		}
		v1.WriteError(w, r, v1.CodeUpstreamTimeout)
		return
	}
	if !res.OK {
		b.writeDeviceAuthError(w, r, res.ErrorCode, v1.CodeDeviceNotTrusted)
		return
	}
	if res.ChallengeID == "" || res.Nonce == "" || res.ExpiresAt == "" || (res.ServerDeviceID != "" && res.ServerDeviceID != serverDeviceID) {
		v1.WriteError(w, r, v1.CodeUpstreamTimeout)
		return
	}
	writeJSON(w, http.StatusOK, v1.DeviceAuthChallengeResponse{
		ChallengeID:    res.ChallengeID,
		Nonce:          res.Nonce,
		ServerDeviceID: serverDeviceID,
		ExpiresAt:      res.ExpiresAt,
	})
}

func (b *Broker) HandleDeviceAuthExchange(w http.ResponseWriter, r *http.Request) {
	serverDeviceID, tunnel, ok := b.resolveOnlineTarget(w, r, "device auth exchange rejected")
	if !ok {
		return
	}

	rawMap, ok := readJSONObject(r, 16*1024, false)
	if !ok {
		v1.WriteError(w, r, v1.CodeInvalidDeviceAuth)
		return
	}
	challengeID, ok := parseRequiredStringField(rawMap, "challengeId", 128)
	if !ok {
		v1.WriteError(w, r, v1.CodeInvalidDeviceAuth)
		return
	}
	clientDeviceID, ok := parseRequiredStringField(rawMap, "clientDeviceId", 64)
	if !ok || !v1.IsValidClientDeviceID(clientDeviceID) {
		v1.WriteError(w, r, v1.CodeInvalidDeviceAuth)
		return
	}
	signature, ok := parseRequiredStringField(rawMap, "signature", 2048)
	if !ok {
		v1.WriteError(w, r, v1.CodeInvalidDeviceAuth)
		return
	}

	clientIP := b.cfg.ClientIP(r)
	if !b.allowAuthExchangeAttempt(clientIP, b.nowFn()) {
		slog.Warn("device auth exchange rate limited", "serverDeviceId", serverDeviceID, "clientIP", clientIP)
		v1.WriteError(w, r, v1.CodePairingRateLimited, [2]string{"Retry-After", "30"})
		return
	}

	ctx, cancel := context.WithTimeout(r.Context(), b.cfg.UpstreamTimeout)
	res, err := tunnel.RequestDeviceAuthExchange(ctx, challengeID, clientDeviceID, signature, "gate")
	cancel()
	if err != nil {
		if errors.Is(err, registry.ErrInstanceOffline) {
			v1.WriteError(w, r, v1.CodeDeviceOffline)
			return
		}
		v1.WriteError(w, r, v1.CodeUpstreamTimeout)
		return
	}
	if !res.OK {
		b.writeDeviceAuthError(w, r, res.ErrorCode, v1.CodeInvalidDeviceSignature)
		return
	}
	if res.GrantID == "" || res.DeviceToken == "" || (res.ServerDeviceID != "" && res.ServerDeviceID != serverDeviceID) {
		v1.WriteError(w, r, v1.CodeUpstreamTimeout)
		return
	}

	slog.Info("device auth exchanged", "serverDeviceId", serverDeviceID, "clientDeviceId", clientDeviceID, "grantId", res.GrantID, "clientIP", clientIP)
	b.setCookie(w, r, v1.GrantCookiePrefix+serverDeviceID, res.DeviceToken, v1.GrantMaxAgeSeconds)
	writeJSON(w, http.StatusOK, v1.DeviceAuthExchangeResponse{
		Status:         "authorized",
		ServerDeviceID: serverDeviceID,
		GrantID:        res.GrantID,
	})
}

func (b *Broker) writeDeviceAuthError(w http.ResponseWriter, r *http.Request, rawCode string, fallback v1.ErrorCode) {
	candidate := v1.ErrorCode(strings.TrimSpace(rawCode))
	if candidate == v1.CodePairingRateLimited {
		v1.WriteError(w, r, v1.CodePairingRateLimited, [2]string{"Retry-After", "30"})
		return
	}
	code := fallback
	if candidate != "" {
		if _, ok := v1.LookupErrorSpec(candidate); ok {
			code = candidate
		}
	}
	v1.WriteError(w, r, code)
}
