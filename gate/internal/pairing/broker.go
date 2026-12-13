package pairing

import (
	"context"
	"crypto/subtle"
	"log/slog"
	"net/http"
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

const maxGlobalPairings = 256

type Broker struct {
	cfg           *config.Config
	registry      *registry.Registry
	nowFn         func() time.Time
	checkAccessFn func(ctx context.Context, tunnel *registry.TunnelSession, token string) (v1.AccessResultPayload, error)

	mu                    sync.Mutex
	pairings              map[string]*pairRecord
	ipAttempts            map[string][]time.Time
	authChallengeAttempts map[string][]time.Time
	authExchangeAttempts  map[string][]time.Time

	stopCh   chan struct{}
	stopOnce sync.Once
}

func NewBroker(cfg *config.Config, reg *registry.Registry) *Broker {
	b := &Broker{
		cfg:                   cfg,
		registry:              reg,
		nowFn:                 time.Now,
		pairings:              make(map[string]*pairRecord),
		ipAttempts:            make(map[string][]time.Time),
		authChallengeAttempts: make(map[string][]time.Time),
		authExchangeAttempts:  make(map[string][]time.Time),
		stopCh:                make(chan struct{}),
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
		b.authChallengeAttempts = make(map[string][]time.Time)
		b.authExchangeAttempts = make(map[string][]time.Time)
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
	pruneAttemptMap(b.authChallengeAttempts, cutoff)
	pruneAttemptMap(b.authExchangeAttempts, cutoff)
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
		slog.Info("pairing decision received", "serverDeviceId", serverDeviceID, "requestId", decision.RequestID, "approved", false)
	}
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

func (b *Broker) allowAuthChallengeAttempt(clientIP string, now time.Time) bool {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.pruneLocked(now)
	return b.allowAttemptLocked(b.authChallengeAttempts, clientIP, now)
}

func (b *Broker) allowAuthExchangeAttempt(clientIP string, now time.Time) bool {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.pruneLocked(now)
	return b.allowAttemptLocked(b.authExchangeAttempts, clientIP, now)
}

func (b *Broker) allowAttemptLocked(attemptsMap map[string][]time.Time, clientIP string, now time.Time) bool {
	attempts := attemptsMap[clientIP]
	if len(attempts) >= b.cfg.PairRateLimitPerMinute {
		return false
	}
	attemptsMap[clientIP] = append(attempts, now)
	return true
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
