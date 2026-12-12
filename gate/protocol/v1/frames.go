package v1

import (
	"encoding/binary"
	"encoding/json"
	"errors"
	"fmt"
	"time"
)

const (
	Version              uint8 = 1
	HeaderSizeBytes            = 8
	MaxChunkBytes              = 65536
	StreamWindowBytes          = 524288
	MaxConcurrentStreams       = 64
	MaxBodyBytes               = 262144
	MaxUploadBytes             = 10485760
	MaxWSMessageSize           = 16 * 1024 * 1024
	HeartbeatInterval          = 20 * time.Second
	HeartbeatTimeout           = 10 * time.Second
)

const (
	FlagNone   uint16 = 0
	FlagFin    uint16 = 1
	FlagBinary uint16 = 2
)

type FrameType uint8

const (
	FrameAuthHello                 FrameType = 1
	FrameAuthOK                    FrameType = 2
	FrameAuthError                 FrameType = 3
	FramePing                      FrameType = 4
	FramePong                      FrameType = 5
	FramePairRequest               FrameType = 10
	FramePairDecision              FrameType = 11
	FrameGrantRevoked              FrameType = 12
	FrameGrantRevokedAck           FrameType = 13
	FrameAccessCheck               FrameType = 14
	FrameAccessResult              FrameType = 15
	FrameDeviceAuthChallenge       FrameType = 16
	FrameDeviceAuthChallengeResult FrameType = 17
	FrameDeviceAuthExchange        FrameType = 18
	FrameDeviceAuthExchangeResult  FrameType = 19
	FrameHTTPReqHead               FrameType = 20
	FrameHTTPReqBody               FrameType = 21
	FrameHTTPRespHead              FrameType = 22
	FrameHTTPRespBody              FrameType = 23
	FrameWSOpen                    FrameType = 30
	FrameWSOpened                  FrameType = 31
	FrameWSMsg                     FrameType = 32
	FrameWSClose                   FrameType = 33
	FrameStreamWindow              FrameType = 40
	FrameStreamReset               FrameType = 41
)

func IsValidFrameType(ft FrameType) bool {
	switch ft {
	case FrameAuthHello, FrameAuthOK, FrameAuthError, FramePing, FramePong,
		FramePairRequest, FramePairDecision, FrameGrantRevoked, FrameGrantRevokedAck,
		FrameAccessCheck, FrameAccessResult,
		FrameDeviceAuthChallenge, FrameDeviceAuthChallengeResult,
		FrameDeviceAuthExchange, FrameDeviceAuthExchangeResult,
		FrameHTTPReqHead, FrameHTTPReqBody, FrameHTTPRespHead, FrameHTTPRespBody,
		FrameWSOpen, FrameWSOpened, FrameWSMsg, FrameWSClose,
		FrameStreamWindow, FrameStreamReset:
		return true
	default:
		return false
	}
}

var (
	ErrFrameTooShort      = errors.New("protocol v1: frame shorter than 8 bytes")
	ErrUnsupportedVersion = errors.New("protocol v1: unsupported frame version")
	ErrUnknownFrameType   = errors.New("protocol v1: unknown frame type")
)

type Frame struct {
	Version  uint8
	Type     FrameType
	StreamID uint32
	Flags    uint16
	Payload  []byte
}

func (f Frame) IsControl() bool {
	return f.StreamID == 0
}

func (f Frame) IsFin() bool {
	return (f.Flags & FlagFin) != 0
}

func (f Frame) IsBinary() bool {
	return (f.Flags & FlagBinary) != 0
}

func EncodeFrame(frameType FrameType, streamID uint32, flags uint16, payload []byte) ([]byte, error) {
	if !IsValidFrameType(frameType) {
		return nil, fmt.Errorf("%w: %d", ErrUnknownFrameType, frameType)
	}
	out := make([]byte, HeaderSizeBytes+len(payload))
	out[0] = Version
	out[1] = uint8(frameType)
	binary.BigEndian.PutUint32(out[2:6], streamID)
	binary.BigEndian.PutUint16(out[6:8], flags)
	copy(out[HeaderSizeBytes:], payload)
	return out, nil
}

func EncodeJSONFrame(frameType FrameType, streamID uint32, flags uint16, payload any) ([]byte, error) {
	raw, err := json.Marshal(payload)
	if err != nil {
		return nil, fmt.Errorf("protocol v1: marshal json payload: %w", err)
	}
	return EncodeFrame(frameType, streamID, flags, raw)
}

func DecodeFrame(raw []byte) (Frame, error) {
	if len(raw) < HeaderSizeBytes {
		return Frame{}, ErrFrameTooShort
	}
	version := raw[0]
	if version != Version {
		return Frame{}, fmt.Errorf("%w: %d", ErrUnsupportedVersion, version)
	}
	ft := FrameType(raw[1])
	if !IsValidFrameType(ft) {
		return Frame{}, fmt.Errorf("%w: %d", ErrUnknownFrameType, raw[1])
	}
	streamID := binary.BigEndian.Uint32(raw[2:6])
	flags := binary.BigEndian.Uint16(raw[6:8])
	payload := raw[HeaderSizeBytes:]
	return Frame{
		Version:  version,
		Type:     ft,
		StreamID: streamID,
		Flags:    flags,
		Payload:  payload,
	}, nil
}

