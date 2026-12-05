package proxy_test

import (
	"bytes"
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"github.com/coder/websocket"

	"conflua/gate/internal/config"
	"conflua/gate/internal/proxy"
	"conflua/gate/internal/registry"
	v1 "conflua/gate/protocol/v1"
)

func TestProxySecurityEdgesHeadersStrippingAndImagePolicy(t *testing.T) {
	store, _ := config.NewMemoryInstanceStore(map[string]string{
		"pc-home-01": "sec_home",
	})
	cfg := config.Default()
	cfg.AllowInsecureHTTP = true
	cfg.UpstreamTimeout = 2 * time.Second
	if err := cfg.Validate(); err != nil {
		t.Fatal(err)
	}
	reg := registry.NewRegistry(store, registry.RegistryConfig{
		HeartbeatInterval: 10 * time.Second,
		HeartbeatTimeout:  2 * time.Second,
	}, nil)
	defer reg.CloseAll()

	handler := proxy.NewHandler(&cfg, reg)
	mux := http.NewServeMux()
	mux.HandleFunc("/tunnel/v1", reg.HandleTunnel)
	// Bypass ServeMux auto path-clean on /api/ to verify smuggling detection directly.
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if strings.HasPrefix(r.URL.Path, "/api/") || strings.HasPrefix(r.RequestURI, "/api/") {
			handler.ServeHTTP(w, r)
			return
		}
		mux.ServeHTTP(w, r)
	}))
	defer srv.Close()

	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()

	// Connect mock PC.
	wsURL := "ws" + strings.TrimPrefix(srv.URL, "http") + "/tunnel/v1"
	pcConn, _, err := websocket.Dial(ctx, wsURL, nil)
	if err != nil {
		t.Fatalf("dial tunnel: %v", err)
	}
	defer pcConn.CloseNow()
	hello, _ := v1.EncodeJSONFrame(v1.FrameAuthHello, 0, v1.FlagFin, v1.AuthHelloPayload{
		InstanceID:     "pc-home-01",
		InstanceSecret: "sec_home",
	})
	_ = pcConn.Write(ctx, websocket.MessageBinary, hello)
	_, _, _ = pcConn.Read(ctx) // auth_ok

	// Mock PC handler loop for HTTP requests.
	go func() {
		for {
			_, raw, err := pcConn.Read(ctx)
			if err != nil {
				return
			}
			f, err := v1.DecodeFrame(raw)
			if err != nil || f.Type != v1.FrameHTTPReqHead {
				continue
			}
			head, _ := v1.DecodeJSONPayload[v1.HTTPReqHeadPayload](f)
			// Verify stripped headers & stripped instance query & injected grantToken.
			var seenHeaders []string
			for _, kv := range head.Headers {
				seenHeaders = append(seenHeaders, kv[0])
			}
			if head.Query != "page=2" {
				t.Errorf("expected query 'page=2', got %q", head.Query)
			}
			if head.GrantToken != "tok_real_grant" {
				t.Errorf("expected grantToken 'tok_real_grant', got %q", head.GrantToken)
			}
			for _, h := range seenHeaders {
				if h == "cookie" || h == "authorization" || strings.HasPrefix(h, "x-conflua-") {
					t.Errorf("sensitive client header %q was not stripped", h)
				}
			}

			respHeaders := [][]string{
				{"Set-Cookie", "evil=1"},
				{"X-Conflua-Active-Agents", "3"},
				{"X-Conflua-Total-Count", "42"},
			}
			payload := []byte("ok")
			if strings.Contains(head.Path, "/image/") {
				respHeaders = append(respHeaders, []string{"Content-Type", "image/png"}, []string{"Cache-Control", "public, max-age=99999"})
				payload = []byte("PNGDATA")
			} else {
				respHeaders = append(respHeaders, []string{"Content-Type", "application/json"})
			}

			rh, _ := v1.EncodeJSONFrame(v1.FrameHTTPRespHead, f.StreamID, v1.FlagNone, v1.HTTPRespHeadPayload{
				Status:  http.StatusOK,
				GrantID: "grant-1",
				Headers: respHeaders,
			})
			rb, _ := v1.EncodeFrame(v1.FrameHTTPRespBody, f.StreamID, v1.FlagFin, payload)
			_ = pcConn.Write(ctx, websocket.MessageBinary, rh)
			_ = pcConn.Write(ctx, websocket.MessageBinary, rb)
		}
	}()

	// 1. Conflicting Header vs Query -> 400 invalid_instance_routing
	conflictReq, _ := http.NewRequest(http.MethodGet, srv.URL+"/api/room?instance=pc-other-02", nil)
	conflictReq.Header.Set(v1.InstanceHeader, "pc-home-01")
	conflictResp, _ := http.DefaultClient.Do(conflictReq)
	conflictResp.Body.Close()
	if conflictResp.StatusCode != http.StatusBadRequest {
		t.Fatalf("expected 400 on conflicting instance header & query, got %d", conflictResp.StatusCode)
	}

	// 2. Path traversal smuggling -> 400 invalid_instance_routing
	smuggleReq, _ := http.NewRequest(http.MethodGet, srv.URL+"/api/%2e%2e/etc/passwd?instance=pc-home-01", nil)
	smuggleResp, _ := http.DefaultClient.Do(smuggleReq)
	smuggleResp.Body.Close()
	if smuggleResp.StatusCode != http.StatusBadRequest {
		t.Fatalf("expected 400 on path smuggling, got %d", smuggleResp.StatusCode)
	}

	// 3. Cross-origin POST -> 403 origin_forbidden
	postBadOrigin, _ := http.NewRequest(http.MethodPost, srv.URL+"/api/room", bytes.NewBufferString(`{}`))
	postBadOrigin.Header.Set(v1.InstanceHeader, "pc-home-01")
	postBadOrigin.Header.Set("Origin", "https://evil.com")
	badOriginResp, _ := http.DefaultClient.Do(postBadOrigin)
	badOriginResp.Body.Close()
	if badOriginResp.StatusCode != http.StatusForbidden {
		t.Fatalf("expected 403 on cross-origin write, got %d", badOriginResp.StatusCode)
	}

	// 4. Valid POST passes generic headers, strips cookie/authorization/x-conflua-*, drops upstream Set-Cookie.
	req, _ := http.NewRequest(http.MethodGet, srv.URL+"/api/room?instance=pc-home-01&page=2", nil)
	req.Header.Set("Cookie", "conflua_grant_pc-home-01=tok_real_grant; conflua_grant_pc-other=leak")
	req.Header.Set("Authorization", "Bearer attacker")
	req.Header.Set("X-Conflua-Session-Id", "spoofed-session")
	res, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatalf("valid GET: %v", err)
	}
	resBody, _ := io.ReadAll(res.Body)
	res.Body.Close()
	if res.StatusCode != http.StatusOK || string(resBody) != "ok" {
		t.Fatalf("unexpected response: status=%d body=%q", res.StatusCode, string(resBody))
	}
	if res.Header.Get("Set-Cookie") != "" {
		t.Fatalf("upstream Set-Cookie must be stripped, got %q", res.Header.Get("Set-Cookie"))
	}
	if res.Header.Get("X-Conflua-Active-Agents") != "3" || res.Header.Get("X-Conflua-Total-Count") != "42" {
		t.Fatalf("expected custom business headers forwarded cleanly")
	}

	// 5. Image response enforces nosniff + Cache-Control: private, max-age=0, must-revalidate
	imgReq, _ := http.NewRequest(http.MethodGet, srv.URL+"/api/channel/c1/image/img1?instance=pc-home-01&page=2", nil)
	imgReq.Header.Set("Cookie", "conflua_grant_pc-home-01=tok_real_grant")
	imgRes, err := http.DefaultClient.Do(imgReq)
	if err != nil {
		t.Fatalf("image GET: %v", err)
	}
	imgRes.Body.Close()
	if imgRes.Header.Get("X-Content-Type-Options") != "nosniff" {
		t.Fatalf("expected image nosniff, got %q", imgRes.Header.Get("X-Content-Type-Options"))
	}
	if imgRes.Header.Get("Cache-Control") != "private, max-age=0, must-revalidate" {
		t.Fatalf("expected private image cache-control, got %q", imgRes.Header.Get("Cache-Control"))
	}
}

