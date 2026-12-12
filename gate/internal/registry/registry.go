package registry

import (
	"context"
	"crypto/rand"
	"encoding/hex"
	"errors"
	"fmt"
	"log/slog"
	"net/http"
	"sync"
	"sync/atomic"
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
	VerifySecret(serverDeviceID, secret string) bool
	AuthenticateOrRegister(serverDeviceID, secret string, autoRegister bool, maxInstances int) bool
}

type RegistryConfig struct {
	HeartbeatInterval      time.Duration
	HeartbeatTimeout       time.Duration
	UpstreamTimeout        time.Duration
	MaxConcurrentStreams   int
	StreamWindowBytes      int
	AutoRegister           bool
	MaxRegisteredInstances int
}

type StreamMessage struct {
	Type    v1.FrameType
	Flags   uint16
	Payload []byte
	Reset   *v1.StreamResetPayload
}

type StreamHandle struct {
	ID      uint32
	session *TunnelSession

	mu       sync.Mutex
	cond     *sync.Cond
	closed   bool
	grantID  string
	window   int
	inbox    []StreamMessage
	winCond  *sync.Cond
	winAvail int
}

func newStreamHandle(id uint32, session *TunnelSession, initialWindow int) *StreamHandle {
	h := &StreamHandle{
		ID:       id,
		session:  session,
		winAvail: initialWindow,
	}
	h.cond = sync.NewCond(&h.mu)
	h.winCond = sync.NewCond(&h.mu)
	return h
}

func (h *StreamHandle) SetGrantID(grantID string) {
	if grantID == "" {
		return
	}
	h.mu.Lock()
	h.grantID = grantID
	h.mu.Unlock()
}

func (h *StreamHandle) GrantID() string {
	h.mu.Lock()
	defer h.mu.Unlock()
	return h.grantID
}

func (h *StreamHandle) push(msg StreamMessage) {
	h.mu.Lock()
	if h.closed {
		h.mu.Unlock()
		return
	}
	h.inbox = append(h.inbox, msg)
	h.cond.Signal()
	h.winCond.Broadcast()
	h.mu.Unlock()
}

func (h *StreamHandle) abort(code, reason string) {
	h.mu.Lock()
	if !h.closed {
		h.inbox = append(h.inbox, StreamMessage{
			Type:  v1.FrameStreamReset,
			Flags: v1.FlagFin,
			Reset: &v1.StreamResetPayload{Code: code, Reason: reason},
		})
	}
	h.closed = true
	h.cond.Broadcast()
	h.winCond.Broadcast()
	h.mu.Unlock()
}

func (h *StreamHandle) Close() {
	h.session.removeStream(h.ID)
	h.mu.Lock()
	h.closed = true
	h.cond.Broadcast()
	h.winCond.Broadcast()
	h.mu.Unlock()
}

func (h *StreamHandle) Next(ctx context.Context) (StreamMessage, error) {
	stop := context.AfterFunc(ctx, func() {
		h.mu.Lock()
		h.cond.Broadcast()
		h.mu.Unlock()
	})
	defer stop()

	h.mu.Lock()
	defer h.mu.Unlock()
	for len(h.inbox) == 0 {
		if h.closed {
			return StreamMessage{}, ErrStreamClosed
		}
		if err := ctx.Err(); err != nil {
			return StreamMessage{}, err
		}
		h.cond.Wait()
	}
	msg := h.inbox[0]
	h.inbox[0] = StreamMessage{}
	h.inbox = h.inbox[1:]
	return msg, nil
}

func (h *StreamHandle) TryNext() (StreamMessage, bool) {
	h.mu.Lock()
	defer h.mu.Unlock()
	if len(h.inbox) == 0 {
		return StreamMessage{}, false
	}
	msg := h.inbox[0]
	h.inbox[0] = StreamMessage{}
	h.inbox = h.inbox[1:]
	return msg, true
}

func (h *StreamHandle) ReplenishWindow(delta int) {
	if delta <= 0 {
		return
	}
	h.mu.Lock()
	if !h.closed {
		h.winAvail += delta
		h.winCond.Broadcast()
	}
	h.mu.Unlock()
}

