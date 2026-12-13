package v1

import (
	"net/http"
	"strings"
)

func RawRequestPath(r *http.Request) string {
	if r == nil {
		return "/"
	}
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

func ResolveTargetDevice(r *http.Request) (string, ErrorCode, bool) {
	if r == nil {
		return "", CodeInvalidDeviceRouting, false
	}
	headerVals := r.Header.Values(DeviceHeader)
	if len(headerVals) > 1 {
		return "", CodeInvalidDeviceRouting, false
	}
	hasHeader := len(headerVals) == 1
	headerVal := ""
	if hasHeader {
		headerVal = strings.TrimSpace(headerVals[0])
		if headerVal == "" {
			return "", CodeInvalidDeviceRouting, false
		}
	}

	var queries []string
	if r.URL != nil {
		queries = r.URL.Query()[DeviceQueryParam]
	}
	if len(queries) > 1 {
		return "", CodeInvalidDeviceRouting, false
	}
	if hasHeader && len(queries) == 1 && headerVal != queries[0] {
		return "", CodeInvalidDeviceRouting, false
	}

	target := headerVal
	if !hasHeader && len(queries) == 1 {
		target = queries[0]
	}
	if !IsValidServerDeviceID(target) {
		return "", CodeInvalidDeviceRouting, false
	}
	return target, "", true
}
