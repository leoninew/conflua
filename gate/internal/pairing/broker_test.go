package pairing_test

import (
	"bytes"
	"context"
	"encoding/json"
	"net/http"
	"net/http/cookiejar"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"github.com/coder/websocket"

	"conflua/gate/internal/config"
	"conflua/gate/internal/pairing"
	"conflua/gate/internal/registry"
	v1 "conflua/gate/protocol/v1"
)

func TestPairingRateLimitClaimSecurityAndExpiration(t *testing.T) {
	store, err := config.NewMemoryInstanceStore(map[string]string{
		"pc-pair-01": "sec_pair_1",
	})
	if err != nil {
		t.Fatalf("init store: %v", err)
	}
	cfg := config.Default()
	cfg.AllowInsecureHTTP = true
	cfg.HeartbeatInterval = 10 * time.Second
	cfg.HeartbeatTimeout = 2 * time.Second
	cfg.UpstreamTimeout = 2 * time.Second
	cfg.PairingTTL = 2 * time.Second
	cfg.ClaimMemoryTTL = 250 * time.Millisecond
	cfg.PairRateLimitPerMinute = 10
	cfg.PairMaxPendingPerInstance = 5
	if err := cfg.Validate(); err != nil {
		t.Fatalf("validate cfg: %v", err)
	}

	var broker *pairing.Broker
	reg := registry.NewRegistry(store, registry.RegistryConfig{
		HeartbeatInterval: cfg.HeartbeatInterval,
		HeartbeatTimeout:  cfg.HeartbeatTimeout,
	}, func(instanceID string, decision v1.PairDecisionPayload) {
		broker.HandlePairDecision(instanceID, decision)
	})
	defer reg.CloseAll()

	broker = pairing.NewBroker(&cfg, reg)
	defer broker.Close()

	mux := http.NewServeMux()
	mux.HandleFunc("/tunnel/v1", reg.HandleTunnel)
	mux.HandleFunc("/gate/access", broker.HandleAccess)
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

	// Offline check before PC connects.
	resp, err := http.Get(srv.URL + "/gate/access?instance=pc-pair-01")
	if err != nil {
		t.Fatalf("access get: %v", err)
	}
	var acc v1.AccessResponse
	_ = json.NewDecoder(resp.Body).Decode(&acc)
	resp.Body.Close()
	if acc.State != v1.AccessOffline {
		t.Fatalf("expected offline, got %+v", acc)
	}

	// Connect mock PC.
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	wsURL := "ws" + strings.TrimPrefix(srv.URL, "http") + "/tunnel/v1"
	pcConn, _, err := websocket.Dial(ctx, wsURL, nil)
	if err != nil {
		t.Fatalf("dial pc: %v", err)
	}
	defer pcConn.CloseNow()
	hello, _ := v1.EncodeJSONFrame(v1.FrameAuthHello, 0, v1.FlagFin, v1.AuthHelloPayload{
		InstanceID:     "pc-pair-01",
		InstanceSecret: "sec_pair_1",
	})
	_ = pcConn.Write(ctx, websocket.MessageBinary, hello)
	_, _, _ = pcConn.Read(ctx) // auth_ok

	// Browser A and Browser B have separate cookie jars.
	jarA, _ := cookiejar.New(nil)
	jarB, _ := cookiejar.New(nil)
	clientA := &http.Client{Jar: jarA}
	clientB := &http.Client{Jar: jarB}

	// Browser A starts pairing.
	req, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/pairing", bytes.NewBufferString(`{"deviceLabel":"Phone A"}`))
	req.Header.Set("Origin", srv.URL)
	req.Header.Set(v1.InstanceHeader, "pc-pair-01")
	pResp, err := clientA.Do(req)
	if err != nil {
		t.Fatalf("create pairing: %v", err)
	}
	if pResp.StatusCode != http.StatusOK {
		t.Fatalf("unexpected pairing status: %d", pResp.StatusCode)
	}
	var ticket v1.PairingTicket
	_ = json.NewDecoder(pResp.Body).Decode(&ticket)
	pResp.Body.Close()

	// PC reads pairRequest and approves it.
	_, rawPairReq, err := pcConn.Read(ctx)
	if err != nil {
		t.Fatalf("pc read pair request: %v", err)
	}
	pairFrame, _ := v1.DecodeFrame(rawPairReq)
	if pairFrame.Type != v1.FramePairRequest {
		t.Fatalf("expected pair_request, got %d", pairFrame.Type)
	}
	decision, _ := v1.EncodeJSONFrame(v1.FramePairDecision, 0, v1.FlagFin, v1.PairDecisionPayload{
		RequestID:   ticket.RequestID,
		Approved:    true,
		GrantID:     "grant-a1",
		DeviceToken: "tok_secret_a1",
	})
	_ = pcConn.Write(ctx, websocket.MessageBinary, decision)

	// Wait until Browser A sees approved.
	for range 20 {
		sReq, _ := http.NewRequest(http.MethodGet, srv.URL+"/gate/pairing/"+ticket.RequestID, nil)
		sReq.Header.Set(v1.InstanceHeader, "pc-pair-01")
		sResp, err := clientA.Do(sReq)
		if err != nil {
			t.Fatalf("poll pairing: %v", err)
		}
		var st v1.PairingTicket
		_ = json.NewDecoder(sResp.Body).Decode(&st)
		sResp.Body.Close()
		if st.Status == v1.PairingApproved {
			break
		}
		time.Sleep(15 * time.Millisecond)
	}

	// Browser B (missing conflua_claim) MUST fail to steal claim -> 410 pairing_expired.
	bClaimReq, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/pairing/"+ticket.RequestID+"/claim", nil)
	bClaimReq.Header.Set("Origin", srv.URL)
	bClaimReq.Header.Set(v1.InstanceHeader, "pc-pair-01")
	bClaimResp, err := clientB.Do(bClaimReq)
	if err != nil {
		t.Fatalf("browser B claim: %v", err)
	}
	bClaimResp.Body.Close()
	if bClaimResp.StatusCode != http.StatusGone {
		t.Fatalf("expected 410 when attacker without claim cookie tries claim, got %d", bClaimResp.StatusCode)
	}

	// Browser A claims successfully and gets grant cookie; second claim must return 410.
	aClaimReq, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/pairing/"+ticket.RequestID+"/claim", nil)
	aClaimReq.Header.Set("Origin", srv.URL)
	aClaimReq.Header.Set(v1.InstanceHeader, "pc-pair-01")
	aClaimResp, err := clientA.Do(aClaimReq)
	if err != nil {
		t.Fatalf("browser A claim: %v", err)
	}
	aClaimResp.Body.Close()
	if aClaimResp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200 on valid claim, got %d", aClaimResp.StatusCode)
	}

	secondClaimReq, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/pairing/"+ticket.RequestID+"/claim", nil)
	secondClaimReq.Header.Set("Origin", srv.URL)
	secondClaimReq.Header.Set(v1.InstanceHeader, "pc-pair-01")
	secondResp, _ := clientA.Do(secondClaimReq)
	secondResp.Body.Close()
	if secondResp.StatusCode != http.StatusGone {
		t.Fatalf("expected 410 on second one-time claim, got %d", secondResp.StatusCode)
	}

	// Pending limit (5 pending per instance) triggers 429 + Retry-After.
	for i := range 6 {
		pReq, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/pairing", bytes.NewBufferString(`{"deviceLabel":"Flood"}`))
		pReq.Header.Set("Origin", srv.URL)
		pReq.Header.Set(v1.InstanceHeader, "pc-pair-01")
		res, err := clientB.Do(pReq)
		if err != nil {
			t.Fatalf("pending flood req %d: %v", i, err)
		}
		res.Body.Close()
		if i < 5 && res.StatusCode != http.StatusOK {
			t.Fatalf("expected 200 for pending #%d, got %d", i, res.StatusCode)
		}
		if i == 5 {
			if res.StatusCode != http.StatusTooManyRequests {
				t.Fatalf("expected 429 on 6th pending pairing, got %d", res.StatusCode)
			}
			if res.Header.Get("Retry-After") == "" {
				t.Fatal("expected Retry-After header on 429")
			}
		}
	}
}