func startMockProxyServer(t *testing.T, upstreamTimeout time.Duration) (*httptest.Server, *registry.Registry, *websocket.Conn, context.CancelFunc) {
	t.Helper()
	store, _ := config.NewMemoryInstanceStore(map[string]string{
		"pc-home-01": "sec_home",
	})
	cfg := config.Default()
	cfg.AllowInsecureHTTP = true
	cfg.UpstreamTimeout = upstreamTimeout
	if err := cfg.Validate(); err != nil {
		t.Fatal(err)
	}
	reg := registry.NewRegistry(store, registry.RegistryConfig{
		HeartbeatInterval: 10 * time.Second,
		HeartbeatTimeout:  2 * time.Second,
		UpstreamTimeout:   upstreamTimeout,
	}, nil)

	handler := proxy.NewHandler(&cfg, reg)
	mux := http.NewServeMux()
	mux.HandleFunc("/tunnel/v1", reg.HandleTunnel)
	mux.Handle("/api/", handler)
	srv := httptest.NewServer(mux)

	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	wsURL := "ws" + strings.TrimPrefix(srv.URL, "http") + "/tunnel/v1"
	pcConn, _, err := websocket.Dial(ctx, wsURL, nil)
	if err != nil {
		cancel()
		srv.Close()
		reg.CloseAll()
		t.Fatalf("dial tunnel: %v", err)
	}
	pcConn.SetReadLimit(v1.MaxWSMessageSize)
	hello, _ := v1.EncodeJSONFrame(v1.FrameAuthHello, 0, v1.FlagFin, v1.AuthHelloPayload{
		InstanceID:     "pc-home-01",
		InstanceSecret: "sec_home",
	})
	if err := pcConn.Write(ctx, websocket.MessageBinary, hello); err != nil {
		cancel()
		pcConn.CloseNow()
		srv.Close()
		reg.CloseAll()
		t.Fatalf("write auth_hello: %v", err)
	}
	if _, _, err := pcConn.Read(ctx); err != nil {
		cancel()
		pcConn.CloseNow()
		srv.Close()
		reg.CloseAll()
		t.Fatalf("read auth_ok: %v", err)
	}
	return srv, reg, pcConn, cancel
}

