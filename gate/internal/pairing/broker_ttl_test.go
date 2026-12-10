package pairing

import (
	"bytes"
	"context"
	"encoding/json"
	"net/http"
	"net/http/cookiejar"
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

func TestBrokerClampsPairingTTLToThreeMinutesAndEnforcesExpiry(t *testing.T) {
	store, err := config.NewMemoryInstanceStore(map[string]string{
		"pc-ttl-01": "sec_ttl_1",
	})
	if err != nil {
		t.Fatalf("init store: %v", err)
	}

	// Simulate bypassing cfg.Validate() with an oversized PairingTTL.
	cfg := config.Default()
	cfg.AllowInsecureHTTP = true
	cfg.HeartbeatInterval = 10 * time.Second
	cfg.HeartbeatTimeout = 2 * time.Second
	cfg.UpstreamTimeout = 2 * time.Second
	cfg.PairingTTL = 10 * time.Minute
	cfg.ClaimMemoryTTL = 60 * time.Second

	var broker *Broker
	reg := registry.NewRegistry(store, registry.RegistryConfig{
		HeartbeatInterval: cfg.HeartbeatInterval,
		HeartbeatTimeout:  cfg.HeartbeatTimeout,
	}, func(instanceID string, decision v1.PairDecisionPayload) {
		broker.HandlePairDecision(instanceID, decision)
	})
	defer reg.CloseAll()

	broker = NewBroker(&cfg, reg)
	defer broker.Close()

	var clockMu sync.Mutex
	now := time.Date(2026, 12, 10, 8, 0, 0, 0, time.UTC)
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
	mux.HandleFunc("/gate/pairing/", func(w http.ResponseWriter, r *http.Request) {
		rest := strings.TrimPrefix(r.URL.Path, "/gate/pairing/")
		if strings.HasSuffix(rest, "/claim") {
			broker.HandleClaimPairing(w, r, strings.TrimSuffix(rest, "/claim"))
			return
		}
		broker.HandlePairingStatus(w, r, rest)
	})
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
		InstanceID:     "pc-ttl-01",
		InstanceSecret: "sec_ttl_1",
	})
	_ = pcConn.Write(ctx, websocket.MessageBinary, hello)
	_, _, _ = pcConn.Read(ctx) // auth_ok

	jar, _ := cookiejar.New(nil)
	client := &http.Client{Jar: jar}

	// 1. Create pairing: ExpiresAt and conflua_claim Max-Age must be clamped to 180s.
	req, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/pairing", bytes.NewBufferString(`{"deviceLabel":"Phone"}`))
	req.Header.Set("Origin", srv.URL)
	req.Header.Set(v1.InstanceHeader, "pc-ttl-01")
	resp, err := client.Do(req)
	if err != nil {
		t.Fatalf("create pairing: %v", err)
	}
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200, got %d", resp.StatusCode)
	}
	var claimCookie *http.Cookie
	for _, c := range resp.Cookies() {
		if c.Name == v1.ClaimCookieName {
			claimCookie = c
		}
	}
	if claimCookie == nil || claimCookie.MaxAge != 180 {
		t.Fatalf("expected %s cookie MaxAge=180, got %+v", v1.ClaimCookieName, claimCookie)
	}
	var ticket v1.PairingTicket
	if err := json.NewDecoder(resp.Body).Decode(&ticket); err != nil {
		resp.Body.Close()
		t.Fatalf("decode ticket: %v", err)
	}
	resp.Body.Close()

	wantExpires := broker.nowFn().Add(3 * time.Minute).UTC().Format(time.RFC3339)
	if ticket.ExpiresAt != wantExpires {
		t.Fatalf("expected clamped expiresAt=%s, got %s", wantExpires, ticket.ExpiresAt)
	}

	// Verify PC received clamped expiresAt in FramePairRequest.
	_, rawPairReq, err := pcConn.Read(ctx)
	if err != nil {
		t.Fatalf("read pair request: %v", err)
	}
	pairFrame, _ := v1.DecodeFrame(rawPairReq)
	pairPayload, _ := v1.DecodeJSONPayload[v1.PairRequestPayload](pairFrame)
	if pairPayload.ExpiresAt != wantExpires {
		t.Fatalf("expected upstream expiresAt=%s, got %s", wantExpires, pairPayload.ExpiresAt)
	}

	// 2. Advance exactly 3 minutes: record is expired; cannot be approved, polled, or claimed.
	advance(3 * time.Minute)
	broker.HandlePairDecision("pc-ttl-01", v1.PairDecisionPayload{
		RequestID:   ticket.RequestID,
		Approved:    true,
		GrantID:     "grant-late",
		DeviceToken: "tok_late",
	})

	statusReq, _ := http.NewRequest(http.MethodGet, srv.URL+"/gate/pairing/"+ticket.RequestID, nil)
	statusReq.Header.Set(v1.InstanceHeader, "pc-ttl-01")
	statusResp, err := client.Do(statusReq)
	if err != nil {
		t.Fatalf("poll expired pairing: %v", err)
	}
	statusResp.Body.Close()
	if statusResp.StatusCode != http.StatusGone {
		t.Fatalf("expected 410 for expired pairing status, got %d", statusResp.StatusCode)
	}

	claimReq, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/pairing/"+ticket.RequestID+"/claim", nil)
	claimReq.Header.Set("Origin", srv.URL)
	claimReq.Header.Set(v1.InstanceHeader, "pc-ttl-01")
	claimResp, err := client.Do(claimReq)
	if err != nil {
		t.Fatalf("claim expired pairing: %v", err)
	}
	claimResp.Body.Close()
	if claimResp.StatusCode != http.StatusGone {
		t.Fatalf("expected 410 for expired pairing claim, got %d", claimResp.StatusCode)
	}

	// 3. Even if approved right before the 3-minute mark, ClaimMemoryTTL cannot extend past ExpiresAt.
	req2, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/pairing", bytes.NewBufferString(`{"deviceLabel":"Phone 2"}`))
	req2.Header.Set("Origin", srv.URL)
	req2.Header.Set(v1.InstanceHeader, "pc-ttl-01")
	resp2, err := client.Do(req2)
	if err != nil {
		t.Fatalf("create pairing 2: %v", err)
	}
	var ticket2 v1.PairingTicket
	if err := json.NewDecoder(resp2.Body).Decode(&ticket2); err != nil {
		resp2.Body.Close()
		t.Fatalf("decode ticket 2: %v", err)
	}
	resp2.Body.Close()
	_, _, _ = pcConn.Read(ctx) // drain FramePairRequest

	advance(160 * time.Second)
	broker.HandlePairDecision("pc-ttl-01", v1.PairDecisionPayload{
		RequestID:   ticket2.RequestID,
		Approved:    true,
		GrantID:     "grant-near-expiry",
		DeviceToken: "tok_near_expiry",
	})
	advance(20 * time.Second) // total 180s from creation, only 20s after approval (< ClaimMemoryTTL=60s)
	claim2Req, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/pairing/"+ticket2.RequestID+"/claim", nil)
	claim2Req.Header.Set("Origin", srv.URL)
	claim2Req.Header.Set(v1.InstanceHeader, "pc-ttl-01")
	claim2Resp, err := client.Do(claim2Req)
	if err != nil {
		t.Fatalf("claim pairing 2 after 3m: %v", err)
	}
	claim2Resp.Body.Close()
	if claim2Resp.StatusCode != http.StatusGone {
		t.Fatalf("expected 410 once 3m pairing window elapsed, got %d", claim2Resp.StatusCode)
	}
}
