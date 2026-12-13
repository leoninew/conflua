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
	"unicode/utf8"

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
	}, func(serverDeviceID string, decision v1.PairDecisionPayload) {
		broker.HandlePairDecision(serverDeviceID, decision)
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
	resp, err := http.Get(srv.URL + "/gate/access?device=pc-pair-01")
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
		ServerDeviceID: "pc-pair-01",
		DeviceSecret:   "sec_pair_1",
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
	req.Header.Set(v1.DeviceHeader, "pc-pair-01")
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
		sReq.Header.Set(v1.DeviceHeader, "pc-pair-01")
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
	bClaimReq.Header.Set(v1.DeviceHeader, "pc-pair-01")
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
	aClaimReq.Header.Set(v1.DeviceHeader, "pc-pair-01")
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
	secondClaimReq.Header.Set(v1.DeviceHeader, "pc-pair-01")
	secondResp, _ := clientA.Do(secondClaimReq)
	secondResp.Body.Close()
	if secondResp.StatusCode != http.StatusGone {
		t.Fatalf("expected 410 on second one-time claim, got %d", secondResp.StatusCode)
	}

	// Pending limit (5 pending per instance) triggers 429 + Retry-After.
	for i := range 6 {
		pReq, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/pairing", bytes.NewBufferString(`{"deviceLabel":"Flood"}`))
		pReq.Header.Set("Origin", srv.URL)
		pReq.Header.Set(v1.DeviceHeader, "pc-pair-01")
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

func TestCreatePairingDeviceIdentityPassthroughAndValidation(t *testing.T) {
	store, err := config.NewMemoryInstanceStore(map[string]string{
		"pc-dev-01": "sec_dev_1",
	})
	if err != nil {
		t.Fatalf("init store: %v", err)
	}
	cfg := config.Default()
	cfg.AllowInsecureHTTP = true
	cfg.HeartbeatInterval = 10 * time.Second
	cfg.HeartbeatTimeout = 2 * time.Second
	cfg.UpstreamTimeout = 2 * time.Second
	cfg.PairRateLimitPerMinute = 20
	cfg.PairMaxPendingPerInstance = 20
	if err := cfg.Validate(); err != nil {
		t.Fatalf("validate cfg: %v", err)
	}

	var broker *pairing.Broker
	reg := registry.NewRegistry(store, registry.RegistryConfig{
		HeartbeatInterval: cfg.HeartbeatInterval,
		HeartbeatTimeout:  cfg.HeartbeatTimeout,
	}, func(serverDeviceID string, decision v1.PairDecisionPayload) {
		broker.HandlePairDecision(serverDeviceID, decision)
	})
	defer reg.CloseAll()

	broker = pairing.NewBroker(&cfg, reg)
	defer broker.Close()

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
		ServerDeviceID: "pc-dev-01",
		DeviceSecret:   "sec_dev_1",
	})
	_ = pcConn.Write(ctx, websocket.MessageBinary, hello)
	_, _, _ = pcConn.Read(ctx) // auth_ok

	// 1. Legacy client without device identity fields works and omits optional fields on wire.
	legacyReq, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/pairing", bytes.NewBufferString(`{"deviceLabel":"Legacy Browser"}`))
	legacyReq.Header.Set("Origin", srv.URL)
	legacyReq.Header.Set(v1.DeviceHeader, "pc-dev-01")
	legacyResp, err := http.DefaultClient.Do(legacyReq)
	if err != nil {
		t.Fatalf("legacy pairing: %v", err)
	}
	legacyResp.Body.Close()
	if legacyResp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200 for legacy pairing, got %d", legacyResp.StatusCode)
	}
	_, rawLegacy, err := pcConn.Read(ctx)
	if err != nil {
		t.Fatalf("read legacy frame: %v", err)
	}
	legacyFrame, _ := v1.DecodeFrame(rawLegacy)
	var legacyFields map[string]any
	_ = json.Unmarshal(legacyFrame.Payload, &legacyFields)
	for _, key := range []string{"clientDeviceId", "clientKeyAlgorithm", "clientPublicKey", "clientProof", "clientProofIssuedAt"} {
		if _, exists := legacyFields[key]; exists {
			t.Fatalf("expected legacy pair request to omit %q, got %v", key, legacyFields)
		}
	}

	// 2. Client with all 5 optional device identity fields forwards them verbatim.
	withIDBody := `{
		"deviceLabel": "Android App",
		"clientDeviceId": "and-9f8e7d6c5b4a3210",
		"clientKeyAlgorithm": "ecdsa-p256",
		"clientPublicKey": "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEtestpub",
		"clientProof": "MEUCIQDtestproof",
		"clientProofIssuedAt": "2026-12-12T11:45:00Z"
	}`
	idReq, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/pairing", bytes.NewBufferString(withIDBody))
	idReq.Header.Set("Origin", srv.URL)
	idReq.Header.Set(v1.DeviceHeader, "pc-dev-01")
	idResp, err := http.DefaultClient.Do(idReq)
	if err != nil {
		t.Fatalf("device identity pairing: %v", err)
	}
	idResp.Body.Close()
	if idResp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200 for device identity pairing, got %d", idResp.StatusCode)
	}
	_, rawWithID, err := pcConn.Read(ctx)
	if err != nil {
		t.Fatalf("read device identity frame: %v", err)
	}
	idFrame, _ := v1.DecodeFrame(rawWithID)
	payload, err := v1.DecodeJSONPayload[v1.PairRequestPayload](idFrame)
	if err != nil {
		t.Fatalf("decode pair request: %v", err)
	}
	if payload.ClientDeviceID != "and-9f8e7d6c5b4a3210" ||
		payload.ClientKeyAlgorithm != "ecdsa-p256" ||
		payload.ClientPublicKey != "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEtestpub" ||
		payload.ClientProof != "MEUCIQDtestproof" ||
		payload.ClientProofIssuedAt != "2026-12-12T11:45:00Z" {
		t.Fatalf("unexpected forwarded device identity fields: %+v", payload)
	}

	// 3. Invalid types or malformed clientDeviceId return 400 invalid_device_auth.
	badPayloads := []string{
		`{"deviceLabel":"App","clientDeviceId":123}`,
		`{"deviceLabel":"App","clientDeviceId":"ab"}`,
		`{"deviceLabel":"App","clientKeyAlgorithm":["ecdsa-p256"]}`,
		`{"deviceLabel":"App","clientPublicKey":true}`,
		`{"deviceLabel":"App","clientProof":{"raw":"x"}}`,
		`{"deviceLabel":"App","clientProofIssuedAt":1700000000}`,
	}
	for _, body := range badPayloads {
		badReq, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/pairing", bytes.NewBufferString(body))
		badReq.Header.Set("Origin", srv.URL)
		badReq.Header.Set(v1.DeviceHeader, "pc-dev-01")
		badResp, err := http.DefaultClient.Do(badReq)
		if err != nil {
			t.Fatalf("bad pairing req %s: %v", body, err)
		}
		var errBody v1.ErrorBody
		_ = json.NewDecoder(badResp.Body).Decode(&errBody)
		badResp.Body.Close()
		if badResp.StatusCode != http.StatusBadRequest || errBody.Code != v1.CodeInvalidDeviceAuth {
			t.Fatalf("for %s expected 400 invalid_device_auth, got %d %+v", body, badResp.StatusCode, errBody)
		}
	}
}

