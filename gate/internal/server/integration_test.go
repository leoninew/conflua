package server_test

import (
	"bytes"
	"context"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"crypto/x509"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/http/cookiejar"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/coder/websocket"

	"conflua/gate/internal/config"
	"conflua/gate/internal/server"
	v1 "conflua/gate/protocol/v1"
)

type simulatedChallenge struct {
	clientDeviceID string
	nonce          string
	accessMode     string
}

type simulatedPC struct {
	serverDeviceID string
	secret         string

	mu             sync.Mutex
	activeTokens   map[string]string
	revokedTokens  map[string]string
	trustedDevices map[string]*ecdsa.PublicKey
	challenges     map[string]simulatedChallenge
	conn           *websocket.Conn
}

func newSimulatedPC(serverDeviceID, secret string) *simulatedPC {
	return &simulatedPC{
		serverDeviceID: serverDeviceID,
		secret:         secret,
		activeTokens:   make(map[string]string),
		revokedTokens:  make(map[string]string),
		trustedDevices: make(map[string]*ecdsa.PublicKey),
		challenges:     make(map[string]simulatedChallenge),
	}
}

func tokenHash(tok string) string {
	d := sha256.Sum256([]byte(tok))
	return hex.EncodeToString(d[:])
}

func (pc *simulatedPC) connectAndServe(t *testing.T, ctx context.Context, wsURL string) context.CancelFunc {
	t.Helper()
	connCtx, cancel := context.WithCancel(ctx)
	conn, _, err := websocket.Dial(connCtx, wsURL, nil)
	if err != nil {
		cancel()
		t.Fatalf("dial %s: %v", pc.serverDeviceID, err)
	}
	conn.SetReadLimit(v1.MaxWSMessageSize)

	hello, _ := v1.EncodeJSONFrame(v1.FrameAuthHello, 0, v1.FlagFin, v1.AuthHelloPayload{
		ServerDeviceID: pc.serverDeviceID,
		DeviceSecret:   pc.secret,
	})
	if err := conn.Write(connCtx, websocket.MessageBinary, hello); err != nil {
		cancel()
		t.Fatalf("write hello: %v", err)
	}
	_, raw, err := conn.Read(connCtx)
	if err != nil {
		cancel()
		t.Fatalf("read auth_ok: %v", err)
	}
	frame, err := v1.DecodeFrame(raw)
	if err != nil || frame.Type != v1.FrameAuthOK {
		cancel()
		t.Fatalf("expected auth_ok, got %+v err=%v", frame, err)
	}

	pc.mu.Lock()
	pc.conn = conn
	pc.mu.Unlock()

	var writeMu sync.Mutex
	writeFrame := func(b []byte) error {
		writeMu.Lock()
		defer writeMu.Unlock()
		return conn.Write(connCtx, websocket.MessageBinary, b)
	}

	type reqBuf struct {
		head  v1.HTTPReqHeadPayload
		grant string
		body  bytes.Buffer
	}
	pendingHTTP := make(map[uint32]*reqBuf)

	go func() {
		defer conn.CloseNow()
		for {
			_, rawMsg, err := conn.Read(connCtx)
			if err != nil {
				return
			}
			f, err := v1.DecodeFrame(rawMsg)
			if err != nil {
				continue
			}
			switch f.Type {
			case v1.FramePing:
				pong, _ := v1.EncodeFrame(v1.FramePong, 0, v1.FlagFin, f.Payload)
				_ = writeFrame(pong)
			case v1.FrameAccessCheck:
				chk, _ := v1.DecodeJSONPayload[v1.AccessCheckPayload](f)
				grantID, authorized := pc.verifyToken(chk.GrantToken)
				res, _ := v1.EncodeJSONFrame(v1.FrameAccessResult, 0, v1.FlagFin, v1.AccessResultPayload{
					RequestID:  chk.RequestID,
					Authorized: authorized,
					GrantID:    grantID,
				})
				_ = writeFrame(res)
			case v1.FramePairRequest:
				pr, _ := v1.DecodeJSONPayload[v1.PairRequestPayload](f)
				grantID := "grant-" + pc.serverDeviceID
				tok := "tok-" + pr.RequestID
				pc.mu.Lock()
				pc.activeTokens[grantID] = tokenHash(tok)
				if pr.ClientDeviceID != "" && pr.ClientPublicKey != "" && pr.ClientKeyAlgorithm == "ecdsa-p256" {
					if spki, err := base64.RawURLEncoding.DecodeString(pr.ClientPublicKey); err == nil {
						if pubAny, err := x509.ParsePKIXPublicKey(spki); err == nil {
							if ecPub, ok := pubAny.(*ecdsa.PublicKey); ok {
								pc.trustedDevices[pr.ClientDeviceID] = ecPub
							}
						}
					}
				}
				pc.mu.Unlock()
				dec, _ := v1.EncodeJSONFrame(v1.FramePairDecision, 0, v1.FlagFin, v1.PairDecisionPayload{
					RequestID:   pr.RequestID,
					Approved:    true,
					GrantID:     grantID,
					DeviceToken: tok,
				})
				_ = writeFrame(dec)
			case v1.FrameDeviceAuthChallenge:
				req, _ := v1.DecodeJSONPayload[v1.DeviceAuthChallengePayload](f)
				pc.mu.Lock()
				_, trusted := pc.trustedDevices[req.ClientDeviceID]
				if !trusted {
					pc.mu.Unlock()
					res, _ := v1.EncodeJSONFrame(v1.FrameDeviceAuthChallengeResult, 0, v1.FlagFin, v1.DeviceAuthChallengeResultPayload{
						RequestID: req.RequestID,
						OK:        false,
						ErrorCode: string(v1.CodeDeviceNotTrusted),
					})
					_ = writeFrame(res)
					continue
				}
				challengeID := "chl_" + req.RequestID
				nonce := "nonce_" + req.RequestID
				pc.challenges[challengeID] = simulatedChallenge{
					clientDeviceID: req.ClientDeviceID,
					nonce:          nonce,
					accessMode:     req.AccessMode,
				}
				pc.mu.Unlock()
				res, _ := v1.EncodeJSONFrame(v1.FrameDeviceAuthChallengeResult, 0, v1.FlagFin, v1.DeviceAuthChallengeResultPayload{
					RequestID:      req.RequestID,
					OK:             true,
					ChallengeID:    challengeID,
					Nonce:          nonce,
					ServerDeviceID: pc.serverDeviceID,
					ExpiresAt:      time.Now().Add(30 * time.Second).UTC().Format(time.RFC3339),
				})
				_ = writeFrame(res)
			case v1.FrameDeviceAuthExchange:
				req, _ := v1.DecodeJSONPayload[v1.DeviceAuthExchangePayload](f)
				pc.mu.Lock()
				chal, hasChal := pc.challenges[req.ChallengeID]
				delete(pc.challenges, req.ChallengeID)
				pub, trusted := pc.trustedDevices[req.ClientDeviceID]
				pc.mu.Unlock()
				if !hasChal {
					res, _ := v1.EncodeJSONFrame(v1.FrameDeviceAuthExchangeResult, 0, v1.FlagFin, v1.DeviceAuthExchangeResultPayload{
						RequestID: req.RequestID,
						OK:        false,
						ErrorCode: string(v1.CodeAuthChallengeExpired),
					})
					_ = writeFrame(res)
					continue
				}
				if !trusted || chal.clientDeviceID != req.ClientDeviceID || chal.accessMode != req.AccessMode {
					res, _ := v1.EncodeJSONFrame(v1.FrameDeviceAuthExchangeResult, 0, v1.FlagFin, v1.DeviceAuthExchangeResultPayload{
						RequestID: req.RequestID,
						OK:        false,
						ErrorCode: string(v1.CodeDeviceNotTrusted),
					})
					_ = writeFrame(res)
					continue
				}
				sigBytes, err := base64.RawURLEncoding.DecodeString(req.Signature)
				canonical := fmt.Sprintf("conflua-device-auth-v1\n%s\n%s\n%s\n%s\n%s", req.ChallengeID, chal.nonce, pc.serverDeviceID, req.AccessMode, req.ClientDeviceID)
				digest := sha256.Sum256([]byte(canonical))
				if err != nil || !ecdsa.VerifyASN1(pub, digest[:], sigBytes) {
					res, _ := v1.EncodeJSONFrame(v1.FrameDeviceAuthExchangeResult, 0, v1.FlagFin, v1.DeviceAuthExchangeResultPayload{
						RequestID: req.RequestID,
						OK:        false,
						ErrorCode: string(v1.CodeInvalidDeviceSignature),
					})
					_ = writeFrame(res)
					continue
				}
				grantID := "grant-silent-" + req.RequestID
				tok := "tok-silent-" + req.RequestID
				pc.mu.Lock()
				pc.activeTokens[grantID] = tokenHash(tok)
				pc.mu.Unlock()
				res, _ := v1.EncodeJSONFrame(v1.FrameDeviceAuthExchangeResult, 0, v1.FlagFin, v1.DeviceAuthExchangeResultPayload{
					RequestID:      req.RequestID,
					OK:             true,
					GrantID:        grantID,
					DeviceToken:    tok,
					ServerDeviceID: pc.serverDeviceID,
				})
				_ = writeFrame(res)
			case v1.FrameHTTPReqHead:
				head, _ := v1.DecodeJSONPayload[v1.HTTPReqHeadPayload](f)
				grantID, ok := pc.verifyToken(head.GrantToken)
				if !ok {
					rst, _ := v1.EncodeJSONFrame(v1.FrameStreamReset, f.StreamID, v1.FlagFin, v1.StreamResetPayload{
						Code:   string(v1.CodeGrantRevoked),
						Reason: "revoked",
					})
					_ = writeFrame(rst)
					continue
				}
				rb := &reqBuf{head: head, grant: grantID}
				if f.IsFin() {
					pc.finishHTTP(writeFrame, f.StreamID, rb.head, rb.grant, nil)
				} else {
					pendingHTTP[f.StreamID] = rb
				}
			case v1.FrameHTTPReqBody:
				rb := pendingHTTP[f.StreamID]
				if rb == nil {
					continue
				}
				rb.body.Write(f.Payload)
				if !f.IsFin() && len(f.Payload) > 0 {
					win, _ := v1.EncodeJSONFrame(v1.FrameStreamWindow, f.StreamID, v1.FlagNone, v1.StreamWindowPayload{
						DeltaBytes: len(f.Payload),
					})
					_ = writeFrame(win)
				}
				if f.IsFin() {
					delete(pendingHTTP, f.StreamID)
					pc.finishHTTP(writeFrame, f.StreamID, rb.head, rb.grant, rb.body.Bytes())
				}
			case v1.FrameWSOpen:
				wo, _ := v1.DecodeJSONPayload[v1.WSOpenPayload](f)
				grantID, ok := pc.verifyToken(wo.GrantToken)
				if !ok {
					rst, _ := v1.EncodeJSONFrame(v1.FrameStreamReset, f.StreamID, v1.FlagFin, v1.StreamResetPayload{
						Code:   string(v1.CodeGrantRevoked),
						Reason: "revoked",
					})
					_ = writeFrame(rst)
					continue
				}
				opened, _ := v1.EncodeJSONFrame(v1.FrameWSOpened, f.StreamID, v1.FlagNone, v1.WSOpenedPayload{
					GrantID: grantID,
				})
				_ = writeFrame(opened)
			case v1.FrameWSMsg:
				echo, _ := v1.EncodeFrame(v1.FrameWSMsg, f.StreamID, f.Flags, append([]byte(pc.serverDeviceID+":"), f.Payload...))
				_ = writeFrame(echo)
			}
		}
	}()
	return cancel
}