func DecodeJSONPayload[T any](frame Frame) (T, error) {
	var out T
	if err := json.Unmarshal(frame.Payload, &out); err != nil {
		return out, fmt.Errorf("protocol v1: unmarshal payload for type %d: %w", frame.Type, err)
	}
	return out, nil
}

type AuthHelloPayload struct {
	ServerDeviceID string `json:"serverDeviceId"`
	DeviceSecret   string `json:"deviceSecret"`
}

type AuthOKPayload struct {
	ServerDeviceID string `json:"serverDeviceId"`
	Generation     uint64 `json:"generation"`
}

type AuthErrorPayload struct {
	Code  string `json:"code"`
	Error string `json:"error,omitempty"`
}

type PairRequestPayload struct {
	RequestID           string `json:"requestId"`
	ServerDeviceID      string `json:"serverDeviceId"`
	DeviceLabel         string `json:"deviceLabel"`
	Fingerprint         string `json:"fingerprint"`
	ConfirmCode         string `json:"confirmCode"`
	ExpiresAt           string `json:"expiresAt"`
	ClientDeviceID      string `json:"clientDeviceId,omitempty"`
	ClientKeyAlgorithm  string `json:"clientKeyAlgorithm,omitempty"`
	ClientPublicKey     string `json:"clientPublicKey,omitempty"`
	ClientProof         string `json:"clientProof,omitempty"`
	ClientProofIssuedAt string `json:"clientProofIssuedAt,omitempty"`
}

type PairDecisionPayload struct {
	RequestID   string `json:"requestId"`
	Approved    bool   `json:"approved"`
	GrantID     string `json:"grantId,omitempty"`
	DeviceToken string `json:"deviceToken,omitempty"`
}

type GrantRevokedPayload struct {
	GrantID string `json:"grantId"`
}

type GrantRevokedAckPayload struct {
	GrantID string `json:"grantId"`
}

type AccessCheckPayload struct {
	RequestID  string `json:"requestId"`
	GrantToken string `json:"grantToken"`
}

type AccessResultPayload struct {
	RequestID  string `json:"requestId"`
	Authorized bool   `json:"authorized"`
	GrantID    string `json:"grantId,omitempty"`
}

type DeviceAuthChallengePayload struct {
	RequestID      string `json:"requestId"`
	ClientDeviceID string `json:"clientDeviceId"`
	AccessMode     string `json:"accessMode"`
}

type DeviceAuthChallengeResultPayload struct {
	RequestID      string `json:"requestId"`
	OK             bool   `json:"ok"`
	ErrorCode      string `json:"errorCode,omitempty"`
	ChallengeID    string `json:"challengeId,omitempty"`
	Nonce          string `json:"nonce,omitempty"`
	ServerDeviceID string `json:"serverDeviceId,omitempty"`
	ExpiresAt      string `json:"expiresAt,omitempty"`
}

type DeviceAuthExchangePayload struct {
	RequestID      string `json:"requestId"`
	ChallengeID    string `json:"challengeId"`
	ClientDeviceID string `json:"clientDeviceId"`
	Signature      string `json:"signature"`
	AccessMode     string `json:"accessMode"`
}

type DeviceAuthExchangeResultPayload struct {
	RequestID      string `json:"requestId"`
	OK             bool   `json:"ok"`
	ErrorCode      string `json:"errorCode,omitempty"`
	GrantID        string `json:"grantId,omitempty"`
	DeviceToken    string `json:"deviceToken,omitempty"`
	ServerDeviceID string `json:"serverDeviceId,omitempty"`
}

type HTTPReqHeadPayload struct {
	RequestID  string     `json:"requestId"`
	Method     string     `json:"method"`
	Path       string     `json:"path"`
	Query      string     `json:"query"`
	Headers    [][]string `json:"headers"`
	GrantToken string     `json:"grantToken"`
}

type HTTPRespHeadPayload struct {
	Status  int        `json:"status"`
	GrantID string     `json:"grantId"`
	Headers [][]string `json:"headers"`
}

type WSOpenPayload struct {
	RequestID  string     `json:"requestId"`
	Path       string     `json:"path"`
	Query      string     `json:"query"`
	Headers    [][]string `json:"headers"`
	GrantToken string     `json:"grantToken"`
}

type WSOpenedPayload struct {
	GrantID string `json:"grantId"`
}

type WSClosePayload struct {
	Code   int    `json:"code"`
	Reason string `json:"reason"`
}

type StreamWindowPayload struct {
	DeltaBytes int `json:"deltaBytes"`
}

type StreamResetPayload struct {
	Code   string `json:"code"`
	Reason string `json:"reason,omitempty"`
}