func TestDeviceAuthChallengeAndExchangeHandlers(t *testing.T) {
	store, err := config.NewMemoryInstanceStore(map[string]string{
		"pc-auth-01": "sec_auth_1",
	})
	if err != nil {
		t.Fatalf("init store: %v", err)
	}
	cfg := config.Default()
	cfg.AllowInsecureHTTP = true
	cfg.HeartbeatInterval = 10 * time.Second
	cfg.HeartbeatTimeout = 2 * time.Second
	cfg.UpstreamTimeout = 150 * time.Millisecond
	cfg.PairRateLimitPerMinute = 8
	if err := cfg.Validate(); err != nil {
		t.Fatalf("validate cfg: %v", err)
	}

	reg := registry.NewRegistry(store, registry.RegistryConfig{
		HeartbeatInterval: cfg.HeartbeatInterval,
		HeartbeatTimeout:  cfg.HeartbeatTimeout,
	}, nil)
	defer reg.CloseAll()

	broker := pairing.NewBroker(&cfg, reg)
	defer broker.Close()

	mux := http.NewServeMux()
	mux.HandleFunc("/tunnel/v1", reg.HandleTunnel)
	mux.HandleFunc("/gate/auth/challenge", broker.HandleDeviceAuthChallenge)
	mux.HandleFunc("/gate/auth/exchange", broker.HandleDeviceAuthExchange)
	srv := httptest.NewServer(mux)
	defer srv.Close()

	postJSON := func(path, origin, instance, body string) (*http.Response, []byte) {
		t.Helper()
		req, _ := http.NewRequest(http.MethodPost, srv.URL+path, bytes.NewBufferString(body))
		if origin != "" {
			req.Header.Set("Origin", origin)
		}
		if instance != "" {
			req.Header.Set(v1.DeviceHeader, instance)
		}
		resp, err := http.DefaultClient.Do(req)
		if err != nil {
			t.Fatalf("POST %s: %v", path, err)
		}
		defer resp.Body.Close()
		var buf bytes.Buffer
		_, _ = buf.ReadFrom(resp.Body)
		return resp, buf.Bytes()
	}

	// Origin / instance / offline checks before PC connects.
	resp, raw := postJSON("/gate/auth/challenge", "https://evil.example", "pc-auth-01", `{"clientDeviceId":"and-12345678"}`)
	if resp.StatusCode != http.StatusForbidden {
		t.Fatalf("expected 403 origin_forbidden, got %d %s", resp.StatusCode, string(raw))
	}
	resp, raw = postJSON("/gate/auth/challenge", srv.URL, "unknown-pc", `{"clientDeviceId":"and-12345678"}`)
	if resp.StatusCode != http.StatusNotFound {
		t.Fatalf("expected 404 device_not_found, got %d %s", resp.StatusCode, string(raw))
	}
	resp, raw = postJSON("/gate/auth/challenge", srv.URL, "pc-auth-01", `{"clientDeviceId":"and-12345678"}`)
	if resp.StatusCode != http.StatusServiceUnavailable {
		t.Fatalf("expected 503 device_offline, got %d %s", resp.StatusCode, string(raw))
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
		ServerDeviceID: "pc-auth-01",
		DeviceSecret:   "sec_auth_1",
	})
	_ = pcConn.Write(ctx, websocket.MessageBinary, hello)
	_, _, _ = pcConn.Read(ctx) // auth_ok

	go func() {
		for {
			_, rawMsg, err := pcConn.Read(ctx)
			if err != nil {
				return
			}
			f, err := v1.DecodeFrame(rawMsg)
			if err != nil {
				continue
			}
			switch f.Type {
			case v1.FrameDeviceAuthChallenge:
				req, _ := v1.DecodeJSONPayload[v1.DeviceAuthChallengePayload](f)
				if req.AccessMode != "gate" {
					t.Errorf("expected accessMode=gate, got %q", req.AccessMode)
				}
				switch req.ClientDeviceID {
				case "and-trusted01":
					out, _ := v1.EncodeJSONFrame(v1.FrameDeviceAuthChallengeResult, 0, v1.FlagFin, v1.DeviceAuthChallengeResultPayload{
						RequestID:      req.RequestID,
						OK:             true,
						ChallengeID:    "chl_abc123",
						Nonce:          "nonce_xyz789",
						ServerDeviceID: "pc-auth-01",
						ExpiresAt:      "2026-12-12T12:00:30Z",
					})
					_ = pcConn.Write(ctx, websocket.MessageBinary, out)
				case "and-untrusted":
					out, _ := v1.EncodeJSONFrame(v1.FrameDeviceAuthChallengeResult, 0, v1.FlagFin, v1.DeviceAuthChallengeResultPayload{
						RequestID: req.RequestID,
						OK:        false,
						ErrorCode: string(v1.CodeDeviceNotTrusted),
					})
					_ = pcConn.Write(ctx, websocket.MessageBinary, out)
				case "and-timeout01":
					// Intentionally drop response to trigger 504 upstream_timeout.
				}
			case v1.FrameDeviceAuthExchange:
				req, _ := v1.DecodeJSONPayload[v1.DeviceAuthExchangePayload](f)
				if req.AccessMode != "gate" {
					t.Errorf("expected accessMode=gate, got %q", req.AccessMode)
				}
				switch req.Signature {
				case "sig-valid":
					out, _ := v1.EncodeJSONFrame(v1.FrameDeviceAuthExchangeResult, 0, v1.FlagFin, v1.DeviceAuthExchangeResultPayload{
						RequestID:      req.RequestID,
						OK:             true,
						GrantID:        "grant-silent-01",
						DeviceToken:    "tok_silent_secret_01",
						ServerDeviceID: "pc-auth-01",
					})
					_ = pcConn.Write(ctx, websocket.MessageBinary, out)
				case "sig-expired":
					out, _ := v1.EncodeJSONFrame(v1.FrameDeviceAuthExchangeResult, 0, v1.FlagFin, v1.DeviceAuthExchangeResultPayload{
						RequestID: req.RequestID,
						OK:        false,
						ErrorCode: string(v1.CodeAuthChallengeExpired),
					})
					_ = pcConn.Write(ctx, websocket.MessageBinary, out)
				case "sig-bad":
					out, _ := v1.EncodeJSONFrame(v1.FrameDeviceAuthExchangeResult, 0, v1.FlagFin, v1.DeviceAuthExchangeResultPayload{
						RequestID: req.RequestID,
						OK:        false,
						ErrorCode: string(v1.CodeInvalidDeviceSignature),
					})
					_ = pcConn.Write(ctx, websocket.MessageBinary, out)
				}
			}
		}
	}()

	// Invalid bodies return 400 invalid_device_auth without consuming rate limit.
	resp, raw = postJSON("/gate/auth/challenge", srv.URL, "pc-auth-01", `{"clientDeviceId":"x"}`)
	if resp.StatusCode != http.StatusBadRequest || !strings.Contains(string(raw), string(v1.CodeInvalidDeviceAuth)) {
		t.Fatalf("expected 400 invalid_device_auth, got %d %s", resp.StatusCode, string(raw))
	}
	resp, raw = postJSON("/gate/auth/exchange", srv.URL, "pc-auth-01", `{"challengeId":"chl_1","clientDeviceId":"and-trusted01"}`)
	if resp.StatusCode != http.StatusBadRequest || !strings.Contains(string(raw), string(v1.CodeInvalidDeviceAuth)) {
		t.Fatalf("expected 400 invalid_device_auth on missing signature, got %d %s", resp.StatusCode, string(raw))
	}

	// 1. Challenge success.
	resp, raw = postJSON("/gate/auth/challenge", srv.URL, "pc-auth-01", `{"clientDeviceId":"and-trusted01"}`)
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200 challenge, got %d %s", resp.StatusCode, string(raw))
	}
	var chalResp v1.DeviceAuthChallengeResponse
	_ = json.Unmarshal(raw, &chalResp)
	if chalResp.ChallengeID != "chl_abc123" || chalResp.Nonce != "nonce_xyz789" || chalResp.ServerDeviceID != "pc-auth-01" {
		t.Fatalf("unexpected challenge response: %+v", chalResp)
	}

	// 2. Exchange success writes HttpOnly grant cookie and returns 200 authorized.
	resp, raw = postJSON("/gate/auth/exchange", srv.URL, "pc-auth-01", `{"challengeId":"chl_abc123","clientDeviceId":"and-trusted01","signature":"sig-valid"}`)
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200 exchange, got %d %s", resp.StatusCode, string(raw))
	}
	var exchResp v1.DeviceAuthExchangeResponse
	_ = json.Unmarshal(raw, &exchResp)
	if exchResp.Status != "authorized" || exchResp.ServerDeviceID != "pc-auth-01" || exchResp.GrantID != "grant-silent-01" {
		t.Fatalf("unexpected exchange response: %+v", exchResp)
	}
	var grantCookie *http.Cookie
	for _, c := range resp.Cookies() {
		if c.Name == v1.GrantCookiePrefix+"pc-auth-01" {
			grantCookie = c
		}
	}
	if grantCookie == nil || grantCookie.Value != "tok_silent_secret_01" || !grantCookie.HttpOnly || grantCookie.MaxAge != v1.GrantMaxAgeSeconds || grantCookie.SameSite != http.SameSiteLaxMode {
		t.Fatalf("unexpected grant cookie: %+v", grantCookie)
	}

	// 3. PC error code mappings: 401 device_not_trusted, 401 invalid_device_signature, 410 auth_challenge_expired, 504 upstream_timeout.
	resp, raw = postJSON("/gate/auth/challenge", srv.URL, "pc-auth-01", `{"clientDeviceId":"and-untrusted"}`)
	if resp.StatusCode != http.StatusUnauthorized || !strings.Contains(string(raw), string(v1.CodeDeviceNotTrusted)) {
		t.Fatalf("expected 401 device_not_trusted, got %d %s", resp.StatusCode, string(raw))
	}
	resp, raw = postJSON("/gate/auth/exchange", srv.URL, "pc-auth-01", `{"challengeId":"chl_abc123","clientDeviceId":"and-trusted01","signature":"sig-bad"}`)
	if resp.StatusCode != http.StatusUnauthorized || !strings.Contains(string(raw), string(v1.CodeInvalidDeviceSignature)) {
		t.Fatalf("expected 401 invalid_device_signature, got %d %s", resp.StatusCode, string(raw))
	}
	resp, raw = postJSON("/gate/auth/exchange", srv.URL, "pc-auth-01", `{"challengeId":"chl_abc123","clientDeviceId":"and-trusted01","signature":"sig-expired"}`)
	if resp.StatusCode != http.StatusGone || !strings.Contains(string(raw), string(v1.CodeAuthChallengeExpired)) {
		t.Fatalf("expected 410 auth_challenge_expired, got %d %s", resp.StatusCode, string(raw))
	}
	resp, raw = postJSON("/gate/auth/challenge", srv.URL, "pc-auth-01", `{"clientDeviceId":"and-timeout01"}`)
	if resp.StatusCode != http.StatusGatewayTimeout || !strings.Contains(string(raw), string(v1.CodeUpstreamTimeout)) {
		t.Fatalf("expected 504 upstream_timeout, got %d %s", resp.StatusCode, string(raw))
	}

	// 4. Challenge and exchange rate-limit buckets are tracked independently (limit = 8 each).
	// Above we made 3 challenge attempts and 3 exchange attempts; 5 more challenges must succeed, 9th hits 429.
	for range 5 {
		r, _ := postJSON("/gate/auth/challenge", srv.URL, "pc-auth-01", `{"clientDeviceId":"and-trusted01"}`)
		if r.StatusCode != http.StatusOK {
			t.Fatalf("expected 200 before challenge rate limit, got %d", r.StatusCode)
		}
	}
	resp, raw = postJSON("/gate/auth/challenge", srv.URL, "pc-auth-01", `{"clientDeviceId":"and-trusted01"}`)
	if resp.StatusCode != http.StatusTooManyRequests || resp.Header.Get("Retry-After") == "" {
		t.Fatalf("expected 429 with Retry-After on 9th challenge, got %d headers=%v body=%s", resp.StatusCode, resp.Header, string(raw))
	}

	// Exhausting challenge bucket must not block exchange bucket (3 used above -> 5 more succeed, 9th hits 429).
	for range 5 {
		r, body := postJSON("/gate/auth/exchange", srv.URL, "pc-auth-01", `{"challengeId":"chl_abc123","clientDeviceId":"and-trusted01","signature":"sig-valid"}`)
		if r.StatusCode != http.StatusOK {
			t.Fatalf("expected 200 before exchange rate limit, got %d %s", r.StatusCode, string(body))
		}
	}
	resp, raw = postJSON("/gate/auth/exchange", srv.URL, "pc-auth-01", `{"challengeId":"chl_abc123","clientDeviceId":"and-trusted01","signature":"sig-valid"}`)
	if resp.StatusCode != http.StatusTooManyRequests || resp.Header.Get("Retry-After") == "" {
		t.Fatalf("expected 429 with Retry-After on 9th exchange, got %d headers=%v body=%s", resp.StatusCode, resp.Header, string(raw))
	}
}

