package pairing

import (
	"context"
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"math/big"
	"net/http"
	"strings"
	"sync"
	"time"

	"conflua/gate/internal/config"
	"conflua/gate/internal/registry"
	v1 "conflua/gate/protocol/v1"
)

type pairRecord struct {
	RequestID      string
	ServerDeviceID string
	ConfirmCode    string
	ClaimSecret    string
	Status         v1.PairingStatus
	ExpiresAt      time.Time
	ClaimExpiresAt time.Time
	GrantID        string
	TokenBytes     []byte
}

func (p *pairRecord) wipe() {
	if len(p.TokenBytes) > 0 {
		clear(p.TokenBytes)
		p.TokenBytes = nil
	}
	p.ClaimSecret = ""
}

func (p *pairRecord) state(now time.Time, online bool) v1.PairingStatus {
	if !now.Before(p.ExpiresAt) || (p.Status == v1.PairingApproved && !now.Before(p.ClaimExpiresAt)) {
		return v1.PairingExpired
	}
	if !online {
		return v1.PairingOffline
	}
	return p.Status
}

func (p *pairRecord) toTicket(now time.Time, online bool) v1.PairingTicket {
	return v1.PairingTicket{
		RequestID:      p.RequestID,
		ServerDeviceID: p.ServerDeviceID,
		ConfirmCode:    p.ConfirmCode,
		Status:         p.state(now, online),
		ExpiresAt:      p.ExpiresAt.UTC().Format(time.RFC3339),
	}
}

type Broker struct {
	cfg      *config.Config
	registry *registry.Registry
	nowFn    func() time.Time

	mu           sync.Mutex
	pairings     map[string]*pairRecord
	ipAttempts   map[string][]time.Time
	authAttempts map[string][]time.Time

	stopCh   chan struct{}
	stopOnce sync.Once
}

func NewBroker(cfg *config.Config, reg *registry.Registry) *Broker {
	b := &Broker{
		cfg:          cfg,
		registry:     reg,
		nowFn:        time.Now,
		pairings:     make(map[string]*pairRecord),
		ipAttempts:   make(map[string][]time.Time),
		authAttempts: make(map[string][]time.Time),
		stopCh:       make(chan struct{}),
	}
	go b.cleanupLoop()
	return b
}

func (b *Broker) Close() {
	b.stopOnce.Do(func() {
		close(b.stopCh)
		b.mu.Lock()
		for id, rec := range b.pairings {
			rec.wipe()
			delete(b.pairings, id)
		}
		b.ipAttempts = make(map[string][]time.Time)
		b.authAttempts = make(map[string][]time.Time)
		b.mu.Unlock()
	})
}

func (b *Broker) cleanupLoop() {
	ticker := time.NewTicker(5 * time.Second)
	defer ticker.Stop()
	for {
		select {
		case <-b.stopCh:
			return
		case <-ticker.C:
			b.mu.Lock()
			b.pruneLocked(b.nowFn())
			b.mu.Unlock()
		}
	}
}

func (b *Broker) pruneLocked(now time.Time) {
	for id, rec := range b.pairings {
		if !now.Before(rec.ExpiresAt) || (rec.Status == v1.PairingApproved && !now.Before(rec.ClaimExpiresAt)) {
			rec.wipe()
			delete(b.pairings, id)
		}
	}
	cutoff := now.Add(-time.Minute)
	pruneAttemptMap(b.ipAttempts, cutoff)
	pruneAttemptMap(b.authAttempts, cutoff)
}

func pruneAttemptMap(attempts map[string][]time.Time, cutoff time.Time) {
	for ip, times := range attempts {
		kept := times[:0]
		for _, ts := range times {
			if ts.After(cutoff) {
				kept = append(kept, ts)
			}
		}
		if len(kept) == 0 {
			delete(attempts, ip)
		} else {
			attempts[ip] = kept
		}
	}
}

func (b *Broker) HandlePairDecision(serverDeviceID string, decision v1.PairDecisionPayload) {
	now := b.nowFn()
	b.mu.Lock()
	defer b.mu.Unlock()
	b.pruneLocked(now)
	rec, ok := b.pairings[decision.RequestID]
	if !ok || rec.ServerDeviceID != serverDeviceID || rec.state(now, true) != v1.PairingPending {
		return
	}
	if decision.Approved && decision.GrantID != "" && decision.DeviceToken != "" {
		rec.Status = v1.PairingApproved
		rec.GrantID = decision.GrantID
		rec.TokenBytes = []byte(decision.DeviceToken)
		claimExpiresAt := now.Add(b.cfg.ClaimMemoryTTL)
		if claimExpiresAt.After(rec.ExpiresAt) {
			claimExpiresAt = rec.ExpiresAt
		}
		rec.ClaimExpiresAt = claimExpiresAt
		slog.Info("pairing decision received", "serverDeviceId", serverDeviceID, "requestId", decision.RequestID, "approved", true, "grantId", decision.GrantID)
	} else if !decision.Approved {
		rec.Status = v1.PairingRejected
		if len(rec.TokenBytes) > 0 {
			clear(rec.TokenBytes)
			rec.TokenBytes = nil
		}
		slog.Info("pairing decision received", "serverDeviceId", serverDeviceID, "requestId", decision.RequestID, "approved", false)
	}
}