func (h *StreamHandle) AcquireWindow(ctx context.Context, amount int) error {
	if amount <= 0 {
		return nil
	}
	stop := context.AfterFunc(ctx, func() {
		h.mu.Lock()
		h.winCond.Broadcast()
		h.mu.Unlock()
	})
	defer stop()

	h.mu.Lock()
	defer h.mu.Unlock()
	for {
		if h.closed {
			return ErrStreamClosed
		}
		if len(h.inbox) > 0 {
			return ErrEarlyResponse
		}
		if h.winAvail >= amount {
			h.winAvail -= amount
			return nil
		}
		if err := ctx.Err(); err != nil {
			return err
		}
		h.winCond.Wait()
	}
}

func (h *StreamHandle) SendData(ctx context.Context, frameBytes []byte) error {
	return h.session.SendData(ctx, frameBytes)
}

type TunnelSession struct {
	ServerDeviceID string
	Generation     uint64
	conn           *websocket.Conn
	cfg            RegistryConfig

	onPairDecision func(serverDeviceID string, decision v1.PairDecisionPayload)

	controlCh chan []byte
	dataCh    chan []byte
	done      chan struct{}
	closeOnce sync.Once

	streamsMu    sync.Mutex
	streams      map[uint32]*StreamHandle
	nextStreamID atomic.Uint32

	accessMu      sync.Mutex
	pendingAccess map[string]chan v1.AccessResultPayload

	deviceAuthMu      sync.Mutex
	pendingChallenges map[string]chan v1.DeviceAuthChallengeResultPayload
	pendingExchanges  map[string]chan v1.DeviceAuthExchangeResultPayload

	pongMu sync.Mutex
	pongCh chan struct{}
}

func newTunnelSession(
	serverDeviceID string,
	generation uint64,
	conn *websocket.Conn,
	cfg RegistryConfig,
	onPairDecision func(string, v1.PairDecisionPayload),
) *TunnelSession {
	return &TunnelSession{
		ServerDeviceID:    serverDeviceID,
		Generation:        generation,
		conn:              conn,
		cfg:               cfg,
		onPairDecision:    onPairDecision,
		controlCh:         make(chan []byte, 256),
		dataCh:            make(chan []byte, 1024),
		done:              make(chan struct{}),
		streams:           make(map[uint32]*StreamHandle),
		pendingAccess:     make(map[string]chan v1.AccessResultPayload),
		pendingChallenges: make(map[string]chan v1.DeviceAuthChallengeResultPayload),
		pendingExchanges:  make(map[string]chan v1.DeviceAuthExchangeResultPayload),
	}
}

func (s *TunnelSession) Done() <-chan struct{} {
	return s.done
}

func (s *TunnelSession) Close(code websocket.StatusCode, reason string) {
	s.closeOnce.Do(func() {
		close(s.done)
		s.failPending()
		go func() {
			_ = s.conn.Close(code, reason)
		}()
	})
}

func (s *TunnelSession) failPending() {
	s.accessMu.Lock()
	clear(s.pendingAccess)
	s.accessMu.Unlock()

	s.deviceAuthMu.Lock()
	clear(s.pendingChallenges)
	clear(s.pendingExchanges)
	s.deviceAuthMu.Unlock()

	s.streamsMu.Lock()
	all := make([]*StreamHandle, 0, len(s.streams))
	for _, st := range s.streams {
		all = append(all, st)
	}
	s.streams = make(map[uint32]*StreamHandle)
	s.streamsMu.Unlock()

	for _, st := range all {
		st.abort(string(v1.CodeDeviceOffline), "Tunnel disconnected")
	}
}

func (s *TunnelSession) SendControl(ctx context.Context, frameBytes []byte) error {
	select {
	case <-s.done:
		return ErrInstanceOffline
	case <-ctx.Done():
		return ctx.Err()
	case s.controlCh <- frameBytes:
		return nil
	}
}