func TestLargeUploadPreservesGrantRevokedAndEarlyResponse(t *testing.T) {
	srv, reg, pcConn, cancel := startMockProxyServer(t, 2*time.Second)
	defer cancel()
	defer pcConn.CloseNow()
	defer srv.Close()
	defer reg.CloseAll()

	ctx := context.Background()
	go func() {
		for {
			_, raw, err := pcConn.Read(ctx)
			if err != nil {
				return
			}
			f, err := v1.DecodeFrame(raw)
			if err != nil || f.Type != v1.FrameHTTPReqHead {
				continue
			}
			head, _ := v1.DecodeJSONPayload[v1.HTTPReqHeadPayload](f)
			if strings.Contains(head.Path, "/revoked-upload") {
				reset, _ := v1.EncodeJSONFrame(v1.FrameStreamReset, f.StreamID, v1.FlagFin, v1.StreamResetPayload{
					Code:   string(v1.CodeGrantRevoked),
					Reason: "Device authorization revoked",
				})
				_ = pcConn.Write(ctx, websocket.MessageBinary, reset)
				continue
			}
			if strings.Contains(head.Path, "/early-413") {
				rh, _ := v1.EncodeJSONFrame(v1.FrameHTTPRespHead, f.StreamID, v1.FlagNone, v1.HTTPRespHeadPayload{
					Status:  http.StatusRequestEntityTooLarge,
					GrantID: "grant-1",
					Headers: [][]string{{"Content-Type", "application/json"}},
				})
				rb, _ := v1.EncodeFrame(v1.FrameHTTPRespBody, f.StreamID, v1.FlagFin, []byte(`{"detail":"too large"}`))
				_ = pcConn.Write(ctx, websocket.MessageBinary, rh)
				_ = pcConn.Write(ctx, websocket.MessageBinary, rb)
			}
		}
	}()

	// Payload strictly exceeds the 512KB initial stream window (1,050,952 bytes).
	payload := bytes.Repeat([]byte("A"), 1050952)

	// 1. Revoked grant on >512KB upload must return 401 grant_revoked (not 503 instance_offline).
	req, _ := http.NewRequest(http.MethodPost, srv.URL+"/api/channel/c1/revoked-upload", bytes.NewReader(payload))
	req.Header.Set("Origin", srv.URL)
	req.Header.Set("Content-Type", "multipart/form-data; boundary=test")
	req.Header.Set(v1.InstanceHeader, "pc-home-01")
	req.Header.Set("Cookie", "conflua_grant_pc-home-01=tok_revoked")
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatalf("revoked upload request failed: %v", err)
	}
	bodyBytes, _ := io.ReadAll(resp.Body)
	resp.Body.Close()
	if resp.StatusCode != http.StatusUnauthorized {
		t.Fatalf("expected 401 on revoked >512KB upload, got %d body=%s", resp.StatusCode, string(bodyBytes))
	}
	var errResp v1.ErrorBody
	if err := json.Unmarshal(bodyBytes, &errResp); err != nil {
		t.Fatalf("invalid error JSON: %v body=%s", err, string(bodyBytes))
	}
	if errResp.Code != v1.CodeGrantRevoked {
		t.Fatalf("expected code=%q, got %q", v1.CodeGrantRevoked, errResp.Code)
	}

	// 2. Early HTTP response from PC during >512KB upload must stop uploading and return PC's status.
	earlyReq, _ := http.NewRequest(http.MethodPost, srv.URL+"/api/channel/c1/early-413", bytes.NewReader(payload))
	earlyReq.Header.Set("Origin", srv.URL)
	earlyReq.Header.Set("Content-Type", "multipart/form-data; boundary=test")
	earlyReq.Header.Set(v1.InstanceHeader, "pc-home-01")
	earlyReq.Header.Set("Cookie", "conflua_grant_pc-home-01=tok_ok")
	earlyResp, err := http.DefaultClient.Do(earlyReq)
	if err != nil {
		t.Fatalf("early response upload failed: %v", err)
	}
	earlyBody, _ := io.ReadAll(earlyResp.Body)
	earlyResp.Body.Close()
	if earlyResp.StatusCode != http.StatusRequestEntityTooLarge || string(earlyBody) != `{"detail":"too large"}` {
		t.Fatalf("expected 413 early response, got status=%d body=%s", earlyResp.StatusCode, string(earlyBody))
	}
}

