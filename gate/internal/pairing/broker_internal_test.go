package pairing

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/coder/websocket"

	"conflua/gate/internal/config"
	"conflua/gate/internal/registry"
	v1 "conflua/gate/protocol/v1"
)

func TestHandleAccessWithWrappedErrInstanceOffline(t *testing.T) {
	store, err := config.NewMemoryInstanceStore(map[string]string{
		"pc-wrap-01": "sec_wrap_1",
	})
	if err != nil {
		t.Fatalf("init store: %v", err)
	}
	cfg := config.Default()
	cfg.AllowInsecureHTTP = true
	cfg.HeartbeatInterval = 10 * time.Second
	cfg.HeartbeatTimeout = 2 * time.Second
	cfg.UpstreamTimeout = 2 * time.Second

	reg := registry.NewRegistry(store, registry.RegistryConfig{
		HeartbeatInterval: cfg.HeartbeatInterval,
		HeartbeatTimeout:  cfg.HeartbeatTimeout,
	}, nil)
	defer reg.CloseAll()

	broker := NewBroker(&cfg, reg)
	defer broker.Close()

	mux := http.NewServeMux()
	mux.HandleFunc("/tunnel/v1", reg.HandleTunnel)
	mux.HandleFunc("/gate/access", broker.HandleAccess)
	srv := httptest.NewServer(mux)
	defer srv.Close()

	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	wsURL := "ws" + strings.TrimPrefix(srv.URL, "http") + "/tunnel/v1"
	pcConn, _, err := websocket.Dial(ctx, wsURL, nil)
	if err != nil {
		t.Fatalf("dial pc: %v", err)
	}
	defer pcConn.CloseNow()
	hello, _ := v1.EncodeJSONFrame(v1.FrameAuthHello, 0, v1.FlagFin, v1.AuthHelloPayload{
		ServerDeviceID: "pc-wrap-01",
		DeviceSecret:   "sec_wrap_1",
	})
	_ = pcConn.Write(ctx, websocket.MessageBinary, hello)
	_, _, _ = pcConn.Read(ctx) // auth_ok

	// 1. Wrapped ErrInstanceOffline must resolve to AccessOffline (200), not 504 upstream_timeout.
	broker.checkAccessFn = func(ctx context.Context, tunnel *registry.TunnelSession, token string) (v1.AccessResultPayload, error) {
		return v1.AccessResultPayload{}, fmt.Errorf("tunnel closed mid-check: %w", registry.ErrInstanceOffline)
	}
	req, _ := http.NewRequest(http.MethodGet, srv.URL+"/gate/access", nil)
	req.Header.Set(v1.DeviceHeader, "pc-wrap-01")
	req.AddCookie(&http.Cookie{Name: v1.GrantCookiePrefix + "pc-wrap-01", Value: "tok_abc"})
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatalf("access get: %v", err)
	}
	var acc v1.AccessResponse
	_ = json.NewDecoder(resp.Body).Decode(&acc)
	resp.Body.Close()
	if resp.StatusCode != http.StatusOK || acc.State != v1.AccessOffline {
		t.Fatalf("expected 200 offline for wrapped ErrInstanceOffline, got status=%d body=%+v", resp.StatusCode, acc)
	}

	// 2. Unrelated error still produces 504 upstream_timeout.
	broker.checkAccessFn = func(ctx context.Context, tunnel *registry.TunnelSession, token string) (v1.AccessResultPayload, error) {
		return v1.AccessResultPayload{}, errors.New("upstream stalled")
	}
	req2, _ := http.NewRequest(http.MethodGet, srv.URL+"/gate/access", nil)
	req2.Header.Set(v1.DeviceHeader, "pc-wrap-01")
	req2.AddCookie(&http.Cookie{Name: v1.GrantCookiePrefix + "pc-wrap-01", Value: "tok_abc"})
	resp2, err := http.DefaultClient.Do(req2)
	if err != nil {
		t.Fatalf("access get 2: %v", err)
	}
	var errBody v1.ErrorBody
	_ = json.NewDecoder(resp2.Body).Decode(&errBody)
	resp2.Body.Close()
	if resp2.StatusCode != http.StatusGatewayTimeout || errBody.Code != v1.CodeUpstreamTimeout {
		t.Fatalf("expected 504 upstream_timeout for non-offline error, got status=%d body=%+v", resp2.StatusCode, errBody)
	}
}

