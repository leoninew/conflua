package pairing

import (
	"context"
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"errors"
	"fmt"
	"log/slog"
	"math/big"
	"net/http"
	"strings"
	"time"

	"conflua/gate/internal/registry"
	v1 "conflua/gate/protocol/v1"
)

func (b *Broker) HandleAccess(w http.ResponseWriter, r *http.Request) {
	serverDeviceID, tunnel, ok := b.resolveTarget(w, r, http.MethodGet, false, false, "")
	if !ok {
		return
	}

	cookieName := v1.GrantCookiePrefix + serverDeviceID
	var token string
	if c, err := r.Cookie(cookieName); err == nil {
		token = c.Value
	}

	var state v1.AccessState
	switch {
	case tunnel == nil:
		state = v1.AccessOffline
	case token == "":
		state = v1.AccessUnpaired
	default:
		ctx, cancel := context.WithTimeout(r.Context(), b.cfg.UpstreamTimeout)
		var (
			res v1.AccessResultPayload
			err error
		)
		if b.checkAccessFn != nil {
			res, err = b.checkAccessFn(ctx, tunnel, token)
		} else {
			res, err = tunnel.CheckAccess(ctx, token)
		}
		cancel()
		if err != nil {
			if errors.Is(err, registry.ErrInstanceOffline) {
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
	serverDeviceID, tunnel, ok := b.resolveOnlineTarget(w, r, "pairing rejected")
	if !ok {
		return
	}

	rawMap, ok := readJSONObject(r, 16*1024, true)
	if !ok {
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
	if rawMap != nil {
		if rawLabel, exists := rawMap["deviceLabel"]; exists && rawLabel != nil {
			strLabel, ok := rawLabel.(string)
			if !ok {
				v1.WriteError(w, r, v1.CodeInvalidDeviceRouting)
				return
			}
			trimmed := strings.TrimSpace(strLabel)
			if trimmed != "" {
				if len(trimmed) > 128 {
					if runes := []rune(trimmed); len(runes) > 128 {
						trimmed = string(runes[:128])
					}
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
	if len(attempts) >= b.cfg.PairRateLimitPerMinute ||
		pendingCount >= b.cfg.PairMaxPendingPerInstance ||
		len(b.pairings) >= maxGlobalPairings {
		b.mu.Unlock()
		slog.Warn("pairing rate limited", "serverDeviceId", serverDeviceID, "clientIP", clientIP, "ipAttempts", len(attempts), "pendingCount", pendingCount, "totalPairings", len(b.pairings))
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

func (b *Broker) HandlePairingStatus(w http.ResponseWriter, r *http.Request, requestID string) {
	targetID, tunnel, ok := b.resolveTarget(w, r, http.MethodGet, false, false, "")
	if !ok {
		return
	}
	online := tunnel != nil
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
	if targetID != rec.ServerDeviceID {
		b.mu.Unlock()
		v1.WriteError(w, r, v1.CodeInvalidDeviceRouting)
		return
	}
	ticket := rec.toTicket(now, online)
	b.mu.Unlock()

	writeJSON(w, http.StatusOK, ticket)
}

func (b *Broker) HandleClaimPairing(w http.ResponseWriter, r *http.Request, requestID string) {
	targetID, tunnel, ok := b.resolveTarget(w, r, http.MethodPost, true, false, "pairing rejected")
	if !ok {
		return
	}
	online := tunnel != nil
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
	if targetID != rec.ServerDeviceID {
		b.mu.Unlock()
		v1.WriteError(w, r, v1.CodeInvalidDeviceRouting)
		return
	}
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
