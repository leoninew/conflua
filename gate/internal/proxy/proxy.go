package proxy

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"log/slog"
	"net/http"
	"net/url"
	"strings"
	"sync"
	"time"

	"github.com/coder/websocket"

	"conflua/gate/internal/config"
	"conflua/gate/internal/registry"
	v1 "conflua/gate/protocol/v1"
)

const cleanupSendTimeout = 2 * time.Second

func sendStreamReset(tunnel *registry.TunnelSession, streamID uint32, code v1.ErrorCode, reason string) {
	resetBytes, err := v1.EncodeJSONFrame(v1.FrameStreamReset, streamID, v1.FlagFin, v1.StreamResetPayload{
		Code:   string(code),
		Reason: reason,
	})
	if err != nil {
		return
	}
	ctx, cancel := context.WithTimeout(context.Background(), cleanupSendTimeout)
	defer cancel()
	_ = tunnel.SendData(ctx, resetBytes)
}

func sendWSClose(tunnel *registry.TunnelSession, streamID uint32, code int, reason string) {
	closeBytes, err := v1.EncodeJSONFrame(v1.FrameWSClose, streamID, v1.FlagFin, v1.WSClosePayload{
		Code:   code,
		Reason: reason,
	})
	if err != nil {
		return
	}
	ctx, cancel := context.WithTimeout(context.Background(), cleanupSendTimeout)
	defer cancel()
	_ = tunnel.SendData(ctx, closeBytes)
}

func resetCodeOf(msg registry.StreamMessage) v1.ErrorCode {
	if msg.Reset != nil && msg.Reset.Code != "" {
		return v1.ErrorCode(msg.Reset.Code)
	}
	return v1.CodeGrantRevoked
}

type Handler struct {
	cfg      *config.Config
	registry *registry.Registry
}

func NewHandler(cfg *config.Config, reg *registry.Registry) *Handler {
	return &Handler{
		cfg:      cfg,
		registry: reg,
	}
}

func IsWebSocketUpgrade(r *http.Request) bool {
	if !strings.EqualFold(r.Header.Get("Upgrade"), "websocket") {
		return false
	}
	for _, part := range strings.Split(r.Header.Get("Connection"), ",") {
		if strings.EqualFold(strings.TrimSpace(part), "upgrade") {
			return true
		}
	}
	return false
}

func HasUnsafePath(r *http.Request) bool {
	rawPath := rawRequestPath(r)
	lowerRaw := strings.ToLower(rawPath)
	if strings.Contains(lowerRaw, "%2f") ||
		strings.Contains(lowerRaw, "%5c") ||
		strings.Contains(lowerRaw, "%00") ||
		strings.Contains(rawPath, "\\") ||
		strings.Contains(rawPath, "\x00") {
		return true
	}
	decoded, err := url.PathUnescape(rawPath)
	if err != nil {
		return true
	}
	if strings.Contains(decoded, "\\") || strings.Contains(decoded, "\x00") {
		return true
	}
	for _, seg := range strings.Split(decoded, "/") {
		if seg == ".." {
			return true
		}
	}
	return false
}

func rawRequestPath(r *http.Request) string {
	if r.RequestURI != "" {
		raw, _, _ := strings.Cut(r.RequestURI, "?")
		if raw != "" {
			return raw
		}
	}
	if r.URL != nil {
		if esc := r.URL.EscapedPath(); esc != "" {
			return esc
		}
		return r.URL.Path
	}
	return "/"
}

func (h *Handler) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	if IsWebSocketUpgrade(r) {
		h.proxyWS(w, r)
		return
	}
	h.proxyHTTP(w, r)
}

func (h *Handler) prepareProxy(r *http.Request, isWS bool) (*registry.TunnelSession, string, v1.ErrorCode, bool) {
	if HasUnsafePath(r) {
		slog.Warn("proxy rejected", "method", r.Method, "path", r.URL.Path, "code", v1.CodeInvalidDeviceRouting, "reason", "unsafe_path", "clientIP", h.cfg.ClientIP(r))
		return nil, "", v1.CodeInvalidDeviceRouting, false
	}
	serverDeviceID, errCode, ok := v1.ResolveTargetDevice(r)
	if !ok {
		slog.Warn("proxy rejected", "method", r.Method, "path", r.URL.Path, "code", errCode, "clientIP", h.cfg.ClientIP(r))
		return nil, "", errCode, false
	}
	if !h.registry.HasInstance(serverDeviceID) {
		slog.Warn("proxy rejected", "method", r.Method, "path", r.URL.Path, "serverDeviceId", serverDeviceID, "code", v1.CodeDeviceNotFound, "clientIP", h.cfg.ClientIP(r))
		return nil, "", v1.CodeDeviceNotFound, false
	}
	if isWS || (r.Method != http.MethodGet && r.Method != http.MethodHead && r.Method != http.MethodOptions) {
		if !h.cfg.OriginAllowed(r) {
			slog.Warn("proxy rejected", "method", r.Method, "path", r.URL.Path, "serverDeviceId", serverDeviceID, "code", v1.CodeOriginForbidden, "origin", r.Header.Get("Origin"), "xfProto", r.Header.Get("X-Forwarded-Proto"), "clientIP", h.cfg.ClientIP(r))
			return nil, "", v1.CodeOriginForbidden, false
		}
	}
	cookie, err := r.Cookie(v1.GrantCookiePrefix + serverDeviceID)
	if err != nil || cookie.Value == "" {
		return nil, "", v1.CodeGrantMissing, false
	}
	tunnel := h.registry.Get(serverDeviceID)
	if tunnel == nil {
		slog.Warn("proxy rejected", "method", r.Method, "path", r.URL.Path, "serverDeviceId", serverDeviceID, "code", v1.CodeDeviceOffline)
		return nil, "", v1.CodeDeviceOffline, false
	}
	return tunnel, cookie.Value, "", true
}