func (b *Broker) HandleAccess(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	if r.Method != http.MethodGet {
		w.WriteHeader(http.StatusMethodNotAllowed)
		return
	}
	serverDeviceID, errCode, ok := v1.ResolveTargetDevice(r)
	if !ok {
		v1.WriteError(w, r, errCode)
		return
	}
	if !b.registry.HasInstance(serverDeviceID) {
		v1.WriteError(w, r, v1.CodeDeviceNotFound)
		return
	}

	cookieName := v1.GrantCookiePrefix + serverDeviceID
	var token string
	if c, err := r.Cookie(cookieName); err == nil {
		token = c.Value
	}

	tunnel := b.registry.Get(serverDeviceID)
	var state v1.AccessState
	switch {
	case tunnel == nil:
		state = v1.AccessOffline
	case token == "":
		state = v1.AccessUnpaired
	default:
		ctx, cancel := context.WithTimeout(r.Context(), b.cfg.UpstreamTimeout)
		res, err := tunnel.CheckAccess(ctx, token)
		cancel()
		if err != nil {
			if err == registry.ErrInstanceOffline {
				state = v1.AccessOffline
			} else {
				v1.WriteError(w, r, v1.CodeUpstreamTimeout)
				return
			}
		} else if res.Authorized {
			state = v1.AccessAuthorized
		} else {
			state = v1.AccessRevoked
		}
	}

	if state == v1.AccessRevoked {
		b.setCookie(w, r, cookieName, "", -1)
	}
	writeJSON(w, http.StatusOK, v1.AccessResponse{
		State:          state,
		ServerDeviceID: serverDeviceID,
	})
}

