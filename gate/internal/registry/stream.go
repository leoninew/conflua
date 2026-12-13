package registry

import (
	"context"
	"sync"
	"sync/atomic"

	v1 "conflua/gate/protocol/v1"
)

type StreamMessage struct {
	Type    v1.FrameType
	Flags   uint16
	Payload []byte
	Reset   *v1.StreamResetPayload
}

const (
	defaultMaxStreamInbox = 1024
	maxRetainedInboxCap   = 256
)

type StreamHandle struct {
	ID      uint32
	session *TunnelSession

	grantID atomic.Pointer[string]

	mu        sync.Mutex
	cond      *sync.Cond
	closed    bool
	inbox     []StreamMessage
	inboxHead int
	maxInbox  int
	winCond   *sync.Cond
	winAvail  int
}

func newStreamHandle(id uint32, session *TunnelSession, initialWindow int) *StreamHandle {
	h := &StreamHandle{
		ID:       id,
		session:  session,
		maxInbox: defaultMaxStreamInbox,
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
	id := grantID
	h.grantID.Store(&id)
}

func (h *StreamHandle) GrantID() string {
	if p := h.grantID.Load(); p != nil {
		return *p
	}
	return ""
}

func (h *StreamHandle) inboxLenLocked() int {
	return len(h.inbox) - h.inboxHead
}

func (h *StreamHandle) popLocked() StreamMessage {
	msg := h.inbox[h.inboxHead]
	h.inbox[h.inboxHead] = StreamMessage{}
	h.inboxHead++
	if h.inboxHead == len(h.inbox) {
		if cap(h.inbox) > maxRetainedInboxCap {
			h.inbox = nil
		} else {
			h.inbox = h.inbox[:0]
		}
		h.inboxHead = 0
	} else if h.inboxHead >= 64 && h.inboxHead*2 >= len(h.inbox) {
		remaining := copy(h.inbox, h.inbox[h.inboxHead:])
		clear(h.inbox[remaining:])
		h.inbox = h.inbox[:remaining]
		h.inboxHead = 0
	}
	return msg
}

func (h *StreamHandle) push(msg StreamMessage) bool {
	h.mu.Lock()
	if h.closed {
		h.mu.Unlock()
		return true
	}
	limit := h.maxInbox
	if limit <= 0 {
		limit = defaultMaxStreamInbox
	}
	if h.inboxLenLocked() >= limit {
		clear(h.inbox)
		h.inbox = []StreamMessage{{
			Type:  v1.FrameStreamReset,
			Flags: v1.FlagFin,
			Reset: &v1.StreamResetPayload{
				Code:   string(v1.CodeUpstreamTimeout),
				Reason: "Stream inbox overflow",
			},
		}}
		h.inboxHead = 0
		h.closed = true
		h.cond.Broadcast()
		h.winCond.Broadcast()
		h.mu.Unlock()
		return false
	}
	h.inbox = append(h.inbox, msg)
	h.cond.Signal()
	h.winCond.Broadcast()
	h.mu.Unlock()
	return true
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
	if h.session != nil {
		h.session.removeStream(h.ID)
	}
	h.mu.Lock()
	h.closed = true
	clear(h.inbox)
	h.inbox = nil
	h.inboxHead = 0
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
	for h.inboxLenLocked() == 0 {
		if h.closed {
			return StreamMessage{}, ErrStreamClosed
		}
		if err := ctx.Err(); err != nil {
			return StreamMessage{}, err
		}
		h.cond.Wait()
	}
	return h.popLocked(), nil
}

func (h *StreamHandle) TryNext() (StreamMessage, bool) {
	h.mu.Lock()
	defer h.mu.Unlock()
	if h.inboxLenLocked() == 0 {
		return StreamMessage{}, false
	}
	return h.popLocked(), true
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
		if h.inboxLenLocked() > 0 {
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