func TestLargeUploadTimeoutSendsStreamResetToPC(t *testing.T) {
	srv, reg, pcConn, cancel := startMockProxyServer(t, 250*time.Millisecond)
	defer cancel()
	defer pcConn.CloseNow()
	defer srv.Close()
	defer reg.CloseAll()

	headSeen := make(chan uint32, 1)
	resetSeen := make(chan uint32, 1)

	ctx := context.Background()
	go func() {
		for {
			_, raw, err := pcConn.Read(ctx)
			if err != nil {
				return
			}
			f, err := v1.DecodeFrame(raw)
			if err != nil {
				continue
			}
			switch f.Type {
			case v1.FrameHTTPReqHead:
				select {
				case headSeen <- f.StreamID:
				default:
				}
				// Intentionally do not replenish stream window so Gate blocks in AcquireWindow until timeout.
			case v1.FrameStreamReset:
				select {
				case resetSeen <- f.StreamID:
				default:
				}
			}
		}
	}()

	payload := bytes.Repeat([]byte("B"), 1050952)
	req, _ := http.NewRequest(http.MethodPost, srv.URL+"/api/channel/c1/stalled-upload", bytes.NewReader(payload))
	req.Header.Set("Origin", srv.URL)
	req.Header.Set("Content-Type", "multipart/form-data; boundary=test")
	req.Header.Set(v1.InstanceHeader, "pc-home-01")
	req.Header.Set("Cookie", "conflua_grant_pc-home-01=tok_ok")

	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatalf("stalled upload request failed: %v", err)
	}
	bodyBytes, _ := io.ReadAll(resp.Body)
	resp.Body.Close()
	if resp.StatusCode != http.StatusGatewayTimeout {
		t.Fatalf("expected 504 on upload window timeout, got %d body=%s", resp.StatusCode, string(bodyBytes))
	}
	var errResp v1.ErrorBody
	if err := json.Unmarshal(bodyBytes, &errResp); err != nil {
		t.Fatalf("invalid error JSON: %v body=%s", err, string(bodyBytes))
	}
	if errResp.Code != v1.CodeUpstreamTimeout {
		t.Fatalf("expected code=%q, got %q", v1.CodeUpstreamTimeout, errResp.Code)
	}

	var headStreamID uint32
	select {
	case headStreamID = <-headSeen:
	case <-time.After(2 * time.Second):
		t.Fatal("PC never received FrameHTTPReqHead")
	}

	select {
	case resetStreamID := <-resetSeen:
		if resetStreamID != headStreamID {
			t.Fatalf("expected STREAM_RESET for stream %d, got %d", headStreamID, resetStreamID)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("PC never received FrameStreamReset after upload window timeout")
	}
}