func (pc *simulatedPC) verifyToken(raw string) (string, bool) {
	if raw == "" {
		return "", false
	}
	cand := tokenHash(raw)
	pc.mu.Lock()
	defer pc.mu.Unlock()
	for id, h := range pc.activeTokens {
		if subtle.ConstantTimeCompare([]byte(h), []byte(cand)) == 1 {
			return id, true
		}
	}
	return "", false
}

func (pc *simulatedPC) revokeOnline(t *testing.T, ctx context.Context, grantID string) {
	t.Helper()
	pc.mu.Lock()
	if h, ok := pc.activeTokens[grantID]; ok {
		delete(pc.activeTokens, grantID)
		pc.revokedTokens[grantID] = h
	}
	conn := pc.conn
	pc.mu.Unlock()

	if conn != nil {
		frame, _ := v1.EncodeJSONFrame(v1.FrameGrantRevoked, 0, v1.FlagFin, v1.GrantRevokedPayload{
			GrantID: grantID,
		})
		if err := conn.Write(ctx, websocket.MessageBinary, frame); err != nil {
			t.Fatalf("send grant_revoked: %v", err)
		}
	}
}

func (pc *simulatedPC) finishHTTP(
	writeFrame func([]byte) error,
	streamID uint32,
	head v1.HTTPReqHeadPayload,
	grantID string,
	body []byte,
) {
	rh, _ := v1.EncodeJSONFrame(v1.FrameHTTPRespHead, streamID, v1.FlagNone, v1.HTTPRespHeadPayload{
		Status:  http.StatusOK,
		GrantID: grantID,
		Headers: [][]string{
			{"Content-Type", "application/json"},
			{"X-Conflua-Active-Agents", "2"},
		},
	})
	respPayload, _ := json.Marshal(map[string]any{
		"serverDeviceId": pc.serverDeviceID,
		"path":           head.Path,
		"bodyBytes":      len(body),
	})
	rb, _ := v1.EncodeFrame(v1.FrameHTTPRespBody, streamID, v1.FlagFin, respPayload)
	_ = writeFrame(rh)
	_ = writeFrame(rb)
}