func extractProxyDetails(r *http.Request, isWS bool) (path, query string, headers [][]string) {
	path = rawRequestPath(r)
	if r.URL != nil && r.URL.RawQuery != "" {
		parts := strings.Split(r.URL.RawQuery, "&")
		kept := make([]string, 0, len(parts))
		for _, part := range parts {
			if part == "" {
				continue
			}
			keyRaw, _, _ := strings.Cut(part, "=")
			keyDecoded, err := url.QueryUnescape(keyRaw)
			if err != nil {
				keyDecoded = keyRaw
			}
			if keyDecoded == v1.DeviceQueryParam {
				continue
			}
			kept = append(kept, part)
		}
		query = strings.Join(kept, "&")
	}

	headers = make([][]string, 0, len(r.Header))
	for name, values := range r.Header {
		lower := strings.ToLower(name)
		if lower == "cookie" ||
			lower == "authorization" ||
			strings.HasPrefix(lower, "x-conflua-") ||
			lower == "connection" ||
			lower == "keep-alive" ||
			lower == "proxy-authenticate" ||
			lower == "proxy-authorization" ||
			lower == "te" ||
			lower == "trailers" ||
			lower == "transfer-encoding" ||
			lower == "upgrade" {
			continue
		}
		if isWS && strings.HasPrefix(lower, "sec-websocket-") {
			continue
		}
		for _, val := range values {
			headers = append(headers, []string{lower, val})
		}
	}
	return path, query, headers
}

