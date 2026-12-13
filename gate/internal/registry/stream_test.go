package registry

import (
	"bytes"
	"context"
	"testing"

	v1 "conflua/gate/protocol/v1"
)

func TestStreamHandleInboxResetAndPayloadGCRelease(t *testing.T) {
	h := newStreamHandle(1, nil, v1.StreamWindowBytes)

	// Push a small burst and drain via Next + TryNext.
	for i := range 5 {
		payload := bytes.Repeat([]byte{byte('a' + i)}, 1024)
		if !h.push(StreamMessage{
			Type:    v1.FrameHTTPRespBody,
			Flags:   v1.FlagNone,
			Payload: payload,
			Reset:   &v1.StreamResetPayload{Code: "test"},
		}) {
			t.Fatalf("unexpected push failure at %d", i)
		}
	}

	ctx := context.Background()
	for i := range 3 {
		msg, err := h.Next(ctx)
		if err != nil {
			t.Fatalf("Next %d: %v", i, err)
		}
		if len(msg.Payload) != 1024 || msg.Payload[0] != byte('a'+i) {
			t.Fatalf("unexpected message %d", i)
		}
		// Popped slot must be zeroed immediately so payload/reset references are released for GC.
		h.mu.Lock()
		if h.inbox[i].Payload != nil || h.inbox[i].Reset != nil {
			h.mu.Unlock()
			t.Fatalf("expected popped slot %d to be zeroed for GC", i)
		}
		h.mu.Unlock()
	}

	for i := 3; i < 5; i++ {
		msg, ok := h.TryNext()
		if !ok {
			t.Fatalf("TryNext %d returned false", i)
		}
		if len(msg.Payload) != 1024 || msg.Payload[0] != byte('a'+i) {
			t.Fatalf("unexpected message %d", i)
		}
	}

	// After draining to empty, inbox length and head must reset to 0 and entire backing array must be zeroed.
	h.mu.Lock()
	if len(h.inbox) != 0 || h.inboxHead != 0 {
		h.mu.Unlock()
		t.Fatalf("expected inbox reset after drain, got len=%d head=%d", len(h.inbox), h.inboxHead)
	}
	backing := h.inbox[:cap(h.inbox)]
	for i, slot := range backing {
		if slot.Payload != nil || slot.Reset != nil {
			h.mu.Unlock()
			t.Fatalf("backing slot %d still retains references after drain: %+v", i, slot)
		}
	}
	h.mu.Unlock()

	// Sustained push/pop cycles must reuse backing array without unbounded growth.
	for i := range 1000 {
		if !h.push(StreamMessage{Type: v1.FrameWSMsg, Payload: []byte("tick")}) {
			t.Fatalf("push %d failed", i)
		}
		if _, ok := h.TryNext(); !ok {
			t.Fatalf("TryNext %d failed", i)
		}
	}
	h.mu.Lock()
	if cap(h.inbox) > maxRetainedInboxCap {
		h.mu.Unlock()
		t.Fatalf("expected bounded inbox cap after steady-state drain, got cap=%d", cap(h.inbox))
	}
	h.mu.Unlock()

	// Burst exceeding maxRetainedInboxCap releases oversized backing slice on drain.
	burst := maxRetainedInboxCap + 64
	for i := range burst {
		if !h.push(StreamMessage{Type: v1.FrameWSMsg, Payload: []byte("burst")}) {
			t.Fatalf("burst push %d failed", i)
		}
	}
	for i := range burst {
		if _, ok := h.TryNext(); !ok {
			t.Fatalf("burst TryNext %d failed", i)
		}
	}
	h.mu.Lock()
	if h.inbox != nil || h.inboxHead != 0 {
		h.mu.Unlock()
		t.Fatalf("expected oversized inbox slice released on drain, got cap=%d head=%d", cap(h.inbox), h.inboxHead)
	}
	h.mu.Unlock()
}

func TestStreamHandleInboxOverflowAbortsStream(t *testing.T) {
	h := newStreamHandle(7, nil, v1.StreamWindowBytes)
	h.maxInbox = 4

	for i := range 4 {
		if !h.push(StreamMessage{Type: v1.FrameHTTPRespBody, Payload: []byte("chunk")}) {
			t.Fatalf("expected push %d within limit to succeed", i)
		}
	}
	if h.push(StreamMessage{Type: v1.FrameHTTPRespBody, Payload: []byte("overflow")}) {
		t.Fatal("expected push beyond maxInbox to return false")
	}

	msg, err := h.Next(context.Background())
	if err != nil {
		t.Fatalf("expected reset message after overflow, got err=%v", err)
	}
	if msg.Type != v1.FrameStreamReset || msg.Reset == nil || msg.Reset.Code != string(v1.CodeUpstreamTimeout) {
		t.Fatalf("unexpected overflow reset message: %+v", msg)
	}
	if _, err := h.Next(context.Background()); err != ErrStreamClosed {
		t.Fatalf("expected ErrStreamClosed after draining overflow reset, got %v", err)
	}
}