func pairBrowser(t *testing.T, client *http.Client, baseURL, serverDeviceID string) string {
	t.Helper()
	req, _ := http.NewRequest(http.MethodPost, baseURL+"/gate/pairing", bytes.NewBufferString(`{"deviceLabel":"Mobile"}`))
	req.Header.Set("Origin", baseURL)
	req.Header.Set(v1.DeviceHeader, serverDeviceID)
	resp, err := client.Do(req)
	if err != nil {
		t.Fatalf("create pairing: %v", err)
	}
	var ticket v1.PairingTicket
	_ = json.NewDecoder(resp.Body).Decode(&ticket)
	resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("create pairing %s got %d", serverDeviceID, resp.StatusCode)
	}

	for range 40 {
		sReq, _ := http.NewRequest(http.MethodGet, baseURL+"/gate/pairing/"+ticket.RequestID, nil)
		sReq.Header.Set(v1.DeviceHeader, serverDeviceID)
		sRes, err := client.Do(sReq)
		if err != nil {
			t.Fatalf("poll pairing: %v", err)
		}
		var st v1.PairingTicket
		_ = json.NewDecoder(sRes.Body).Decode(&st)
		sRes.Body.Close()
		if st.Status == v1.PairingApproved {
			break
		}
		time.Sleep(15 * time.Millisecond)
	}

	cReq, _ := http.NewRequest(http.MethodPost, baseURL+"/gate/pairing/"+ticket.RequestID+"/claim", nil)
	cReq.Header.Set("Origin", baseURL)
	cReq.Header.Set(v1.DeviceHeader, serverDeviceID)
	cRes, err := client.Do(cReq)
	if err != nil {
		t.Fatalf("claim pairing: %v", err)
	}
	var claimed v1.ClaimPairingResponse
	_ = json.NewDecoder(cRes.Body).Decode(&claimed)
	cRes.Body.Close()
	if cRes.StatusCode != http.StatusOK || claimed.Status != "claimed" {
		t.Fatalf("claim failed: status=%d resp=%+v", cRes.StatusCode, claimed)
	}
	return claimed.GrantID
}