func (h *Handler) proxyHTTP(w http.ResponseWriter, r *http.Request) {
	tunnel, token, errCode, ok := h.prepareProxy(r, false)
	if !ok {
		v1.WriteError(w, r, errCode)
		return
	}

	limit := h.cfg.MaxBodyBytes
	if strings.HasPrefix(strings.ToLower(r.Header.Get("Content-Type")), "multipart/") {
		limit = h.cfg.MaxUploadBytes
	}
	body, err := io.ReadAll(io.LimitReader(r.Body, int64(limit)+1))
	if err != nil {
		v1.WriteError(w, r, v1.CodeInvalidDeviceRouting)
		return
	}
	if len(body) > limit {
		w.WriteHeader(http.StatusRequestEntityTooLarge)
		return
	}

	stream, err := tunnel.OpenStream()
	if err != nil {
		v1.WriteError(w, r, v1.CodeDeviceOffline)
		return
	}
	streamClosedByUs := false
	defer func() {
		if !streamClosedByUs {
			stream.Close()
		}
	}()

	path, query, headers := extractProxyDetails(r, false)
	reqID := v1.RequestIDFor(r)
	headFlags := v1.FlagNone
	if len(body) == 0 {
		headFlags = v1.FlagFin
	}
	headBytes, err := v1.EncodeJSONFrame(v1.FrameHTTPReqHead, stream.ID, headFlags, v1.HTTPReqHeadPayload{
		RequestID:  reqID,
		Method:     r.Method,
		Path:       path,
		Query:      query,
		Headers:    headers,
		GrantToken: token,
	})
	if err != nil {
		v1.WriteError(w, r, v1.CodeUpstreamTimeout)
		return
	}

	sendCtx, cancelSend := context.WithTimeout(r.Context(), h.cfg.UpstreamTimeout)
	defer cancelSend()
	if err := stream.SendData(sendCtx, headBytes); err != nil {
		if errors.Is(err, registry.ErrInstanceOffline) {
			v1.WriteError(w, r, v1.CodeDeviceOffline)
		} else {
			v1.WriteError(w, r, v1.CodeUpstreamTimeout)
		}
		return
	}

	for offset := 0; offset < len(body); offset += v1.MaxChunkBytes {
		end := offset + v1.MaxChunkBytes
		if end > len(body) {
			end = len(body)
		}
		chunk := body[offset:end]
		if err := stream.AcquireWindow(sendCtx, len(chunk)); err != nil {
			if errors.Is(err, registry.ErrStreamClosed) || errors.Is(err, registry.ErrEarlyResponse) {
				break
			}
			sendStreamReset(tunnel, stream.ID, v1.CodeUpstreamTimeout, "Client canceled or upload timed out")
			v1.WriteError(w, r, v1.CodeUpstreamTimeout)
			return
		}
		chunkFlags := v1.FlagNone
		if end == len(body) {
			chunkFlags = v1.FlagFin
		}
		frameBytes, err := v1.EncodeFrame(v1.FrameHTTPReqBody, stream.ID, chunkFlags, chunk)
		if err != nil {
			sendStreamReset(tunnel, stream.ID, v1.CodeUpstreamTimeout, "Failed to encode request body frame")
			v1.WriteError(w, r, v1.CodeUpstreamTimeout)
			return
		}
		if err := stream.SendData(sendCtx, frameBytes); err != nil {
			if errors.Is(err, registry.ErrInstanceOffline) {
				if msg, ok := stream.TryNext(); ok && msg.Type == v1.FrameStreamReset {
					v1.WriteError(w, r, resetCodeOf(msg))
				} else {
					v1.WriteError(w, r, v1.CodeDeviceOffline)
				}
				return
			}
			sendStreamReset(tunnel, stream.ID, v1.CodeUpstreamTimeout, "Client canceled or upload timed out")
			v1.WriteError(w, r, v1.CodeUpstreamTimeout)
			return
		}
	}

	waitCtx, cancelWait := context.WithTimeout(r.Context(), h.cfg.UpstreamTimeout)
	defer cancelWait()
	firstMsg, err := stream.Next(waitCtx)
	if err != nil {
		if errors.Is(err, registry.ErrStreamClosed) {
			v1.WriteError(w, r, v1.CodeDeviceOffline)
			return
		}
		sendStreamReset(tunnel, stream.ID, v1.CodeUpstreamTimeout, "Client or upstream timed out")
		v1.WriteError(w, r, v1.CodeUpstreamTimeout)
		return
	}
	if firstMsg.Type == v1.FrameStreamReset {
		v1.WriteError(w, r, resetCodeOf(firstMsg))
		return
	}
	if firstMsg.Type != v1.FrameHTTPRespHead {
		v1.WriteError(w, r, v1.CodeUpstreamTimeout)
		return
	}

	var respHead v1.HTTPRespHeadPayload
	if err := json.Unmarshal(firstMsg.Payload, &respHead); err != nil {
		v1.WriteError(w, r, v1.CodeUpstreamTimeout)
		return
	}

	for _, pair := range respHead.Headers {
		if len(pair) != 2 {
			continue
		}
		lower := strings.ToLower(pair[0])
		if lower == "set-cookie" ||
			lower == "content-length" ||
			lower == "connection" ||
			lower == "keep-alive" ||
			lower == "transfer-encoding" ||
			lower == "upgrade" {
			continue
		}
		w.Header().Add(pair[0], pair[1])
	}
	if strings.HasPrefix(strings.ToLower(w.Header().Get("Content-Type")), "image/") {
		w.Header().Set("X-Content-Type-Options", "nosniff")
		w.Header().Set("Cache-Control", "private, max-age=0, must-revalidate")
	}
	w.Header().Set("Cross-Origin-Resource-Policy", "same-origin")
	w.WriteHeader(respHead.Status)
	flusher, canFlush := w.(http.Flusher)

	streamClosedByUs = true
	defer stream.Close()

	finished := false
	defer func() {
		if !finished {
			sendStreamReset(tunnel, stream.ID, v1.CodeUpstreamTimeout, "Browser stream terminated")
		}
	}()

	for {
		msgCtx, cancelMsg := context.WithTimeout(r.Context(), h.cfg.UpstreamTimeout)
		msg, err := stream.Next(msgCtx)
		cancelMsg()
		if err != nil {
			return
		}
		if msg.Type == v1.FrameStreamReset {
			finished = true
			return
		}
		if msg.Type != v1.FrameHTTPRespBody {
			continue
		}
		if len(msg.Payload) > 0 {
			if _, writeErr := w.Write(msg.Payload); writeErr != nil {
				return
			}
			if canFlush {
				flusher.Flush()
			}
			winBytes, _ := v1.EncodeJSONFrame(v1.FrameStreamWindow, stream.ID, v1.FlagNone, v1.StreamWindowPayload{
				DeltaBytes: len(msg.Payload),
			})
			_ = tunnel.SendData(r.Context(), winBytes)
		}
		if (msg.Flags & v1.FlagFin) != 0 {
			finished = true
			return
		}
	}
}