func (s *TunnelSession) SendData(ctx context.Context, frameBytes []byte) error {
	select {
	case <-s.done:
		return ErrInstanceOffline
	case <-ctx.Done():
		return ctx.Err()
	case s.dataCh <- frameBytes:
		return nil
	}
}

func (s *TunnelSession) OpenStream() (*StreamHandle, error) {
	s.streamsMu.Lock()
	defer s.streamsMu.Unlock()
	select {
	case <-s.done:
		return nil, ErrInstanceOffline
	default:
	}
	if len(s.streams) >= s.cfg.MaxConcurrentStreams {
		return nil, ErrMaxStreamsReached
	}
	var id uint32
	for {
		id = s.nextStreamID.Add(1)
		if id != 0 && s.streams[id] == nil {
			break
		}
	}
	handle := newStreamHandle(id, s, s.cfg.StreamWindowBytes)
	s.streams[id] = handle
	return handle, nil
}

func (s *TunnelSession) removeStream(id uint32) {
	s.streamsMu.Lock()
	delete(s.streams, id)
	s.streamsMu.Unlock()
}

func (s *TunnelSession) CheckAccess(ctx context.Context, token string) (v1.AccessResultPayload, error) {
	var raw [12]byte
	_, _ = rand.Read(raw[:])
	reqID := "req-" + hex.EncodeToString(raw[:])
	ch := make(chan v1.AccessResultPayload, 1)

	s.accessMu.Lock()
	select {
	case <-s.done:
		s.accessMu.Unlock()
		return v1.AccessResultPayload{}, ErrInstanceOffline
	default:
	}
	s.pendingAccess[reqID] = ch
	s.accessMu.Unlock()

	defer func() {
		s.accessMu.Lock()
		delete(s.pendingAccess, reqID)
		s.accessMu.Unlock()
	}()

	frameBytes, err := v1.EncodeJSONFrame(v1.FrameAccessCheck, 0, v1.FlagFin, v1.AccessCheckPayload{
		RequestID:  reqID,
		GrantToken: token,
	})
	if err != nil {
		return v1.AccessResultPayload{}, err
	}
	if err := s.SendControl(ctx, frameBytes); err != nil {
		return v1.AccessResultPayload{}, err
	}
	select {
	case <-s.done:
		return v1.AccessResultPayload{}, ErrInstanceOffline
	case <-ctx.Done():
		return v1.AccessResultPayload{}, ctx.Err()
	case res := <-ch:
		return res, nil
	}
}

func (s *TunnelSession) RequestDeviceAuthChallenge(
	ctx context.Context,
	clientDeviceID string,
	accessMode string,
) (v1.DeviceAuthChallengeResultPayload, error) {
	reqID := v1.NewRequestID()
	ch := make(chan v1.DeviceAuthChallengeResultPayload, 1)

	s.deviceAuthMu.Lock()
	select {
	case <-s.done:
		s.deviceAuthMu.Unlock()
		return v1.DeviceAuthChallengeResultPayload{}, ErrInstanceOffline
	default:
	}
	s.pendingChallenges[reqID] = ch
	s.deviceAuthMu.Unlock()

	defer func() {
		s.deviceAuthMu.Lock()
		delete(s.pendingChallenges, reqID)
		s.deviceAuthMu.Unlock()
	}()

	frameBytes, err := v1.EncodeJSONFrame(v1.FrameDeviceAuthChallenge, 0, v1.FlagFin, v1.DeviceAuthChallengePayload{
		RequestID:      reqID,
		ClientDeviceID: clientDeviceID,
		AccessMode:     accessMode,
	})
	if err != nil {
		return v1.DeviceAuthChallengeResultPayload{}, err
	}
	if err := s.SendControl(ctx, frameBytes); err != nil {
		return v1.DeviceAuthChallengeResultPayload{}, err
	}
	select {
	case <-s.done:
		return v1.DeviceAuthChallengeResultPayload{}, ErrInstanceOffline
	case <-ctx.Done():
		return v1.DeviceAuthChallengeResultPayload{}, ctx.Err()
	case res := <-ch:
		return res, nil
	}
}