func TestDualPCMultiInstanceIsolationRevocationAndRestartRecovery(t *testing.T) {
	tmp := t.TempDir()
	staticDir := filepath.Join(tmp, "dist")
	if err := os.MkdirAll(staticDir, 0o755); err != nil {
		t.Fatal(err)
	}
	_ = os.WriteFile(filepath.Join(staticDir, "index.html"), []byte("<!doctype html><div id='app'></div>"), 0o644)

	instancesPath := filepath.Join(tmp, "instances.json")
	store, err := config.OpenInstanceStore(instancesPath)
	if err != nil {
		t.Fatal(err)
	}
	cfgA, err := store.Add("pc-alpha-01", "https://gate.example.com")
	if err != nil {
		t.Fatal(err)
	}
	cfgB, err := store.Add("pc-beta-02", "https://gate.example.com")
	if err != nil {
		t.Fatal(err)
	}

	cfg := config.Default()
	cfg.StaticDir = staticDir
	cfg.InstancesFile = instancesPath
	cfg.AllowInsecureHTTP = true
	cfg.HeartbeatInterval = 10 * time.Second
	cfg.HeartbeatTimeout = 2 * time.Second
	cfg.UpstreamTimeout = 3 * time.Second

	g, err := server.New(cfg, store)
	if err != nil {
		t.Fatal(err)
	}
	defer g.Close()

	srv := httptest.NewServer(g.Handler())
	defer srv.Close()

	ctx, cancel := context.WithTimeout(context.Background(), 15*time.Second)
	defer cancel()

	wsTunnelURL := "ws" + strings.TrimPrefix(srv.URL, "http") + "/tunnel/v1"
	pcA := newSimulatedPC("pc-alpha-01", cfgA.DeviceSecret)
	pcB := newSimulatedPC("pc-beta-02", cfgB.DeviceSecret)
	cancelA := pcA.connectAndServe(t, ctx, wsTunnelURL)
	defer cancelA()
	cancelB := pcB.connectAndServe(t, ctx, wsTunnelURL)
	defer cancelB()

	jar1, _ := cookiejar.New(nil)
	jar2, _ := cookiejar.New(nil)
	browser1 := &http.Client{Jar: jar1}
	browser2 := &http.Client{Jar: jar2}

	grantA := pairBrowser(t, browser1, srv.URL, "pc-alpha-01")
	_ = pairBrowser(t, browser2, srv.URL, "pc-beta-02")

	// Cross-instance cookie isolation: browser1 lacks pc-beta-02 cookie -> 401 grant_missing.
	crossReq, _ := http.NewRequest(http.MethodGet, srv.URL+"/api/room", nil)
	crossReq.Header.Set(v1.DeviceHeader, "pc-beta-02")
	crossRes, err := browser1.Do(crossReq)
	if err != nil {
		t.Fatal(err)
	}
	crossRes.Body.Close()
	if crossRes.StatusCode != http.StatusUnauthorized {
		t.Fatalf("expected 401 on cross-instance access, got %d", crossRes.StatusCode)
	}

	// Browser 1 reaches PC A, Browser 2 reaches PC B on identical /api/room path.
	reqA, _ := http.NewRequest(http.MethodGet, srv.URL+"/api/room", nil)
	reqA.Header.Set(v1.DeviceHeader, "pc-alpha-01")
	resA, _ := browser1.Do(reqA)
	var bodyA map[string]any
	_ = json.NewDecoder(resA.Body).Decode(&bodyA)
	resA.Body.Close()
	if bodyA["serverDeviceId"] != "pc-alpha-01" || resA.Header.Get("X-Conflua-Active-Agents") != "2" {
		t.Fatalf("unexpected PC A response: %v", bodyA)
	}

	// Large multipart upload (> 512KB window) tests flow control window replenishment.
	largeUpload := bytes.Repeat([]byte("A"), 700*1024)
	upReq, _ := http.NewRequest(http.MethodPost, srv.URL+"/api/channel/c1/image", bytes.NewReader(largeUpload))
	upReq.Header.Set("Origin", srv.URL)
	upReq.Header.Set("Content-Type", "multipart/form-data; boundary=xyz")
	upReq.Header.Set(v1.DeviceHeader, "pc-alpha-01")
	upRes, err := browser1.Do(upReq)
	if err != nil {
		t.Fatalf("large upload: %v", err)
	}
	var upBody map[string]any
	_ = json.NewDecoder(upRes.Body).Decode(&upBody)
	upRes.Body.Close()
	if upRes.StatusCode != http.StatusOK || int(upBody["bodyBytes"].(float64)) != len(largeUpload) {
		t.Fatalf("large upload mismatch: status=%d body=%v", upRes.StatusCode, upBody)
	}

	// Browser 1 opens WS stream to PC A, exchanges message, then PC A revokes grant online.
	apiWSURL := "ws" + strings.TrimPrefix(srv.URL, "http") + "/api/channel/c1/event/stream?device=pc-alpha-01"
	wsHeaders := http.Header{}
	wsHeaders.Set("Origin", srv.URL)
	for _, c := range jar1.Cookies(reqA.URL) {
		wsHeaders.Add("Cookie", c.Name+"="+c.Value)
	}
	bws, _, err := websocket.Dial(ctx, apiWSURL, &websocket.DialOptions{HTTPHeader: wsHeaders})
	if err != nil {
		t.Fatalf("dial proxied WS: %v", err)
	}
	defer bws.CloseNow()
	if err := bws.Write(ctx, websocket.MessageText, []byte("hello")); err != nil {
		t.Fatal(err)
	}
	_, echoBytes, err := bws.Read(ctx)
	if err != nil || string(echoBytes) != "pc-alpha-01:hello" {
		t.Fatalf("unexpected WS echo: %q err=%v", string(echoBytes), err)
	}

	pcA.revokeOnline(t, ctx, grantA)

	// Browser WS MUST close with 4401 + grant_revoked.
	for {
		_, _, wsErr := bws.Read(ctx)
		if wsErr != nil {
			if status := websocket.CloseStatus(wsErr); status != 4401 {
				t.Fatalf("expected WS close 4401 on grant revocation, got %d (%v)", status, wsErr)
			}
			break
		}
	}

	// Browser 2 on PC B continues working unaffected.
	reqB, _ := http.NewRequest(http.MethodGet, srv.URL+"/api/room", nil)
	reqB.Header.Set(v1.DeviceHeader, "pc-beta-02")
	resB, _ := browser2.Do(reqB)
	rawB, _ := io.ReadAll(resB.Body)
	resB.Body.Close()
	if resB.StatusCode != http.StatusOK || !strings.Contains(string(rawB), `"pc-beta-02"`) {
		t.Fatalf("expected PC B unaffected, got status=%d body=%s", resB.StatusCode, string(rawB))
	}

	// PC B disconnect causes 503 device_offline; Gate restart + PC B reconnect restores authorized state for existing cookie.
	cancelB()
	deadline := time.Now().Add(time.Second)
	for g.Registry().Get("pc-beta-02") != nil && time.Now().Before(deadline) {
		time.Sleep(10 * time.Millisecond)
	}
	offReq, _ := http.NewRequest(http.MethodGet, srv.URL+"/api/room", nil)
	offReq.Header.Set(v1.DeviceHeader, "pc-beta-02")
	offRes, _ := browser2.Do(offReq)
	offRes.Body.Close()
	if offRes.StatusCode != http.StatusServiceUnavailable {
		t.Fatalf("expected 503 offline, got %d", offRes.StatusCode)
	}

	// Restart Gate server backed by the same persisted instances.json (hash-only file).
	g.Close()
	srv.Close()

	reloadedStore, err := config.OpenInstanceStore(instancesPath)
	if err != nil {
		t.Fatal(err)
	}
	g2, err := server.New(cfg, reloadedStore)
	if err != nil {
		t.Fatal(err)
	}
	defer g2.Close()
	srv2 := httptest.NewServer(g2.Handler())
	defer srv2.Close()

	cancelB2 := pcB.connectAndServe(t, ctx, "ws"+strings.TrimPrefix(srv2.URL, "http")+"/tunnel/v1")
	defer cancelB2()

	// Copy browser2's existing grant cookie to srv2 URL (different ephemeral port in test; host cookie sharing works on real port).
	accReq, _ := http.NewRequest(http.MethodGet, srv2.URL+"/gate/access", nil)
	accReq.Header.Set(v1.DeviceHeader, "pc-beta-02")
	for _, c := range jar2.Cookies(reqB.URL) {
		accReq.AddCookie(c)
	}
	accRes, err := http.DefaultClient.Do(accReq)
	if err != nil {
		t.Fatal(err)
	}
	var accBody v1.AccessResponse
	_ = json.NewDecoder(accRes.Body).Decode(&accBody)
	accRes.Body.Close()
	if accBody.State != v1.AccessAuthorized {
		t.Fatalf("expected browser2 existing grant cookie to authorize automatically after Gate restart, got %+v", accBody)
	}
}