func TestGlobalPairingsCapAndRecoveryAfterExpiry(t *testing.T) {
	store, err := config.NewMemoryInstanceStore(map[string]string{
		"pc-cap-01": "sec_cap_1",
	})
	if err != nil {
		t.Fatalf("init store: %v", err)
	}
	cfg := config.Default()
	cfg.AllowInsecureHTTP = true
	cfg.HeartbeatInterval = 10 * time.Second
	cfg.HeartbeatTimeout = 2 * time.Second
	cfg.UpstreamTimeout = 2 * time.Second
	cfg.PairRateLimitPerMinute = 500
	cfg.PairMaxPendingPerInstance = 500

	reg := registry.NewRegistry(store, registry.RegistryConfig{
		HeartbeatInterval: cfg.HeartbeatInterval,
		HeartbeatTimeout:  cfg.HeartbeatTimeout,
	}, nil)
	defer reg.CloseAll()

	broker := NewBroker(&cfg, reg)
	defer broker.Close()

	var clockMu sync.Mutex
	now := time.Date(2026, 12, 13, 10, 0, 0, 0, time.UTC)
	broker.nowFn = func() time.Time {
		clockMu.Lock()
		defer clockMu.Unlock()
		return now
	}
	advance := func(d time.Duration) {
		clockMu.Lock()
		defer clockMu.Unlock()
		now = now.Add(d)
	}

	mux := http.NewServeMux()
	mux.HandleFunc("/tunnel/v1", reg.HandleTunnel)
	mux.HandleFunc("/gate/pairing", broker.HandleCreatePairing)
	srv := httptest.NewServer(mux)
	defer srv.Close()

	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	wsURL := "ws" + strings.TrimPrefix(srv.URL, "http") + "/tunnel/v1"
	pcConn, _, err := websocket.Dial(ctx, wsURL, nil)
	if err != nil {
		t.Fatalf("dial pc: %v", err)
	}
	defer pcConn.CloseNow()
	hello, _ := v1.EncodeJSONFrame(v1.FrameAuthHello, 0, v1.FlagFin, v1.AuthHelloPayload{
		ServerDeviceID: "pc-cap-01",
		DeviceSecret:   "sec_cap_1",
	})
	_ = pcConn.Write(ctx, websocket.MessageBinary, hello)
	_, _, _ = pcConn.Read(ctx) // auth_ok

	// Fill global pairings map to maxGlobalPairings (using other serverDeviceIDs so per-instance pending stays 0).
	broker.mu.Lock()
	for i := range maxGlobalPairings {
		id := fmt.Sprintf("pair_seed_%03d", i)
		broker.pairings[id] = &pairRecord{
			RequestID:      id,
			ServerDeviceID: fmt.Sprintf("pc-other-%03d", i),
			ConfirmCode:    "123456",
			ClaimSecret:    "secret",
			Status:         v1.PairingPending,
			ExpiresAt:      now.Add(1 * time.Minute),
		}
	}
	broker.mu.Unlock()

	// Next pairing creation must hit the global cap -> 429 pairing_rate_limited with Retry-After.
	req, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/pairing", bytes.NewBufferString(`{"deviceLabel":"Phone"}`))
	req.Header.Set("Origin", srv.URL)
	req.Header.Set(v1.DeviceHeader, "pc-cap-01")
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatalf("create pairing at cap: %v", err)
	}
	var errBody v1.ErrorBody
	_ = json.NewDecoder(resp.Body).Decode(&errBody)
	resp.Body.Close()
	if resp.StatusCode != http.StatusTooManyRequests || errBody.Code != v1.CodePairingRateLimited || resp.Header.Get("Retry-After") == "" {
		t.Fatalf("expected 429 pairing_rate_limited at global cap, got status=%d headers=%v body=%+v", resp.StatusCode, resp.Header, errBody)
	}

	// Once seeded pairings expire, pruneLocked frees capacity and creation succeeds.
	advance(2 * time.Minute)
	req2, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/pairing", bytes.NewBufferString(`{"deviceLabel":"Phone"}`))
	req2.Header.Set("Origin", srv.URL)
	req2.Header.Set(v1.DeviceHeader, "pc-cap-01")
	resp2, err := http.DefaultClient.Do(req2)
	if err != nil {
		t.Fatalf("create pairing after expiry: %v", err)
	}
	resp2.Body.Close()
	if resp2.StatusCode != http.StatusOK {
		t.Fatalf("expected 200 after expired pairings pruned, got %d", resp2.StatusCode)
	}
}

func TestSeparateChallengeAndExchangeRateLimitBuckets(t *testing.T) {
	store, err := config.NewMemoryInstanceStore(map[string]string{"pc-rl-01": "sec_1"})
	if err != nil {
		t.Fatalf("init store: %v", err)
	}
	cfg := config.Default()
	cfg.PairRateLimitPerMinute = 3
	reg := registry.NewRegistry(store, registry.RegistryConfig{}, nil)
	defer reg.CloseAll()

	broker := NewBroker(&cfg, reg)
	defer broker.Close()

	base := time.Date(2026, 12, 13, 11, 0, 0, 0, time.UTC)

	// Exhaust challenge bucket for 192.0.2.10.
	for i := range 3 {
		if !broker.allowAuthChallengeAttempt("192.0.2.10", base.Add(time.Duration(i)*time.Second)) {
			t.Fatalf("expected challenge attempt %d to succeed", i+1)
		}
	}
	if broker.allowAuthChallengeAttempt("192.0.2.10", base.Add(5*time.Second)) {
		t.Fatal("expected 4th challenge attempt to be rate limited")
	}

	// Exchange bucket for the same IP must remain completely unaffected.
	for i := range 3 {
		if !broker.allowAuthExchangeAttempt("192.0.2.10", base.Add(time.Duration(i+10)*time.Second)) {
			t.Fatalf("expected exchange attempt %d to succeed independently", i+1)
		}
	}
	if broker.allowAuthExchangeAttempt("192.0.2.10", base.Add(15*time.Second)) {
		t.Fatal("expected 4th exchange attempt to be rate limited")
	}

	// After 1 minute past the challenge attempts, challenge recovers while exchange is still within window.
	if !broker.allowAuthChallengeAttempt("192.0.2.10", base.Add(65*time.Second)) {
		t.Fatal("expected challenge bucket to recover after 1 minute")
	}
	if broker.allowAuthExchangeAttempt("192.0.2.10", base.Add(65*time.Second)) {
		t.Fatal("expected exchange bucket to still be rate limited until 1 minute after exchange attempts")
	}
}