func (h *Handler) proxyWS(w http.ResponseWriter, r *http.Request) {
	tunnel, token, errCode, ok := h.prepareProxy(r, true)
	if !ok {
		v1.WriteError(w, r, errCode)
		return
	}
	stream, err := tunnel.OpenStream()
	if err != nil {
		v1.WriteError(w, r, v1.CodeDeviceOffline)
		return
	}
	defer stream.Close()

	path, query, headers := extractProxyDetails(r, true)
	openBytes, err := v1.EncodeJSONFrame(v1.FrameWSOpen, stream.ID, v1.FlagNone, v1.WSOpenPayload{
		RequestID:  v1.RequestIDFor(r),
		Path:       path,
		Query:      query,
		Headers:    headers,
		GrantToken: token,
	})
	if err != nil {
		v1.WriteError(w, r, v1.CodeUpstreamTimeout)
		return
	}

	openCtx, cancelOpen := context.WithTimeout(r.Context(), h.cfg.UpstreamTimeout)
	defer cancelOpen()
	if err := stream.SendData(openCtx, openBytes); err != nil {
		v1.WriteError(w, r, v1.CodeDeviceOffline)
		return
	}
	firstMsg, err := stream.Next(openCtx)
	if err != nil {
		if errors.Is(err, registry.ErrStreamClosed) {
			v1.WriteError(w, r, v1.CodeDeviceOffline)
			return
		}
		sendStreamReset(tunnel, stream.ID, v1.CodeUpstreamTimeout, "WebSocket open timed out")
		v1.WriteError(w, r, v1.CodeUpstreamTimeout)
		return
	}
	if firstMsg.Type != v1.FrameWSOpened {
		code := v1.CodeUpstreamTimeout
		if firstMsg.Type == v1.FrameStreamReset {
			code = resetCodeOf(firstMsg)
		}
		v1.WriteError(w, r, code)
		return
	}

	browserConn, err := websocket.Accept(w, r, &websocket.AcceptOptions{
		InsecureSkipVerify: true,
	})
	if err != nil {
		slog.Warn("browser websocket accept failed", "serverDeviceId", tunnel.ServerDeviceID, "path", path, "err", err)
		sendWSClose(tunnel, stream.ID, 1001, "Browser WebSocket handshake failed")
		return
	}
	browserConn.SetReadLimit(v1.MaxWSMessageSize)
	defer browserConn.CloseNow()

	ctx, cancel := context.WithCancel(r.Context())
	defer cancel()

	var wg sync.WaitGroup
	wg.Add(2)

	// Browser -> PC tunnel
	go func() {
		defer wg.Done()
		defer cancel()
		for {
			msgType, data, err := browserConn.Read(ctx)
			if err != nil {
				sendWSClose(tunnel, stream.ID, 1000, "")
				return
			}
			flags := v1.FlagNone
			if msgType == websocket.MessageBinary {
				flags = v1.FlagBinary
			}
			frameBytes, _ := v1.EncodeFrame(v1.FrameWSMsg, stream.ID, flags, data)
			if err := tunnel.SendData(ctx, frameBytes); err != nil {
				return
			}
		}
	}()

	// PC tunnel -> Browser
	go func() {
		defer wg.Done()
		defer cancel()
		for {
			msg, err := stream.Next(ctx)
			if err != nil {
				_ = browserConn.Close(websocket.StatusGoingAway, "tunnel stream closed")
				return
			}
			switch msg.Type {
			case v1.FrameWSMsg:
				msgType := websocket.MessageText
				if (msg.Flags & v1.FlagBinary) != 0 {
					msgType = websocket.MessageBinary
				}
				if err := browserConn.Write(ctx, msgType, msg.Payload); err != nil {
					return
				}
				if len(msg.Payload) > 0 {
					winBytes, _ := v1.EncodeJSONFrame(v1.FrameStreamWindow, stream.ID, v1.FlagNone, v1.StreamWindowPayload{
						DeltaBytes: len(msg.Payload),
					})
					_ = tunnel.SendData(ctx, winBytes)
				}
			case v1.FrameWSClose:
				var closePayload v1.WSClosePayload
				_ = json.Unmarshal(msg.Payload, &closePayload)
				code := closePayload.Code
				if code == 0 {
					code = 1000
				}
				_ = browserConn.Close(websocket.StatusCode(code), closePayload.Reason)
				return
			case v1.FrameStreamReset:
				code := websocket.StatusGoingAway
				reason := ""
				if msg.Reset != nil {
					reason = msg.Reset.Reason
					if msg.Reset.Code == string(v1.CodeGrantRevoked) {
						code = websocket.StatusCode(4401)
						reason = string(v1.CodeGrantRevoked)
					}
				}
				_ = browserConn.Close(code, reason)
				return
			}
		}
	}()

	wg.Wait()
}