func TestCreatePairingTruncatesMultibyteUTF8DeviceLabelByRunes(t *testing.T) {
	store, err := config.NewMemoryInstanceStore(map[string]string{
		"pc-utf8-01": "sec_utf8_1",
	})
	if err != nil {
		t.Fatalf("init store: %v", err)
	}
	cfg := config.Default()
	cfg.AllowInsecureHTTP = true
	cfg.HeartbeatInterval = 10 * time.Second
	cfg.HeartbeatTimeout = 2 * time.Second
	cfg.UpstreamTimeout = 2 * time.Second
	cfg.PairRateLimitPerMinute = 20
	cfg.PairMaxPendingPerInstance = 20
	if err := cfg.Validate(); err != nil {
		t.Fatalf("validate cfg: %v", err)
	}

	reg := registry.NewRegistry(store, registry.RegistryConfig{
		HeartbeatInterval: cfg.HeartbeatInterval,
		HeartbeatTimeout:  cfg.HeartbeatTimeout,
	}, nil)
	defer reg.CloseAll()

	broker := pairing.NewBroker(&cfg, reg)
	defer broker.Close()
	reg.SetPairDecisionHandler(broker.HandlePairDecision)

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
		ServerDeviceID: "pc-utf8-01",
		DeviceSecret:   "sec_utf8_1",
	})
	_ = pcConn.Write(ctx, websocket.MessageBinary, hello)
	_, _, _ = pcConn.Read(ctx) // auth_ok

	cases := []struct {
		name      string
		input     string
		wantLabel string
		wantRunes int
	}{
		{
			name:      "50 Chinese chars over 128 bytes preserved intact",
			input:     strings.Repeat("测", 50),
			wantLabel: strings.Repeat("测", 50),
			wantRunes: 50,
		},
		{
			name:      "140 Chinese chars truncated to 128 runes",
			input:     strings.Repeat("中", 140),
			wantLabel: strings.Repeat("中", 128),
			wantRunes: 128,
		},
		{
			name:      "135 emoji truncated to 128 runes",
			input:     strings.Repeat("🚀", 135),
			wantLabel: strings.Repeat("🚀", 128),
			wantRunes: 128,
		},
		{
			name:      "mixed ASCII CJK emoji straddling byte 128",
			input:     strings.Repeat("a", 127) + "你🚀好",
			wantLabel: strings.Repeat("a", 127) + "你",
			wantRunes: 128,
		},
	}

	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			body, err := json.Marshal(map[string]string{"deviceLabel": tc.input})
			if err != nil {
				t.Fatalf("marshal body: %v", err)
			}
			req, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/pairing", bytes.NewReader(body))
			req.Header.Set("Origin", srv.URL)
			req.Header.Set(v1.DeviceHeader, "pc-utf8-01")
			resp, err := http.DefaultClient.Do(req)
			if err != nil {
				t.Fatalf("create pairing: %v", err)
			}
			resp.Body.Close()
			if resp.StatusCode != http.StatusOK {
				t.Fatalf("expected 200, got %d", resp.StatusCode)
			}

			_, raw, err := pcConn.Read(ctx)
			if err != nil {
				t.Fatalf("read pair request: %v", err)
			}
			frame, err := v1.DecodeFrame(raw)
			if err != nil {
				t.Fatalf("decode frame: %v", err)
			}
			payload, err := v1.DecodeJSONPayload[v1.PairRequestPayload](frame)
			if err != nil {
				t.Fatalf("decode payload: %v", err)
			}
			if !utf8.ValidString(payload.DeviceLabel) {
				t.Fatalf("deviceLabel is not valid UTF-8: %x", payload.DeviceLabel)
			}
			if gotRunes := utf8.RuneCountInString(payload.DeviceLabel); gotRunes != tc.wantRunes {
				t.Fatalf("expected %d runes, got %d", tc.wantRunes, gotRunes)
			}
			if payload.DeviceLabel != tc.wantLabel {
				t.Fatalf("unexpected truncated label: got %q, want %q", payload.DeviceLabel, tc.wantLabel)
			}
		})
	}
}