func (s *TunnelSession) RequestDeviceAuthExchange(
	ctx context.Context,
	challengeID string,
	clientDeviceID string,
	signature string,
	accessMode string,
) (v1.DeviceAuthExchangeResultPayload, error) {
	reqID := v1.NewRequestID()
	ch := make(chan v1.DeviceAuthExchangeResultPayload, 1)

	s.deviceAuthMu.Lock()
	select {
	case <-s.done:
		s.deviceAuthMu.Unlock()
		return v1.DeviceAuthExchangeResultPayload{}, ErrInstanceOffline
	default:
	}
	s.pendingExchanges[reqID] = ch
	s.deviceAuthMu.Unlock()

	defer func() {
		s.deviceAuthMu.Lock()
		delete(s.pendingExchanges, reqID)
		s.deviceAuthMu.Unlock()
	}()

	frameBytes, err := v1.EncodeJSONFrame(v1.FrameDeviceAuthExchange, 0, v1.FlagFin, v1.DeviceAuthExchangePayload{
		RequestID:      reqID,
		ChallengeID:    challengeID,
		ClientDeviceID: clientDeviceID,
		Signature:      signature,
		AccessMode:     accessMode,
	})
	if err != nil {
		return v1.DeviceAuthExchangeResultPayload{}, err
	}
	if err := s.SendControl(ctx, frameBytes); err != nil {
		return v1.DeviceAuthExchangeResultPayload{}, err
	}
	select {
	case <-s.done:
		return v1.DeviceAuthExchangeResultPayload{}, ErrInstanceOffline
	case <-ctx.Done():
		return v1.DeviceAuthExchangeResultPayload{}, ctx.Err()
	case res := <-ch:
		return res, nil
	}
}

func (s *TunnelSession) SendPairRequest(ctx context.Context, req v1.PairRequestPayload) error {
	frameBytes, err := v1.EncodeJSONFrame(v1.FramePairRequest, 0, v1.FlagFin, req)
	if err != nil {
		return err
	}
	return s.SendControl(ctx, frameBytes)
}

func (s *TunnelSession) run(ctx context.Context) {
	var wg sync.WaitGroup
	wg.Add(3)
	go func() {
		defer wg.Done()
		s.writeLoop(ctx)
	}()
	go func() {
		defer wg.Done()
		s.heartbeatLoop(ctx)
	}()
	go func() {
		defer wg.Done()
		s.readLoop(ctx)
	}()
	wg.Wait()
}

func (s *TunnelSession) writeLoop(ctx context.Context) {
	defer s.Close(websocket.StatusNormalClosure, "writer stopped")
	for {
		// Control frames (streamId == 0) strictly preempt data frames.
		select {
		case <-s.done:
			return
		case <-ctx.Done():
			return
		case frameBytes := <-s.controlCh:
			if err := s.writeRaw(ctx, frameBytes); err != nil {
				return
			}
		default:
			select {
			case <-s.done:
				return
			case <-ctx.Done():
				return
			case frameBytes := <-s.controlCh:
				if err := s.writeRaw(ctx, frameBytes); err != nil {
					return
				}
			case frameBytes := <-s.dataCh:
				if err := s.writeRaw(ctx, frameBytes); err != nil {
					return
				}
			}
		}
	}
}

func (s *TunnelSession) writeRaw(ctx context.Context, frameBytes []byte) error {
	writeCtx, cancel := context.WithTimeout(ctx, s.cfg.HeartbeatTimeout)
	defer cancel()
	return s.conn.Write(writeCtx, websocket.MessageBinary, frameBytes)
}