func (b *Broker) HandleCreatePairing(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	if r.Method != http.MethodPost {
		w.WriteHeader(http.StatusMethodNotAllowed)
		return
	}
	if !b.cfg.OriginAllowed(r) {
		slog.Warn("pairing rejected", "reason", v1.CodeOriginForbidden, "origin", r.Header.Get("Origin"), "clientIP", b.cfg.ClientIP(r))
		v1.WriteError(w, r, v1.CodeOriginForbidden)
		return
	}
	serverDeviceID, errCode, ok := v1.ResolveTargetDevice(r)
	if !ok {
		v1.WriteError(w, r, errCode)
		return
	}
	if !b.registry.HasInstance(serverDeviceID) {
		v1.WriteError(w, r, v1.CodeDeviceNotFound)
		return
	}
	tunnel := b.registry.Get(serverDeviceID)
	if tunnel == nil {
		v1.WriteError(w, r, v1.CodeDeviceOffline)
		return
	}

	bodyBytes, err := io.ReadAll(io.LimitReader(r.Body, 16*1024+1))
	if err != nil || len(bodyBytes) > 16*1024 {
		v1.WriteError(w, r, v1.CodeInvalidDeviceRouting)
		return
	}
	label := "Web Browser"
	var (
		clientDeviceID      string
		clientKeyAlgorithm  string
		clientPublicKey     string
		clientProof         string
		clientProofIssuedAt string
	)
	if len(strings.TrimSpace(string(bodyBytes))) > 0 {
		var rawMap map[string]any
		if err := json.Unmarshal(bodyBytes, &rawMap); err != nil {
			v1.WriteError(w, r, v1.CodeInvalidDeviceRouting)
			return
		}
		if rawLabel, exists := rawMap["deviceLabel"]; exists && rawLabel != nil {
			strLabel, ok := rawLabel.(string)
			if !ok {
				v1.WriteError(w, r, v1.CodeInvalidDeviceRouting)
				return
			}
			trimmed := strings.TrimSpace(strLabel)
			if trimmed != "" {
				if len(trimmed) > 128 {
					trimmed = trimmed[:128]
				}
				label = trimmed
			}
		}
		var okField bool
		if clientDeviceID, okField = parseOptionalStringField(rawMap, "clientDeviceId", 64); !okField || (clientDeviceID != "" && !v1.IsValidClientDeviceID(clientDeviceID)) {
			v1.WriteError(w, r, v1.CodeInvalidDeviceAuth)
			return
		}
		if clientKeyAlgorithm, okField = parseOptionalStringField(rawMap, "clientKeyAlgorithm", 64); !okField {
			v1.WriteError(w, r, v1.CodeInvalidDeviceAuth)
			return
		}
		if clientPublicKey, okField = parseOptionalStringField(rawMap, "clientPublicKey", 2048); !okField {
			v1.WriteError(w, r, v1.CodeInvalidDeviceAuth)
			return
		}
		if clientProof, okField = parseOptionalStringField(rawMap, "clientProof", 2048); !okField {
			v1.WriteError(w, r, v1.CodeInvalidDeviceAuth)
			return
		}
		if clientProofIssuedAt, okField = parseOptionalStringField(rawMap, "clientProofIssuedAt", 64); !okField {
			v1.WriteError(w, r, v1.CodeInvalidDeviceAuth)
			return
		}
	}

	now := b.nowFn()
	clientIP := b.cfg.ClientIP(r)
	reqID, confirmCode, claimSecret, err := generatePairingTokens()
	if err != nil {
		v1.WriteError(w, r, v1.CodeUpstreamTimeout)
		return
	}
	pairingTTL := b.effectivePairingTTL()
	expiresAt := now.Add(pairingTTL)
	rec := &pairRecord{
		RequestID:      reqID,
		ServerDeviceID: serverDeviceID,
		ConfirmCode:    confirmCode,
		ClaimSecret:    claimSecret,
		Status:         v1.PairingPending,
		ExpiresAt:      expiresAt,
	}

	b.mu.Lock()
	b.pruneLocked(now)
	attempts := b.ipAttempts[clientIP]
	pendingCount := 0
	for _, existing := range b.pairings {
		if existing.ServerDeviceID == serverDeviceID && existing.state(now, true) == v1.PairingPending {
			pendingCount++
		}
	}
	if len(attempts) >= b.cfg.PairRateLimitPerMinute || pendingCount >= b.cfg.PairMaxPendingPerInstance {
		b.mu.Unlock()
		slog.Warn("pairing rate limited", "serverDeviceId", serverDeviceID, "clientIP", clientIP, "ipAttempts", len(attempts), "pendingCount", pendingCount)
		v1.WriteError(w, r, v1.CodePairingRateLimited, [2]string{"Retry-After", "30"})
		return
	}
	b.ipAttempts[clientIP] = append(attempts, now)
	b.pairings[rec.RequestID] = rec
	b.mu.Unlock()

	fpDigest := sha256.Sum256([]byte(claimSecret))
	fingerprint := hex.EncodeToString(fpDigest[:])[:16]

	sendCtx, cancel := context.WithTimeout(r.Context(), b.cfg.UpstreamTimeout)
	err = tunnel.SendPairRequest(sendCtx, v1.PairRequestPayload{
		RequestID:           rec.RequestID,
		ServerDeviceID:      serverDeviceID,
		DeviceLabel:         label,
		Fingerprint:         fingerprint,
		ConfirmCode:         rec.ConfirmCode,
		ExpiresAt:           rec.ExpiresAt.UTC().Format(time.RFC3339),
		ClientDeviceID:      clientDeviceID,
		ClientKeyAlgorithm:  clientKeyAlgorithm,
		ClientPublicKey:     clientPublicKey,
		ClientProof:         clientProof,
		ClientProofIssuedAt: clientProofIssuedAt,
	})
	cancel()
	if err != nil {
		b.mu.Lock()
		if current := b.pairings[rec.RequestID]; current == rec {
			current.wipe()
			delete(b.pairings, rec.RequestID)
		}
		b.mu.Unlock()
		slog.Warn("pairing dispatch failed", "serverDeviceId", serverDeviceID, "requestId", rec.RequestID, "err", err)
		v1.WriteError(w, r, v1.CodeDeviceOffline)
		return
	}

	slog.Info("pairing created", "serverDeviceId", serverDeviceID, "requestId", rec.RequestID, "clientIP", clientIP)
	b.setCookie(w, r, v1.ClaimCookieName, rec.ClaimSecret, int(pairingTTL.Seconds()))
	writeJSON(w, http.StatusOK, rec.toTicket(now, true))
}

func (b *Broker) effectivePairingTTL() time.Duration {
	ttl := b.cfg.PairingTTL
	if ttl <= 0 {
		ttl = time.Duration(v1.PairingTTLSeconds) * time.Second
	}
	if ttl > config.MaxPairingTTL {
		return config.MaxPairingTTL
	}
	return ttl
}

