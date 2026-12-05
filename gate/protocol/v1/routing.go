package v1

import (
	"net/http"
	"strings"
)

func ResolveTargetInstance(r *http.Request) (string, ErrorCode, bool) {
	if r == nil {
		return "", CodeInvalidInstanceRouting, false
	}
	headerVals := r.Header.Values(InstanceHeader)
	if len(headerVals) > 1 {
		return "", CodeInvalidInstanceRouting, false
	}
	hasHeader := len(headerVals) == 1
	headerVal := ""
	if hasHeader {
		headerVal = strings.TrimSpace(headerVals[0])
		if headerVal == "" {
			return "", CodeInvalidInstanceRouting, false
		}
	}

	var queries []string
	if r.URL != nil {
		queries = r.URL.Query()[InstanceQueryParam]
	}
	if len(queries) > 1 {
		return "", CodeInvalidInstanceRouting, false
	}
	if hasHeader && len(queries) == 1 && headerVal != queries[0] {
		return "", CodeInvalidInstanceRouting, false
	}

	target := headerVal
	if !hasHeader && len(queries) == 1 {
		target = queries[0]
	}
	if !IsValidInstanceID(target) {
		return "", CodeInvalidInstanceRouting, false
	}
	return target, "", true
}
