package registry

import (
	"context"
	"testing"
	"time"

	v1 "conflua/gate/protocol/v1"
)

func TestHandleFrameNonBlockingWhenControlChannelFull(t *testing.T) {
	sess := newTunnelSession("pc-full-01", 1, nil, RegistryConfig{
		MaxConcurrentStreams: 8,
		StreamWindowBytes:    v1.StreamWindowBytes,
	}, nil)

	// Fill controlCh to full capacity so any blocking SendControl would deadlock readLoop.
	for range cap(sess.controlCh) {
		sess.controlCh <- []byte("filler")
	}

	st, err := sess.OpenStream()
	if err != nil {
		t.Fatalf("open stream: %v", err)
	}
	st.SetGrantID("grant-revoke-me")

	done := make(chan struct{})
	go func() {
		defer close(done)
		sess.handleFrame(context.Background(), v1.Frame{
			Version: v1.Version,
			Type:    v1.FramePing,
			Flags:   v1.FlagFin,
			Payload: []byte("ping"),
		})
		revokeFrame, _ := v1.EncodeJSONFrame(v1.FrameGrantRevoked, 0, v1.FlagFin, v1.GrantRevokedPayload{
			GrantID: "grant-revoke-me",
		})
		decoded, _ := v1.DecodeFrame(revokeFrame)
		sess.handleFrame(context.Background(), decoded)
	}()

	select {
	case <-done:
	case <-time.After(500 * time.Millisecond):
		t.Fatal("handleFrame blocked when controlCh was full")
	}

	// Matching stream must still have been aborted by FrameGrantRevoked.
	msg, err := st.Next(context.Background())
	if err != nil || msg.Type != v1.FrameStreamReset || msg.Reset == nil || msg.Reset.Code != string(v1.CodeGrantRevoked) {
		t.Fatalf("expected stream aborted with grant_revoked, got msg=%+v err=%v", msg, err)
	}
}
