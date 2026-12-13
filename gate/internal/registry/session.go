package registry

import (
	"context"
	"log/slog"
	"sync"
	"sync/atomic"
	"time"

	"github.com/coder/websocket"

	v1 "conflua/gate/protocol/v1"
)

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

	rpcMu             sync.Mutex
	pendingAccess     map[string]chan v1.AccessResultPayload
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
	s.rpcMu.Lock()
	clear(s.pendingAccess)
	clear(s.pendingChallenges)
	clear(s.pendingExchanges)
	s.rpcMu.Unlock()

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

func (s *TunnelSession) trySendControl(frameBytes []byte) bool {
	select {
	case <-s.done:
		return false
	default:
	}
	select {
	case <-s.done:
		return false
	case s.controlCh <- frameBytes:
		return true
	default:
		return false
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

func (s *TunnelSession) trySendData(frameBytes []byte) bool {
	select {
	case <-s.done:
		return false
	default:
	}
	select {
	case <-s.done:
		return false
	case s.dataCh <- frameBytes:
		return true
	default:
		return false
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

func doControlRPC[Resp any](
	s *TunnelSession,
	ctx context.Context,
	pending map[string]chan Resp,
	frameType v1.FrameType,
	buildPayload func(reqID string) any,
) (Resp, error) {
	var zero Resp
	reqID := v1.NewRequestID()
	ch := make(chan Resp, 1)

	s.rpcMu.Lock()
	select {
	case <-s.done:
		s.rpcMu.Unlock()
		return zero, ErrInstanceOffline
	default:
	}
	pending[reqID] = ch
	s.rpcMu.Unlock()

	defer func() {
		s.rpcMu.Lock()
		delete(pending, reqID)
		s.rpcMu.Unlock()
	}()

	frameBytes, err := v1.EncodeJSONFrame(frameType, 0, v1.FlagFin, buildPayload(reqID))
	if err != nil {
		return zero, err
	}
	if err := s.SendControl(ctx, frameBytes); err != nil {
		return zero, err
	}
	select {
	case <-s.done:
		return zero, ErrInstanceOffline
	case <-ctx.Done():
		return zero, ctx.Err()
	case res := <-ch:
		return res, nil
	}
}

func dispatchControlRPC[Resp any](
	s *TunnelSession,
	pending map[string]chan Resp,
	frame v1.Frame,
	requestID func(Resp) string,
) {
	res, err := v1.DecodeJSONPayload[Resp](frame)
	if err != nil {
		return
	}
	reqID := requestID(res)
	if reqID == "" {
		return
	}
	s.rpcMu.Lock()
	ch := pending[reqID]
	s.rpcMu.Unlock()
	if ch != nil {
		select {
		case ch <- res:
		default:
		}
	}
}

func (s *TunnelSession) CheckAccess(ctx context.Context, token string) (v1.AccessResultPayload, error) {
	return doControlRPC(s, ctx, s.pendingAccess, v1.FrameAccessCheck, func(reqID string) any {
		return v1.AccessCheckPayload{
			RequestID:  reqID,
			GrantToken: token,
		}
	})
}

func (s *TunnelSession) RequestDeviceAuthChallenge(
	ctx context.Context,
	clientDeviceID string,
	accessMode string,
) (v1.DeviceAuthChallengeResultPayload, error) {
	return doControlRPC(s, ctx, s.pendingChallenges, v1.FrameDeviceAuthChallenge, func(reqID string) any {
		return v1.DeviceAuthChallengePayload{
			RequestID:      reqID,
			ClientDeviceID: clientDeviceID,
			AccessMode:     accessMode,
		}
	})
}

func (s *TunnelSession) RequestDeviceAuthExchange(
	ctx context.Context,
	challengeID string,
	clientDeviceID string,
	signature string,
	accessMode string,
) (v1.DeviceAuthExchangeResultPayload, error) {
	return doControlRPC(s, ctx, s.pendingExchanges, v1.FrameDeviceAuthExchange, func(reqID string) any {
		return v1.DeviceAuthExchangePayload{
			RequestID:      reqID,
			ChallengeID:    challengeID,
			ClientDeviceID: clientDeviceID,
			Signature:      signature,
			AccessMode:     accessMode,
		}
	})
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

			pingBytes, err := v1.EncodeFrame(v1.FramePing, 0, v1.FlagFin, nil)
			if err != nil {
				slog.Warn("tunnel ping encode failed", "serverDeviceId", s.ServerDeviceID, "generation", s.Generation, "err", err)
				return
			}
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
		pongBytes, err := v1.EncodeFrame(v1.FramePong, 0, v1.FlagFin, frame.Payload)
		if err != nil {
			slog.Warn("tunnel pong encode failed", "serverDeviceId", s.ServerDeviceID, "err", err)
			return
		}
		if !s.trySendControl(pongBytes) {
			slog.Warn("tunnel control channel full; dropping pong", "serverDeviceId", s.ServerDeviceID)
		}

	case v1.FramePong:
		s.pongMu.Lock()
		ch := s.pongCh
		s.pongCh = nil
		s.pongMu.Unlock()
		if ch != nil {
			close(ch)
		}

	case v1.FrameAccessResult:
		dispatchControlRPC(s, s.pendingAccess, frame, func(r v1.AccessResultPayload) string {
			return r.RequestID
		})

	case v1.FrameDeviceAuthChallengeResult:
		dispatchControlRPC(s, s.pendingChallenges, frame, func(r v1.DeviceAuthChallengeResultPayload) string {
			return r.RequestID
		})

	case v1.FrameDeviceAuthExchangeResult:
		dispatchControlRPC(s, s.pendingExchanges, frame, func(r v1.DeviceAuthExchangeResultPayload) string {
			return r.RequestID
		})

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
		ack, err := v1.EncodeJSONFrame(v1.FrameGrantRevokedAck, 0, v1.FlagFin, v1.GrantRevokedAckPayload{
			GrantID: payload.GrantID,
		})
		if err != nil {
			slog.Warn("tunnel grant_revoked_ack encode failed", "serverDeviceId", s.ServerDeviceID, "grantId", payload.GrantID, "err", err)
			return
		}
		if !s.trySendControl(ack) {
			slog.Warn("tunnel control channel full; dropping grant_revoked_ack", "serverDeviceId", s.ServerDeviceID, "grantId", payload.GrantID)
		}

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
		pushMsg := func(msg StreamMessage) {
			if !st.push(msg) {
				s.removeStream(frame.StreamID)
				slog.Warn("tunnel stream aborted on inbox overflow", "serverDeviceId", s.ServerDeviceID, "streamId", frame.StreamID)
				if resetBytes, err := v1.EncodeJSONFrame(v1.FrameStreamReset, frame.StreamID, v1.FlagFin, v1.StreamResetPayload{
					Code:   string(v1.CodeUpstreamTimeout),
					Reason: "Stream inbox overflow",
				}); err == nil {
					_ = s.trySendData(resetBytes)
				}
			}
		}
		switch frame.Type {
		case v1.FrameHTTPRespHead:
			if head, err := v1.DecodeJSONPayload[v1.HTTPRespHeadPayload](frame); err == nil {
				st.SetGrantID(head.GrantID)
			}
			pushMsg(StreamMessage{Type: frame.Type, Flags: frame.Flags, Payload: frame.Payload})
		case v1.FrameWSOpened:
			if opened, err := v1.DecodeJSONPayload[v1.WSOpenedPayload](frame); err == nil {
				st.SetGrantID(opened.GrantID)
			}
			pushMsg(StreamMessage{Type: frame.Type, Flags: frame.Flags, Payload: frame.Payload})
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
			pushMsg(StreamMessage{Type: frame.Type, Flags: frame.Flags, Payload: frame.Payload})
		}
	}
}