func TestDeviceIdentityPairingAndSilentAuthExchangeEndToEnd(t *testing.T) {
	tmp := t.TempDir()
	staticDir := filepath.Join(tmp, "dist")
	if err := os.MkdirAll(staticDir, 0o755); err != nil {
		t.Fatal(err)
	}
	_ = os.WriteFile(filepath.Join(staticDir, "index.html"), []byte("<!doctype html><div id='app'></div>"), 0o644)

	instancesPath := filepath.Join(tmp, "instances.json")
	store, err := config.OpenInstanceStore(instancesPath)
	if err != nil {
		t.Fatal(err)
	}
	cfgPC, err := store.Add("pc-silent-01", "https://gate.example.com")
	if err != nil {
		t.Fatal(err)
	}

	cfg := config.Default()
	cfg.StaticDir = staticDir
	cfg.InstancesFile = instancesPath
	cfg.AllowInsecureHTTP = true
	cfg.HeartbeatInterval = 10 * time.Second
	cfg.HeartbeatTimeout = 2 * time.Second
	cfg.UpstreamTimeout = 3 * time.Second

	g, err := server.New(cfg, store)
	if err != nil {
		t.Fatal(err)
	}
	defer g.Close()

	srv := httptest.NewServer(g.Handler())
	defer srv.Close()

	ctx, cancel := context.WithTimeout(context.Background(), 15*time.Second)
	defer cancel()

	pc := newSimulatedPC("pc-silent-01", cfgPC.DeviceSecret)
	cancelPC := pc.connectAndServe(t, ctx, "ws"+strings.TrimPrefix(srv.URL, "http")+"/tunnel/v1")
	defer cancelPC()

	// Generate client ECDSA P-256 keypair.
	privKey, err := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	if err != nil {
		t.Fatal(err)
	}
	spkiBytes, err := x509.MarshalPKIXPublicKey(&privKey.PublicKey)
	if err != nil {
		t.Fatal(err)
	}
	pubB64 := base64.RawURLEncoding.EncodeToString(spkiBytes)
	clientDeviceID := "and-9f8e7d6c5b4a3210"
	issuedAt := time.Now().UTC().Format(time.RFC3339)

	// 1. Pair once carrying device identity fields so PC records the trusted device.
	pairPayload, _ := json.Marshal(v1.CreatePairingRequest{
		DeviceLabel:         "Android App",
		ClientDeviceID:      clientDeviceID,
		ClientKeyAlgorithm:  "ecdsa-p256",
		ClientPublicKey:     pubB64,
		ClientProof:         "proof-stub",
		ClientProofIssuedAt: issuedAt,
	})
	pairJar, _ := cookiejar.New(nil)
	pairClient := &http.Client{Jar: pairJar}
	pReq, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/pairing", bytes.NewReader(pairPayload))
	pReq.Header.Set("Origin", srv.URL)
	pReq.Header.Set(v1.DeviceHeader, "pc-silent-01")
	pResp, err := pairClient.Do(pReq)
	if err != nil || pResp.StatusCode != http.StatusOK {
		t.Fatalf("create pairing with identity failed: resp=%v err=%v", pResp, err)
	}
	pResp.Body.Close()

	// Wait until PC registers the trusted device.
	deadline := time.Now().Add(time.Second)
	for time.Now().Before(deadline) {
		pc.mu.Lock()
		_, trusted := pc.trustedDevices[clientDeviceID]
		pc.mu.Unlock()
		if trusted {
			break
		}
		time.Sleep(10 * time.Millisecond)
	}

	// 2. Fresh client without cookies starts unpaired, then performs challenge -> ECDSA sign -> exchange.
	freshJar, _ := cookiejar.New(nil)
	freshClient := &http.Client{Jar: freshJar}

	accReq, _ := http.NewRequest(http.MethodGet, srv.URL+"/gate/access", nil)
	accReq.Header.Set(v1.DeviceHeader, "pc-silent-01")
	accRes, err := freshClient.Do(accReq)
	if err != nil {
		t.Fatal(err)
	}
	var acc v1.AccessResponse
	_ = json.NewDecoder(accRes.Body).Decode(&acc)
	accRes.Body.Close()
	if acc.State != v1.AccessUnpaired {
		t.Fatalf("expected unpaired before silent auth, got %+v", acc)
	}

	// Request challenge.
	chalReq, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/auth/challenge", bytes.NewBufferString(`{"clientDeviceId":"`+clientDeviceID+`"}`))
	chalReq.Header.Set("Origin", srv.URL)
	chalReq.Header.Set(v1.DeviceHeader, "pc-silent-01")
	chalRes, err := freshClient.Do(chalReq)
	if err != nil {
		t.Fatal(err)
	}
	var chal v1.DeviceAuthChallengeResponse
	_ = json.NewDecoder(chalRes.Body).Decode(&chal)
	chalRes.Body.Close()
	if chalRes.StatusCode != http.StatusOK || chal.ChallengeID == "" || chal.Nonce == "" {
		t.Fatalf("challenge failed: status=%d body=%+v", chalRes.StatusCode, chal)
	}

	// Sign canonical challenge payload with ECDSA P-256.
	canonical := fmt.Sprintf("conflua-device-auth-v1\n%s\n%s\n%s\ngate\n%s", chal.ChallengeID, chal.Nonce, chal.ServerDeviceID, clientDeviceID)
	digest := sha256.Sum256([]byte(canonical))
	sigASN1, err := ecdsa.SignASN1(rand.Reader, privKey, digest[:])
	if err != nil {
		t.Fatal(err)
	}
	sigB64 := base64.RawURLEncoding.EncodeToString(sigASN1)

	exchBody, _ := json.Marshal(v1.DeviceAuthExchangeRequest{
		ChallengeID:    chal.ChallengeID,
		ClientDeviceID: clientDeviceID,
		Signature:      sigB64,
	})
	exchReq, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/auth/exchange", bytes.NewReader(exchBody))
	exchReq.Header.Set("Origin", srv.URL)
	exchReq.Header.Set(v1.DeviceHeader, "pc-silent-01")
	exchRes, err := freshClient.Do(exchReq)
	if err != nil {
		t.Fatal(err)
	}
	var exch v1.DeviceAuthExchangeResponse
	_ = json.NewDecoder(exchRes.Body).Decode(&exch)
	exchRes.Body.Close()
	if exchRes.StatusCode != http.StatusOK || exch.Status != "authorized" || exch.ServerDeviceID != "pc-silent-01" || exch.GrantID == "" {
		t.Fatalf("exchange failed: status=%d body=%+v", exchRes.StatusCode, exch)
	}

	// 3. Replaying the same challenge returns 410 auth_challenge_expired.
	replayReq, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/auth/exchange", bytes.NewReader(exchBody))
	replayReq.Header.Set("Origin", srv.URL)
	replayReq.Header.Set(v1.DeviceHeader, "pc-silent-01")
	replayRes, err := freshClient.Do(replayReq)
	if err != nil {
		t.Fatal(err)
	}
	replayRes.Body.Close()
	if replayRes.StatusCode != http.StatusGone {
		t.Fatalf("expected 410 on replayed challenge, got %d", replayRes.StatusCode)
	}

	// 4. Fresh client now has HttpOnly conflua_grant_pc-silent-01 cookie and can access /gate/access & /api/room.
	accReq2, _ := http.NewRequest(http.MethodGet, srv.URL+"/gate/access", nil)
	accReq2.Header.Set(v1.DeviceHeader, "pc-silent-01")
	accRes2, err := freshClient.Do(accReq2)
	if err != nil {
		t.Fatal(err)
	}
	var acc2 v1.AccessResponse
	_ = json.NewDecoder(accRes2.Body).Decode(&acc2)
	accRes2.Body.Close()
	if acc2.State != v1.AccessAuthorized {
		t.Fatalf("expected authorized after silent exchange, got %+v", acc2)
	}

	apiReq, _ := http.NewRequest(http.MethodGet, srv.URL+"/api/room", nil)
	apiReq.Header.Set(v1.DeviceHeader, "pc-silent-01")
	apiRes, err := freshClient.Do(apiReq)
	if err != nil {
		t.Fatal(err)
	}
	var apiBody map[string]any
	_ = json.NewDecoder(apiRes.Body).Decode(&apiBody)
	apiRes.Body.Close()
	if apiRes.StatusCode != http.StatusOK || apiBody["serverDeviceId"] != "pc-silent-01" {
		t.Fatalf("expected 200 /api/room after silent auth, got %d %v", apiRes.StatusCode, apiBody)
	}

	// 5. Untrusted device receives 401 device_not_trusted.
	untrustedReq, _ := http.NewRequest(http.MethodPost, srv.URL+"/gate/auth/challenge", bytes.NewBufferString(`{"clientDeviceId":"and-unknown00001"}`))
	untrustedReq.Header.Set("Origin", srv.URL)
	untrustedReq.Header.Set(v1.DeviceHeader, "pc-silent-01")
	untrustedRes, err := freshClient.Do(untrustedReq)
	if err != nil {
		t.Fatal(err)
	}
	var untrustedErr v1.ErrorBody
	_ = json.NewDecoder(untrustedRes.Body).Decode(&untrustedErr)
	untrustedRes.Body.Close()
	if untrustedRes.StatusCode != http.StatusUnauthorized || untrustedErr.Code != v1.CodeDeviceNotTrusted {
		t.Fatalf("expected 401 device_not_trusted, got %d %+v", untrustedRes.StatusCode, untrustedErr)
	}
}