func (b *Broker) HandlePairingStatus(w http.ResponseWriter, r *http.Request, requestID string) {
	w.Header().Set("Cache-Control", "no-store")
	if r.Method != http.MethodGet {
		w.WriteHeader(http.StatusMethodNotAllowed)
		return
	}
	claimCookie, _ := r.Cookie(v1.ClaimCookieName)
	now := b.nowFn()

	b.mu.Lock()
	b.pruneLocked(now)
	rec := b.findAuthorizedRecordLocked(requestID, claimCookie)
	if rec == nil {
		b.mu.Unlock()
		v1.WriteError(w, r, v1.CodePairingExpired)
		return
	}
	recInstance := rec.ServerDeviceID
	online := b.registry.Get(recInstance) != nil
	ticket := rec.toTicket(now, online)
	b.mu.Unlock()

	targetID, errCode, ok := v1.ResolveTargetDevice(r)
	if !ok {
		v1.WriteError(w, r, errCode)
		return
	}
	if !b.registry.HasInstance(targetID) {
		v1.WriteError(w, r, v1.CodeDeviceNotFound)
		return
	}
	if targetID != recInstance {
		v1.WriteError(w, r, v1.CodeInvalidDeviceRouting)
		return
	}
	writeJSON(w, http.StatusOK, ticket)
}

func (b *Broker) HandleClaimPairing(w http.ResponseWriter, r *http.Request, requestID string) {
	w.Header().Set("Cache-Control", "no-store")
	if r.Method != http.MethodPost {
		w.WriteHeader(http.StatusMethodNotAllowed)
		return
	}
	if !b.cfg.OriginAllowed(r) {
		slog.Warn("pairing rejected", "reason", v1.CodeOriginForbidden, "origin", r.Header.Get("Origin"), "clientIP", b.cfg.ClientIP(r))
		v1.WriteError(w, r, v1.CodeOriginForbidden)
		return
	}
	claimCookie, _ := r.Cookie(v1.ClaimCookieName)
	now := b.nowFn()

	b.mu.Lock()
	b.pruneLocked(now)
	rec := b.findAuthorizedRecordLocked(requestID, claimCookie)
	if rec == nil {
		b.mu.Unlock()
		v1.WriteError(w, r, v1.CodePairingExpired)
		return
	}
	targetID, errCode, ok := v1.ResolveTargetDevice(r)
	if !ok {
		b.mu.Unlock()
		v1.WriteError(w, r, errCode)
		return
	}
	if !b.registry.HasInstance(targetID) {
		b.mu.Unlock()
		v1.WriteError(w, r, v1.CodeDeviceNotFound)
		return
	}
	if targetID != rec.ServerDeviceID {
		b.mu.Unlock()
		v1.WriteError(w, r, v1.CodeInvalidDeviceRouting)
		return
	}
	online := b.registry.Get(targetID) != nil
	state := rec.state(now, online)
	if state == v1.PairingOffline {
		b.mu.Unlock()
		v1.WriteError(w, r, v1.CodeDeviceOffline)
		return
	}
	if state != v1.PairingApproved || len(rec.TokenBytes) == 0 || rec.GrantID == "" {
		b.mu.Unlock()
		v1.WriteError(w, r, v1.CodePairingExpired)
		return
	}
	grantID := rec.GrantID
	deviceToken := string(rec.TokenBytes)
	rec.wipe()
	delete(b.pairings, requestID)
	b.mu.Unlock()

	slog.Info("pairing claimed", "serverDeviceId", targetID, "requestId", requestID, "grantId", grantID, "clientIP", b.cfg.ClientIP(r))
	b.setCookie(w, r, v1.ClaimCookieName, "", -1)
	b.setCookie(w, r, v1.GrantCookiePrefix+targetID, deviceToken, v1.GrantMaxAgeSeconds)
	writeJSON(w, http.StatusOK, v1.ClaimPairingResponse{
		Status:         "claimed",
		ServerDeviceID: targetID,
		GrantID:        grantID,
	})
}

