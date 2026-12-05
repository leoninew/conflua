package v1

import (
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"net/http"
	"regexp"
	"strings"
)

const (
	RequestIDHeader    = "X-Request-Id"
	InstanceHeader     = "X-Conflua-Instance"
	InstanceQueryParam = "instance"
	ContentTypeJSON    = "application/json; charset=utf-8"
)

var InstanceIDRegex = regexp.MustCompile(`^[a-zA-Z0-9_-]{4,32}$`)

type ErrorCode string

const (
	CodeInvalidInstanceRouting ErrorCode = "invalid_instance_routing"
	CodeGrantMissing           ErrorCode = "grant_missing"
	CodeGrantRevoked           ErrorCode = "grant_revoked"
	CodeOriginForbidden        ErrorCode = "origin_forbidden"
	CodeInstanceNotFound       ErrorCode = "instance_not_found"
	CodePairingExpired         ErrorCode = "pairing_expired"
	CodePairingRateLimited     ErrorCode = "pairing_rate_limited"
	CodeInstanceOffline        ErrorCode = "instance_offline"
	CodeUpstreamTimeout        ErrorCode = "upstream_timeout"
)

type ErrorSpec struct {
	HTTPStatus     int
	DefaultMessage string
}

var errorSpecs = map[ErrorCode]ErrorSpec{
	CodeInvalidInstanceRouting: {
		HTTPStatus:     http.StatusBadRequest,
		DefaultMessage: "Conflicting or invalid target instance identifier.",
	},
	CodeGrantMissing: {
		HTTPStatus:     http.StatusUnauthorized,
		DefaultMessage: "Device authorization cookie is missing.",
	},
	CodeGrantRevoked: {
		HTTPStatus:     http.StatusUnauthorized,
		DefaultMessage: "Device authorization has been revoked or is invalid.",
	},
	CodeOriginForbidden: {
		HTTPStatus:     http.StatusForbidden,
		DefaultMessage: "Cross-origin request is not permitted.",
	},
	CodeInstanceNotFound: {
		HTTPStatus:     http.StatusNotFound,
		DefaultMessage: "Target instance does not exist.",
	},
	CodePairingExpired: {
		HTTPStatus:     http.StatusGone,
		DefaultMessage: "Pairing request has expired.",
	},
	CodePairingRateLimited: {
		HTTPStatus:     http.StatusTooManyRequests,
		DefaultMessage: "Too many pairing requests; retry later.",
	},
	CodeInstanceOffline: {
		HTTPStatus:     http.StatusServiceUnavailable,
		DefaultMessage: "Target PC instance is currently offline.",
	},
	CodeUpstreamTimeout: {
		HTTPStatus:     http.StatusGatewayTimeout,
		DefaultMessage: "Target PC instance timed out before responding.",
	},
}

type ErrorBody struct {
	Code      ErrorCode `json:"code"`
	Error     string    `json:"error"`
	RequestID string    `json:"requestId"`
}

func LookupErrorSpec(code ErrorCode) (ErrorSpec, bool) {
	spec, ok := errorSpecs[code]
	return spec, ok
}

func IsValidInstanceID(id string) bool {
	return InstanceIDRegex.MatchString(id)
}

func NewRequestID() string {
	var raw [12]byte
	if _, err := rand.Read(raw[:]); err != nil {
		return "req-fallback"
	}
	return "req-" + hex.EncodeToString(raw[:])
}

func RequestIDFor(r *http.Request) string {
	if r != nil {
		if existing := strings.TrimSpace(r.Header.Get(RequestIDHeader)); existing != "" {
			return existing
		}
	}
	return NewRequestID()
}

func WriteError(w http.ResponseWriter, r *http.Request, code ErrorCode, extraHeaders ...[2]string) {
	spec, ok := LookupErrorSpec(code)
	if !ok {
		code = CodeUpstreamTimeout
		spec = errorSpecs[code]
	}
	requestID := RequestIDFor(r)
	w.Header().Set("Content-Type", ContentTypeJSON)
	w.Header().Set(RequestIDHeader, requestID)
	w.Header().Set("Cache-Control", "no-store")
	for _, pair := range extraHeaders {
		if pair[0] != "" {
			w.Header().Set(pair[0], pair[1])
		}
	}
	w.WriteHeader(spec.HTTPStatus)
	_ = json.NewEncoder(w).Encode(ErrorBody{
		Code:      code,
		Error:     spec.DefaultMessage,
		RequestID: requestID,
	})
}