func TestLargeUploadClientCancelSendsStreamResetToPC(t *testing.T) {
	srv, reg, pcConn, cancel := startMockProxyServer(t, 5*time.Second)
	defer cancel()
	defer pcConn.CloseNow()
	defer srv.Close()
	defer reg.CloseAll()

	headSeen := make(chan uint32, 1)
	resetSeen := make(chan uint32, 1)

	ctx := context.Background()
	go func() {
		for {
			_, raw, err := pcConn.Read(ctx)
			if err != nil {
				return
			}
			f, err := v1.DecodeFrame(raw)
			if err != nil {
				continue
			}
			switch f.Type {
			case v1.FrameHTTPReqHead:
				select {
				case headSeen <- f.StreamID:
				default:
				}
			case v1.FrameStreamReset:
				select {
				case resetSeen <- f.StreamID:
				default:
				}
			}
		}
	}()

	reqCtx, cancelReq := context.WithCancel(context.Background())
	defer cancelReq()

	payload := bytes.Repeat([]byte("C"), 1050952)
	req, _ := http.NewRequestWithContext(reqCtx, http.MethodPost, srv.URL+"/api/channel/c1/cancel-upload", bytes.NewReader(payload))
	req.Header.Set("Origin", srv.URL)
	req.Header.Set("Content-Type", "multipart/form-data; boundary=test")
	req.Header.Set(v1.InstanceHeader, "pc-home-01")
	req.Header.Set("Cookie", "conflua_grant_pc-home-01=tok_ok")

	doneCh := make(chan error, 1)
	go func() {
		resp, err := http.DefaultClient.Do(req)
		if resp != nil {
			resp.Body.Close()
		}
		doneCh <- err
	}()

	var headStreamID uint32
	select {
	case headStreamID = <-headSeen:
	case <-time.After(2 * time.Second):
		t.Fatal("PC never received FrameHTTPReqHead")
	}

	time.Sleep(50 * time.Millisecond)
	cancelReq()

	select {
	case <-doneCh:
	case <-time.After(2 * time.Second):
		t.Fatal("client request did not abort after cancel")
	}

	select {
	case resetStreamID := <-resetSeen:
		if resetStreamID != headStreamID {
			t.Fatalf("expected STREAM_RESET for stream %d, got %d", headStreamID, resetStreamID)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("PC never received FrameStreamReset after client canceled upload")
	}
}