func (b *Broker) HandleDeviceAuthChallenge(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	if r.Method != http.MethodPost {
		w.WriteHeader(http.StatusMethodNotAllowed)
		return
	}
	if !b.cfg.OriginAllowed(r) {
		slog.Warn("device auth challenge rejected", "reason", v1.CodeOriginForbidden, "origin", r.Header.Get("Origin"), "clientIP", b.cfg.ClientIP(r))
		v1.WriteError(w, r, v1.CodeOriginForbidden)
		return
	}
	serverDeviceID, errCode, ok := v1.ResolveTargetDevice(r)
	if !ok {
		v1.WriteError(w, r, errCode)
		return
	}
	if !b.registry.HasInstance(serverDeviceID) {
		v1.WriteError(w, r, v1.CodeDeviceNotFound)
		return
	}
	tunnel := b.registry.Get(serverDeviceID)
	if tunnel == nil {
		v1.WriteError(w, r, v1.CodeDeviceOffline)
		return
	}

	rawMap, ok := readJSONObject(r, 16*1024)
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
	if !b.allowAuthAttempt(clientIP, b.nowFn()) {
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
	w.Header().Set("Cache-Control", "no-store")
	if r.Method != http.MethodPost {
		w.WriteHeader(http.StatusMethodNotAllowed)
		return
	}
	if !b.cfg.OriginAllowed(r) {
		slog.Warn("device auth exchange rejected", "reason", v1.CodeOriginForbidden, "origin", r.Header.Get("Origin"), "clientIP", b.cfg.ClientIP(r))
		v1.WriteError(w, r, v1.CodeOriginForbidden)
		return
	}
	serverDeviceID, errCode, ok := v1.ResolveTargetDevice(r)
	if !ok {
		v1.WriteError(w, r, errCode)
		return
	}
	if !b.registry.HasInstance(serverDeviceID) {
		v1.WriteError(w, r, v1.CodeDeviceNotFound)
		return
	}
	tunnel := b.registry.Get(serverDeviceID)
	if tunnel == nil {
		v1.WriteError(w, r, v1.CodeDeviceOffline)
		return
	}

	rawMap, ok := readJSONObject(r, 16*1024)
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
	if !b.allowAuthAttempt(clientIP, b.nowFn()) {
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

func (b *Broker) allowAuthAttempt(clientIP string, now time.Time) bool {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.pruneLocked(now)
	attempts := b.authAttempts[clientIP]
	if len(attempts) >= b.cfg.PairRateLimitPerMinute {
		return false
	}
	b.authAttempts[clientIP] = append(attempts, now)
	return true
}

func (b *Broker) writeDeviceAuthError(w http.ResponseWriter, r *http.Request, rawCode string, fallback v1.ErrorCode) {
	code := fallback
	switch v1.ErrorCode(strings.TrimSpace(rawCode)) {
	case v1.CodeDeviceNotTrusted:
		code = v1.CodeDeviceNotTrusted
	case v1.CodeInvalidDeviceSignature:
		code = v1.CodeInvalidDeviceSignature
	case v1.CodeAuthChallengeExpired:
		code = v1.CodeAuthChallengeExpired
	case v1.CodeInvalidDeviceAuth:
		code = v1.CodeInvalidDeviceAuth
	case v1.CodePairingRateLimited:
		v1.WriteError(w, r, v1.CodePairingRateLimited, [2]string{"Retry-After", "30"})
		return
	default:
		if candidate := v1.ErrorCode(strings.TrimSpace(rawCode)); candidate != "" {
			if _, ok := v1.LookupErrorSpec(candidate); ok {
				code = candidate
			}
		}
	}
	v1.WriteError(w, r, code)
}

func readJSONObject(r *http.Request, maxBytes int64) (map[string]any, bool) {
	bodyBytes, err := io.ReadAll(io.LimitReader(r.Body, maxBytes+1))
	if err != nil || int64(len(bodyBytes)) > maxBytes {
		return nil, false
	}
	if len(strings.TrimSpace(string(bodyBytes))) == 0 {
		return nil, false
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

func (b *Broker) findAuthorizedRecordLocked(requestID string, claimCookie *http.Cookie) *pairRecord {
	if requestID == "" || claimCookie == nil || claimCookie.Value == "" {
		return nil
	}
	rec, ok := b.pairings[requestID]
	if !ok {
		return nil
	}
	if subtle.ConstantTimeCompare([]byte(rec.ClaimSecret), []byte(claimCookie.Value)) != 1 {
		return nil
	}
	return rec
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

func generatePairingTokens() (reqID, confirmCode, claimSecret string, err error) {
	var rawID [16]byte
	if _, err := rand.Read(rawID[:]); err != nil {
		return "", "", "", err
	}
	n, err := rand.Int(rand.Reader, big.NewInt(1_000_000))
	if err != nil {
		return "", "", "", err
	}
	var rawClaim [32]byte
	if _, err := rand.Read(rawClaim[:]); err != nil {
		return "", "", "", err
	}
	return "pair_" + hex.EncodeToString(rawID[:]),
		fmt.Sprintf("%06d", n.Int64()),
		base64.RawURLEncoding.EncodeToString(rawClaim[:]),
		nil
}