func (s *TunnelSession) heartbeatLoop(ctx context.Context) {
	ticker := time.NewTicker(s.cfg.HeartbeatInterval)
	defer ticker.Stop()
	for {
		select {
		case <-s.done:
			return
		case <-ctx.Done():
			return
		case <-ticker.C:
			pongWait := make(chan struct{})
			s.pongMu.Lock()
			s.pongCh = pongWait
			s.pongMu.Unlock()

			pingBytes, _ := v1.EncodeFrame(v1.FramePing, 0, v1.FlagFin, nil)
			if err := s.SendControl(ctx, pingBytes); err != nil {
				return
			}
			timer := time.NewTimer(s.cfg.HeartbeatTimeout)
			select {
			case <-s.done:
				timer.Stop()
				return
			case <-ctx.Done():
				timer.Stop()
				return
			case <-pongWait:
				timer.Stop()
			case <-timer.C:
				slog.Warn("tunnel heartbeat timeout", "serverDeviceId", s.ServerDeviceID, "generation", s.Generation)
				s.Close(websocket.StatusGoingAway, "heartbeat timeout")
				return
			}
		}
	}
}

func (s *TunnelSession) readLoop(ctx context.Context) {
	defer s.Close(websocket.StatusNormalClosure, "reader closed")
	for {
		msgType, raw, err := s.conn.Read(ctx)
		if err != nil {
			return
		}
		if msgType != websocket.MessageBinary {
			continue
		}
		frame, err := v1.DecodeFrame(raw)
		if err != nil {
			continue
		}
		s.handleFrame(ctx, frame)
	}
}

