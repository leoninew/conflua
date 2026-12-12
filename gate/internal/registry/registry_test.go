package registry_test

import (
	"context"
	"errors"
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

func connectMockPC(
	t *testing.T,
	ctx context.Context,
	wsURL, serverDeviceID, secret string,
) (*websocket.Conn, v1.Frame) {
	t.Helper()
	conn, _, err := websocket.Dial(ctx, wsURL, nil)
	if err != nil {
		t.Fatalf("dial tunnel: %v", err)
	}
	hello, _ := v1.EncodeJSONFrame(v1.FrameAuthHello, 0, v1.FlagFin, v1.AuthHelloPayload{
		ServerDeviceID: serverDeviceID,
		DeviceSecret:   secret,
	})
	if err := conn.Write(ctx, websocket.MessageBinary, hello); err != nil {
		t.Fatalf("write auth_hello: %v", err)
	}
	_, raw, err := conn.Read(ctx)
	if err != nil {
		t.Fatalf("read auth response: %v", err)
	}
	frame, err := v1.DecodeFrame(raw)
	if err != nil {
		t.Fatalf("decode auth response: %v", err)
	}
	return conn, frame
}

func TestRegistryAuthGenerationReplacementAndRevocation(t *testing.T) {
	store, err := config.NewMemoryInstanceStore(map[string]string{
		"pc-home-01": "sec_valid_1",
	})
	if err != nil {
		t.Fatalf("init store: %v", err)
	}

	reg := registry.NewRegistry(store, registry.RegistryConfig{
		HeartbeatInterval:    50 * time.Millisecond,
		HeartbeatTimeout:     80 * time.Millisecond,
		MaxConcurrentStreams: 2,
		StreamWindowBytes:    v1.StreamWindowBytes,
	}, nil)
	defer reg.CloseAll()

	mux := http.NewServeMux()
	mux.HandleFunc("/tunnel/v1", reg.HandleTunnel)
	srv := httptest.NewServer(mux)
	defer srv.Close()
	wsURL := "ws" + strings.TrimPrefix(srv.URL, "http") + "/tunnel/v1"

	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()

	// 1. Bad secret receives auth_error and 4401 close.
	badConn, badFrame := connectMockPC(t, ctx, wsURL, "pc-home-01", "sec_wrong")
	if badFrame.Type != v1.FrameAuthError {
		t.Fatalf("expected auth_error, got %d", badFrame.Type)
	}
	_, _, readErr := badConn.Read(ctx)
	if websocket.CloseStatus(readErr) != 4401 {
		t.Fatalf("expected close 4401 on auth_error, got status=%d err=%v", websocket.CloseStatus(readErr), readErr)
	}

	// 2. Generation 1 connects cleanly and responds to heartbeat pings.
	conn1, okFrame1 := connectMockPC(t, ctx, wsURL, "pc-home-01", "sec_valid_1")
	defer conn1.CloseNow()
	if okFrame1.Type != v1.FrameAuthOK {
		t.Fatalf("expected auth_ok, got %d", okFrame1.Type)
	}
	ok1, err := v1.DecodeJSONPayload[v1.AuthOKPayload](okFrame1)
	if err != nil || ok1.Generation != 1 {
		t.Fatalf("unexpected generation 1 payload: %+v err=%v", ok1, err)
	}

	// Open stream on generation 1 and bind grantId via HTTP_RESP_HEAD.
	sess1 := reg.Get("pc-home-01")
	if sess1 == nil {
		t.Fatal("expected active session 1")
	}
	stream1, err := sess1.OpenStream()
	if err != nil {
		t.Fatalf("open stream1: %v", err)
	}
	respHead, _ := v1.EncodeJSONFrame(v1.FrameHTTPRespHead, stream1.ID, v1.FlagNone, v1.HTTPRespHeadPayload{
		Status:  200,
		GrantID: "grant-abc",
		Headers: [][]string{{"content-type", "application/json"}},
	})
	if err := conn1.Write(ctx, websocket.MessageBinary, respHead); err != nil {
		t.Fatalf("write respHead: %v", err)
	}
	msg, err := stream1.Next(ctx)
	if err != nil || msg.Type != v1.FrameHTTPRespHead {
		t.Fatalf("expected HTTP_RESP_HEAD, got %+v err=%v", msg, err)
	}

	// Grant revocation cancels matching stream immediately and emits grant_revoked_ack.
	revokeFrame, _ := v1.EncodeJSONFrame(v1.FrameGrantRevoked, 0, v1.FlagFin, v1.GrantRevokedPayload{
		GrantID: "grant-abc",
	})
	if err := conn1.Write(ctx, websocket.MessageBinary, revokeFrame); err != nil {
		t.Fatalf("write grant_revoked: %v", err)
	}
	revMsg, err := stream1.Next(ctx)
	if err != nil || revMsg.Reset == nil || revMsg.Reset.Code != string(v1.CodeGrantRevoked) {
		t.Fatalf("expected grant_revoked reset on stream1, got %+v err=%v", revMsg, err)
	}
	sawAck := false
	for !sawAck {
		_, raw, err := conn1.Read(ctx)
		if err != nil {
			t.Fatalf("read ack from conn1: %v", err)
		}
		f, _ := v1.DecodeFrame(raw)
		if f.Type == v1.FramePing {
			pong, _ := v1.EncodeFrame(v1.FramePong, 0, v1.FlagFin, f.Payload)
			_ = conn1.Write(ctx, websocket.MessageBinary, pong)
			continue
		}
		if f.Type == v1.FrameGrantRevokedAck {
			sawAck = true
		}
	}

	// 3. Reconnecting same serverDeviceId issues generation 2 and replaces generation 1 atomically.
	conn2, okFrame2 := connectMockPC(t, ctx, wsURL, "pc-home-01", "sec_valid_1")
	defer conn2.CloseNow()
	if okFrame2.Type != v1.FrameAuthOK {
		t.Fatalf("expected auth_ok for gen 2, got %d", okFrame2.Type)
	}
	ok2, _ := v1.DecodeJSONPayload[v1.AuthOKPayload](okFrame2)
	if ok2.Generation != 2 {
		t.Fatalf("expected generation 2, got %d", ok2.Generation)
	}
	if reg.Get("pc-home-01").Generation != 2 {
		t.Fatalf("registry did not replace session atomically")
	}

	// Gen 1 WebSocket must receive close status 4001.
	for {
		_, _, err1 := conn1.Read(ctx)
		if err1 != nil {
			if status := websocket.CloseStatus(err1); status != 4001 {
				t.Fatalf("expected gen 1 close 4001, got %d (%v)", status, err1)
			}
			break
		}
	}

	// 4. Not responding to heartbeat PING triggers watchdog timeout disconnect on gen 2.
	for {
		_, _, err2 := conn2.Read(ctx)
		if err2 != nil {
			break
		}
	}
	deadline := time.Now().Add(time.Second)
	for reg.Get("pc-home-01") != nil && time.Now().Before(deadline) {
		time.Sleep(10 * time.Millisecond)
	}
	if reg.Get("pc-home-01") != nil {
		t.Fatal("expected watchdog timeout to drop silent gen 2 session")
	}
}

func TestPriorityWriterControlPreemptsData(t *testing.T) {
	store, _ := config.NewMemoryInstanceStore(map[string]string{"pc-prio-01": "sec_1"})
	reg := registry.NewRegistry(store, registry.RegistryConfig{
		HeartbeatInterval: 10 * time.Second,
		HeartbeatTimeout:  2 * time.Second,
	}, nil)
	defer reg.CloseAll()

	mux := http.NewServeMux()
	mux.HandleFunc("/tunnel/v1", reg.HandleTunnel)
	srv := httptest.NewServer(mux)
	defer srv.Close()
	wsURL := "ws" + strings.TrimPrefix(srv.URL, "http") + "/tunnel/v1"

	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()

	conn, frame := connectMockPC(t, ctx, wsURL, "pc-prio-01", "sec_1")
	if frame.Type != v1.FrameAuthOK {
		t.Fatalf("expected auth_ok, got %d", frame.Type)
	}
	defer conn.CloseNow()

	sess := reg.Get("pc-prio-01")
	for range 20 {
		df, _ := v1.EncodeFrame(v1.FrameHTTPReqBody, 1, v1.FlagNone, []byte("chunk"))
		_ = sess.SendData(ctx, df)
	}
	cf, _ := v1.EncodeFrame(v1.FramePing, 0, v1.FlagFin, []byte("urgent"))
	_ = sess.SendControl(ctx, cf)

	var seenOrder []v1.FrameType
	for len(seenOrder) < 21 {
		_, raw, err := conn.Read(ctx)
		if err != nil {
			t.Fatalf("read frame: %v", err)
		}
		f, _ := v1.DecodeFrame(raw)
		seenOrder = append(seenOrder, f.Type)
	}
	pingPos := -1
	for i, ft := range seenOrder {
		if ft == v1.FramePing {
			pingPos = i
			break
		}
	}
	if pingPos == -1 || pingPos > 2 {
		t.Fatalf("expected control PING to preempt queued data chunks, observed index=%d in %v", pingPos, seenOrder)
	}
}

func TestDeviceAuthChallengeAndExchangeRPC(t *testing.T) {
	store, err := config.NewMemoryInstanceStore(map[string]string{"pc-auth-01": "sec_auth_1"})
	if err != nil {
		t.Fatalf("init store: %v", err)
	}
	reg := registry.NewRegistry(store, registry.RegistryConfig{
		HeartbeatInterval: 10 * time.Second,
		HeartbeatTimeout:  2 * time.Second,
	}, nil)
	defer reg.CloseAll()

	mux := http.NewServeMux()
	mux.HandleFunc("/tunnel/v1", reg.HandleTunnel)
	srv := httptest.NewServer(mux)
	defer srv.Close()
	wsURL := "ws" + strings.TrimPrefix(srv.URL, "http") + "/tunnel/v1"

	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()

	conn, frame := connectMockPC(t, ctx, wsURL, "pc-auth-01", "sec_auth_1")
	if frame.Type != v1.FrameAuthOK {
		t.Fatalf("expected auth_ok, got %d", frame.Type)
	}
	defer conn.CloseNow()

	sess := reg.Get("pc-auth-01")
	if sess == nil {
		t.Fatal("expected active session")
	}

	// Mock PC responder supporting concurrent requests, explicit error, and intentional silent timeout.
	go func() {
		for {
			_, raw, err := conn.Read(ctx)
			if err != nil {
				return
			}
			f, err := v1.DecodeFrame(raw)
			if err != nil {
				continue
			}
			switch f.Type {
			case v1.FrameDeviceAuthChallenge:
				req, _ := v1.DecodeJSONPayload[v1.DeviceAuthChallengePayload](f)
				if req.ClientDeviceID == "dev-timeout" {
					continue
				}
				if req.ClientDeviceID == "dev-untrusted" {
					resp, _ := v1.EncodeJSONFrame(v1.FrameDeviceAuthChallengeResult, 0, v1.FlagFin, v1.DeviceAuthChallengeResultPayload{
						RequestID: req.RequestID,
						OK:        false,
						ErrorCode: string(v1.CodeDeviceNotTrusted),
					})
					_ = conn.Write(ctx, websocket.MessageBinary, resp)
					continue
				}
				resp, _ := v1.EncodeJSONFrame(v1.FrameDeviceAuthChallengeResult, 0, v1.FlagFin, v1.DeviceAuthChallengeResultPayload{
					RequestID:      req.RequestID,
					OK:             true,
					ChallengeID:    "chl_" + req.ClientDeviceID,
					Nonce:          "nonce_" + req.AccessMode,
					ServerDeviceID: "pc-auth-01",
					ExpiresAt:      "2026-12-12T12:00:30Z",
				})
				_ = conn.Write(ctx, websocket.MessageBinary, resp)
			case v1.FrameDeviceAuthExchange:
				req, _ := v1.DecodeJSONPayload[v1.DeviceAuthExchangePayload](f)
				if req.Signature == "sig-timeout" {
					continue
				}
				if req.Signature == "sig-bad" {
					resp, _ := v1.EncodeJSONFrame(v1.FrameDeviceAuthExchangeResult, 0, v1.FlagFin, v1.DeviceAuthExchangeResultPayload{
						RequestID: req.RequestID,
						OK:        false,
						ErrorCode: string(v1.CodeInvalidDeviceSignature),
					})
					_ = conn.Write(ctx, websocket.MessageBinary, resp)
					continue
				}
				resp, _ := v1.EncodeJSONFrame(v1.FrameDeviceAuthExchangeResult, 0, v1.FlagFin, v1.DeviceAuthExchangeResultPayload{
					RequestID:      req.RequestID,
					OK:             true,
					GrantID:        "grant_" + req.ClientDeviceID,
					DeviceToken:    "tok_" + req.ChallengeID,
					ServerDeviceID: "pc-auth-01",
				})
				_ = conn.Write(ctx, websocket.MessageBinary, resp)
			}
		}
	}()

	// 1. Concurrent challenge & exchange RPCs match their respective requestIds.
	var wg sync.WaitGroup
	errCh := make(chan error, 8)
	for _, devID := range []string{"dev-alpha", "dev-beta", "dev-gamma"} {
		wg.Add(1)
		go func(id string) {
			defer wg.Done()
			chal, err := sess.RequestDeviceAuthChallenge(ctx, id, "gate")
			if err != nil {
				errCh <- err
				return
			}
			if !chal.OK || chal.ChallengeID != "chl_"+id || chal.Nonce != "nonce_gate" {
				errCh <- errors.New("unexpected challenge result for " + id)
				return
			}
			exch, err := sess.RequestDeviceAuthExchange(ctx, chal.ChallengeID, id, "sig-ok", "gate")
			if err != nil {
				errCh <- err
				return
			}
			if !exch.OK || exch.GrantID != "grant_"+id || exch.DeviceToken != "tok_"+chal.ChallengeID {
				errCh <- errors.New("unexpected exchange result for " + id)
				return
			}
		}(devID)
	}
	wg.Wait()
	close(errCh)
	for err := range errCh {
		t.Fatal(err)
	}

	// 2. Application error responses propagate cleanly.
	chalErr, err := sess.RequestDeviceAuthChallenge(ctx, "dev-untrusted", "gate")
	if err != nil || chalErr.OK || chalErr.ErrorCode != string(v1.CodeDeviceNotTrusted) {
		t.Fatalf("expected untrusted error payload, got %+v err=%v", chalErr, err)
	}
	exchErr, err := sess.RequestDeviceAuthExchange(ctx, "chl_1", "dev-alpha", "sig-bad", "gate")
	if err != nil || exchErr.OK || exchErr.ErrorCode != string(v1.CodeInvalidDeviceSignature) {
		t.Fatalf("expected bad signature error payload, got %+v err=%v", exchErr, err)
	}

	// 3. Context timeout returns DeadlineExceeded cleanly.
	shortCtx, shortCancel := context.WithTimeout(ctx, 60*time.Millisecond)
	defer shortCancel()
	if _, err := sess.RequestDeviceAuthChallenge(shortCtx, "dev-timeout", "gate"); !errors.Is(err, context.DeadlineExceeded) {
		t.Fatalf("expected DeadlineExceeded for silent challenge, got %v", err)
	}
	shortCtx2, shortCancel2 := context.WithTimeout(ctx, 60*time.Millisecond)
	defer shortCancel2()
	if _, err := sess.RequestDeviceAuthExchange(shortCtx2, "chl_1", "dev-alpha", "sig-timeout", "gate"); !errors.Is(err, context.DeadlineExceeded) {
		t.Fatalf("expected DeadlineExceeded for silent exchange, got %v", err)
	}

	// 4. Session close while awaiting response returns ErrInstanceOffline.
	waitDone := make(chan error, 1)
	go func() {
		_, err := sess.RequestDeviceAuthChallenge(ctx, "dev-timeout", "gate")
		waitDone <- err
	}()
	time.Sleep(30 * time.Millisecond)
	sess.Close(websocket.StatusNormalClosure, "shutdown")
	if err := <-waitDone; !errors.Is(err, registry.ErrInstanceOffline) {
		t.Fatalf("expected ErrInstanceOffline on session close, got %v", err)
	}
}
