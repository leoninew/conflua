package registry

import (
	"context"
	"errors"
	"fmt"
	"log/slog"
	"net/http"
	"sync"
	"time"

	"github.com/coder/websocket"

	v1 "conflua/gate/protocol/v1"
)

var (
	ErrInstanceOffline   = errors.New("instance offline")
	ErrMaxStreamsReached = errors.New("maximum concurrent streams reached")
	ErrStreamClosed      = errors.New("stream closed")
	ErrEarlyResponse     = errors.New("early response received")
)

type InstanceVerifier interface {
	HasActiveInstance(serverDeviceID string) bool
	AuthenticateOrRegister(serverDeviceID, secret string, autoRegister bool, maxInstances int) bool
}

type RegistryConfig struct {
	HeartbeatInterval      time.Duration
	HeartbeatTimeout       time.Duration
	MaxConcurrentStreams   int
	StreamWindowBytes      int
	AutoRegister           bool
	MaxRegisteredInstances int
}

type Registry struct {
	verifier       InstanceVerifier
	cfg            RegistryConfig
	onPairDecision func(serverDeviceID string, decision v1.PairDecisionPayload)

	mu          sync.RWMutex
	tunnels     map[string]*TunnelSession
	generations map[string]uint64
}

func NewRegistry(
	verifier InstanceVerifier,
	cfg RegistryConfig,
	onPairDecision func(serverDeviceID string, decision v1.PairDecisionPayload),
) *Registry {
	if cfg.HeartbeatInterval <= 0 {
		cfg.HeartbeatInterval = v1.HeartbeatInterval
	}
	if cfg.HeartbeatTimeout <= 0 {
		cfg.HeartbeatTimeout = v1.HeartbeatTimeout
	}
	if cfg.MaxConcurrentStreams <= 0 {
		cfg.MaxConcurrentStreams = v1.MaxConcurrentStreams
	}
	if cfg.StreamWindowBytes <= 0 {
		cfg.StreamWindowBytes = v1.StreamWindowBytes
	}
	return &Registry{
		verifier:       verifier,
		cfg:            cfg,
		onPairDecision: onPairDecision,
		tunnels:        make(map[string]*TunnelSession),
		generations:    make(map[string]uint64),
	}
}

func (r *Registry) SetPairDecisionHandler(fn func(serverDeviceID string, decision v1.PairDecisionPayload)) {
	r.mu.Lock()
	r.onPairDecision = fn
	r.mu.Unlock()
}

func (r *Registry) HasInstance(serverDeviceID string) bool {
	return r.verifier.HasActiveInstance(serverDeviceID)
}

func (r *Registry) Get(serverDeviceID string) *TunnelSession {
	r.mu.RLock()
	defer r.mu.RUnlock()
	return r.tunnels[serverDeviceID]
}

func (r *Registry) CloseAll() {
	r.mu.Lock()
	all := make([]*TunnelSession, 0, len(r.tunnels))
	for id, sess := range r.tunnels {
		all = append(all, sess)
		delete(r.tunnels, id)
	}
	r.mu.Unlock()
	for _, sess := range all {
		sess.Close(websocket.StatusGoingAway, "Gate shutting down")
	}
}

func (r *Registry) HandleTunnel(w http.ResponseWriter, req *http.Request) {
	conn, err := websocket.Accept(w, req, &websocket.AcceptOptions{
		InsecureSkipVerify: true,
	})
	if err != nil {
		return
	}
	conn.SetReadLimit(v1.MaxWSMessageSize)

	authCtx, cancelAuth := context.WithTimeout(req.Context(), r.cfg.HeartbeatTimeout)
	msgType, rawHello, err := conn.Read(authCtx)
	cancelAuth()
	if err != nil || msgType != websocket.MessageBinary {
		slog.Warn("tunnel handshake rejected", "remoteAddr", req.RemoteAddr, "reason", "missing_auth_hello", "err", err)
		_ = conn.Close(websocket.StatusPolicyViolation, "missing auth_hello")
		return
	}
	helloFrame, err := v1.DecodeFrame(rawHello)
	if err != nil || helloFrame.Type != v1.FrameAuthHello || helloFrame.StreamID != 0 {
		slog.Warn("tunnel handshake rejected", "remoteAddr", req.RemoteAddr, "reason", "invalid_auth_frame")
		r.rejectAuth(req.Context(), conn, "Expected auth.hello control frame")
		return
	}
	hello, err := v1.DecodeJSONPayload[v1.AuthHelloPayload](helloFrame)
	if err != nil || !r.verifier.AuthenticateOrRegister(hello.ServerDeviceID, hello.DeviceSecret, r.cfg.AutoRegister, r.cfg.MaxRegisteredInstances) {
		r.rejectAuth(req.Context(), conn, "Invalid instance credentials")
		return
	}

	r.mu.Lock()
	r.generations[hello.ServerDeviceID]++
	gen := r.generations[hello.ServerDeviceID]
	previous := r.tunnels[hello.ServerDeviceID]
	onPairDecision := r.onPairDecision
	session := newTunnelSession(hello.ServerDeviceID, gen, conn, r.cfg, onPairDecision)
	r.tunnels[hello.ServerDeviceID] = session
	r.mu.Unlock()

	if previous != nil {
		previous.Close(websocket.StatusCode(4001), "Superseded by new tunnel generation")
	}

	authOK, err := v1.EncodeJSONFrame(v1.FrameAuthOK, 0, v1.FlagFin, v1.AuthOKPayload{
		ServerDeviceID: hello.ServerDeviceID,
		Generation:     gen,
	})
	if err != nil {
		slog.Warn("tunnel auth_ok encode failed", "serverDeviceId", hello.ServerDeviceID, "generation", gen, "err", err)
		session.Close(websocket.StatusInternalError, "failed encoding auth_ok")
		r.removeIfMatch(hello.ServerDeviceID, session)
		return
	}
	if err := session.SendControl(req.Context(), authOK); err != nil {
		slog.Warn("tunnel auth_ok send failed", "serverDeviceId", hello.ServerDeviceID, "generation", gen, "err", err)
		session.Close(websocket.StatusInternalError, "failed sending auth_ok")
		r.removeIfMatch(hello.ServerDeviceID, session)
		return
	}

	slog.Info("tunnel connected",
		"serverDeviceId", hello.ServerDeviceID,
		"generation", gen,
		"remoteAddr", req.RemoteAddr,
		"replacedPrevious", previous != nil,
	)

	defer func() {
		session.Close(websocket.StatusNormalClosure, "session ended")
		r.removeIfMatch(hello.ServerDeviceID, session)
		slog.Info("tunnel disconnected", "serverDeviceId", hello.ServerDeviceID, "generation", gen)
	}()

	session.run(req.Context())
}

func (r *Registry) removeIfMatch(serverDeviceID string, session *TunnelSession) {
	r.mu.Lock()
	if r.tunnels[serverDeviceID] == session {
		delete(r.tunnels, serverDeviceID)
	}
	r.mu.Unlock()
}

func (r *Registry) rejectAuth(ctx context.Context, conn *websocket.Conn, message string) {
	errBytes, err := v1.EncodeJSONFrame(v1.FrameAuthError, 0, v1.FlagFin, v1.AuthErrorPayload{
		Code:  "auth_error",
		Error: message,
	})
	if err == nil {
		writeCtx, cancel := context.WithTimeout(ctx, r.cfg.HeartbeatTimeout)
		_ = conn.Write(writeCtx, websocket.MessageBinary, errBytes)
		cancel()
	}
	_ = conn.Close(websocket.StatusCode(4401), fmt.Sprintf("auth_error: %s", message))
}