func (s *TunnelSession) handleFrame(ctx context.Context, frame v1.Frame) {
	switch frame.Type {
	case v1.FramePing:
		pongBytes, _ := v1.EncodeFrame(v1.FramePong, 0, v1.FlagFin, frame.Payload)
		_ = s.SendControl(ctx, pongBytes)

	case v1.FramePong:
		s.pongMu.Lock()
		ch := s.pongCh
		s.pongCh = nil
		s.pongMu.Unlock()
		if ch != nil {
			close(ch)
		}

	case v1.FrameAccessResult:
		res, err := v1.DecodeJSONPayload[v1.AccessResultPayload](frame)
		if err != nil || res.RequestID == "" {
			return
		}
		s.accessMu.Lock()
		ch := s.pendingAccess[res.RequestID]
		s.accessMu.Unlock()
		if ch != nil {
			select {
			case ch <- res:
			default:
			}
		}

	case v1.FrameDeviceAuthChallengeResult:
		res, err := v1.DecodeJSONPayload[v1.DeviceAuthChallengeResultPayload](frame)
		if err != nil || res.RequestID == "" {
			return
		}
		s.deviceAuthMu.Lock()
		ch := s.pendingChallenges[res.RequestID]
		s.deviceAuthMu.Unlock()
		if ch != nil {
			select {
			case ch <- res:
			default:
			}
		}

	case v1.FrameDeviceAuthExchangeResult:
		res, err := v1.DecodeJSONPayload[v1.DeviceAuthExchangeResultPayload](frame)
		if err != nil || res.RequestID == "" {
			return
		}
		s.deviceAuthMu.Lock()
		ch := s.pendingExchanges[res.RequestID]
		s.deviceAuthMu.Unlock()
		if ch != nil {
			select {
			case ch <- res:
			default:
			}
		}

	case v1.FramePairDecision:
		decision, err := v1.DecodeJSONPayload[v1.PairDecisionPayload](frame)
		if err != nil || decision.RequestID == "" {
			return
		}
		if s.onPairDecision != nil {
			s.onPairDecision(s.ServerDeviceID, decision)
		}

	case v1.FrameGrantRevoked:
		payload, err := v1.DecodeJSONPayload[v1.GrantRevokedPayload](frame)
		if err != nil || payload.GrantID == "" {
			return
		}
		s.streamsMu.Lock()
		var matched []*StreamHandle
		for id, st := range s.streams {
			if st.GrantID() == payload.GrantID {
				matched = append(matched, st)
				delete(s.streams, id)
			}
		}
		s.streamsMu.Unlock()
		for _, st := range matched {
			st.abort(string(v1.CodeGrantRevoked), "Device authorization revoked")
		}
		slog.Info("tunnel grant revoked", "serverDeviceId", s.ServerDeviceID, "grantId", payload.GrantID, "closedStreams", len(matched))
		ack, _ := v1.EncodeJSONFrame(v1.FrameGrantRevokedAck, 0, v1.FlagFin, v1.GrantRevokedAckPayload{
			GrantID: payload.GrantID,
		})
		_ = s.SendControl(ctx, ack)

	case v1.FrameStreamWindow:
		payload, err := v1.DecodeJSONPayload[v1.StreamWindowPayload](frame)
		if err != nil || payload.DeltaBytes <= 0 {
			return
		}
		s.streamsMu.Lock()
		st := s.streams[frame.StreamID]
		s.streamsMu.Unlock()
		if st != nil {
			st.ReplenishWindow(payload.DeltaBytes)
		}

	default:
		if frame.StreamID == 0 {
			return
		}
		s.streamsMu.Lock()
		st := s.streams[frame.StreamID]
		s.streamsMu.Unlock()
		if st == nil {
			return
		}
		switch frame.Type {
		case v1.FrameHTTPRespHead:
			if head, err := v1.DecodeJSONPayload[v1.HTTPRespHeadPayload](frame); err == nil {
				st.SetGrantID(head.GrantID)
			}
			st.push(StreamMessage{Type: frame.Type, Flags: frame.Flags, Payload: frame.Payload})
		case v1.FrameWSOpened:
			if opened, err := v1.DecodeJSONPayload[v1.WSOpenedPayload](frame); err == nil {
				st.SetGrantID(opened.GrantID)
			}
			st.push(StreamMessage{Type: frame.Type, Flags: frame.Flags, Payload: frame.Payload})
		case v1.FrameStreamReset:
			var reset v1.StreamResetPayload
			if payload, err := v1.DecodeJSONPayload[v1.StreamResetPayload](frame); err == nil {
				reset = payload
			} else {
				reset = v1.StreamResetPayload{Code: string(v1.CodeUpstreamTimeout)}
			}
			s.removeStream(frame.StreamID)
			st.abort(reset.Code, reset.Reason)
		case v1.FrameHTTPRespBody, v1.FrameWSMsg, v1.FrameWSClose:
			st.push(StreamMessage{Type: frame.Type, Flags: frame.Flags, Payload: frame.Payload})
		}
	}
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
	if cfg.UpstreamTimeout <= 0 {
		cfg.UpstreamTimeout = 30 * time.Second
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

func (r *Registry) HasInstance(serverDeviceID string) bool {
	return r.verifier.HasActiveInstance(serverDeviceID)
}

func (r *Registry) Get(serverDeviceID string) *TunnelSession {
	r.mu.RLock()
	defer r.mu.RUnlock()
	return r.tunnels[serverDeviceID]
}

func (r *Registry) Generation(serverDeviceID string) uint64 {
	r.mu.RLock()
	defer r.mu.RUnlock()
	return r.generations[serverDeviceID]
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
	session := newTunnelSession(hello.ServerDeviceID, gen, conn, r.cfg, r.onPairDecision)
	r.tunnels[hello.ServerDeviceID] = session
	r.mu.Unlock()

	if previous != nil {
		previous.Close(websocket.StatusCode(4001), "Superseded by new tunnel generation")
	}

	authOK, _ := v1.EncodeJSONFrame(v1.FrameAuthOK, 0, v1.FlagFin, v1.AuthOKPayload{
		ServerDeviceID: hello.ServerDeviceID,
		Generation:     gen,
	})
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
	errBytes, _ := v1.EncodeJSONFrame(v1.FrameAuthError, 0, v1.FlagFin, v1.AuthErrorPayload{
		Code:  "auth_error",
		Error: message,
	})
	writeCtx, cancel := context.WithTimeout(ctx, r.cfg.HeartbeatTimeout)
	_ = conn.Write(writeCtx, websocket.MessageBinary, errBytes)
	cancel()
	_ = conn.Close(websocket.StatusCode(4401), fmt.Sprintf("auth_error: %s", message))
}
