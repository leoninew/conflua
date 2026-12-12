package v1_test

import (
	"encoding/json"
	"net/http/httptest"
	"os"
	"path/filepath"
	"reflect"
	"testing"

	v1 "conflua/gate/protocol/v1"
)

func loadFixture(t *testing.T, name string, target any) {
	t.Helper()
	raw, err := os.ReadFile(filepath.Join("fixtures", name))
	if err != nil {
		t.Fatalf("read fixture %s: %v", name, err)
	}
	if err := json.Unmarshal(raw, target); err != nil {
		t.Fatalf("unmarshal fixture %s: %v", name, err)
	}
}

func TestFramesFixtureContract(t *testing.T) {
	var fx struct {
		Version         uint8             `json:"version"`
		HeaderSizeBytes int               `json:"headerSizeBytes"`
		Limits          map[string]int    `json:"limits"`
		Flags           map[string]uint16 `json:"flags"`
		FrameTypes      map[string]uint8  `json:"frameTypes"`
		Samples         []struct {
			Name     string          `json:"name"`
			Version  uint8           `json:"version"`
			Type     uint8           `json:"type"`
			StreamID uint32          `json:"streamId"`
			Flags    uint16          `json:"flags"`
			Payload  json.RawMessage `json:"payload"`
		} `json:"samples"`
	}
	loadFixture(t, "frames.json", &fx)

	if fx.Version != v1.Version {
		t.Fatalf("version mismatch: %d != %d", v1.Version, fx.Version)
	}
	if fx.HeaderSizeBytes != v1.HeaderSizeBytes {
		t.Fatalf("headerSizeBytes mismatch: %d != %d", v1.HeaderSizeBytes, fx.HeaderSizeBytes)
	}
	if fx.Limits["maxChunkBytes"] != v1.MaxChunkBytes ||
		fx.Limits["streamWindowBytes"] != v1.StreamWindowBytes ||
		fx.Limits["maxConcurrentStreams"] != v1.MaxConcurrentStreams ||
		fx.Limits["maxBodyBytes"] != v1.MaxBodyBytes ||
		fx.Limits["maxUploadBytes"] != v1.MaxUploadBytes ||
		fx.Limits["heartbeatIntervalSeconds"] != int(v1.HeartbeatInterval.Seconds()) ||
		fx.Limits["heartbeatTimeoutSeconds"] != int(v1.HeartbeatTimeout.Seconds()) {
		t.Fatalf("limits mismatch with frames.json: %+v", fx.Limits)
	}
	if fx.Flags["none"] != v1.FlagNone || fx.Flags["fin"] != v1.FlagFin || fx.Flags["binary"] != v1.FlagBinary {
		t.Fatalf("flags mismatch with frames.json: %+v", fx.Flags)
	}

	expectedTypes := map[string]v1.FrameType{
		"authHello":                 v1.FrameAuthHello,
		"authOk":                    v1.FrameAuthOK,
		"authError":                 v1.FrameAuthError,
		"ping":                      v1.FramePing,
		"pong":                      v1.FramePong,
		"pairRequest":               v1.FramePairRequest,
		"pairDecision":              v1.FramePairDecision,
		"grantRevoked":              v1.FrameGrantRevoked,
		"grantRevokedAck":           v1.FrameGrantRevokedAck,
		"accessCheck":               v1.FrameAccessCheck,
		"accessResult":              v1.FrameAccessResult,
		"deviceAuthChallenge":       v1.FrameDeviceAuthChallenge,
		"deviceAuthChallengeResult": v1.FrameDeviceAuthChallengeResult,
		"deviceAuthExchange":        v1.FrameDeviceAuthExchange,
		"deviceAuthExchangeResult":  v1.FrameDeviceAuthExchangeResult,
		"httpReqHead":               v1.FrameHTTPReqHead,
		"httpReqBody":               v1.FrameHTTPReqBody,
		"httpRespHead":              v1.FrameHTTPRespHead,
		"httpRespBody":              v1.FrameHTTPRespBody,
		"wsOpen":                    v1.FrameWSOpen,
		"wsOpened":                  v1.FrameWSOpened,
		"wsMsg":                     v1.FrameWSMsg,
		"wsClose":                   v1.FrameWSClose,
		"streamWindow":              v1.FrameStreamWindow,
		"streamReset":               v1.FrameStreamReset,
	}
	for k, want := range expectedTypes {
		got, ok := fx.FrameTypes[k]
		if !ok || got != uint8(want) {
			t.Fatalf("frame type %s mismatch: fixture=%d (%v), go=%d", k, got, ok, want)
		}
	}

	for _, sample := range fx.Samples {
		t.Run(sample.Name, func(t *testing.T) {
			raw, err := v1.EncodeFrame(v1.FrameType(sample.Type), sample.StreamID, sample.Flags, sample.Payload)
			if err != nil {
				t.Fatalf("EncodeFrame: %v", err)
			}
			// Verify exact big-endian 8-byte wire header: [version:1B][type:1B][streamId:4B][flags:2B]
			if raw[0] != sample.Version || raw[1] != sample.Type {
				t.Fatalf("header prefix bytes wrong: %v", raw[:8])
			}
			decoded, err := v1.DecodeFrame(raw)
			if err != nil {
				t.Fatalf("DecodeFrame: %v", err)
			}
			if decoded.Version != sample.Version ||
				decoded.Type != v1.FrameType(sample.Type) ||
				decoded.StreamID != sample.StreamID ||
				decoded.Flags != sample.Flags {
				t.Fatalf("decoded header mismatch: %+v vs %+v", decoded, sample)
			}
			var wantObj, gotObj any
			if err := json.Unmarshal(sample.Payload, &wantObj); err != nil {
				t.Fatalf("unmarshal sample: %v", err)
			}
			if err := json.Unmarshal(decoded.Payload, &gotObj); err != nil {
				t.Fatalf("unmarshal decoded: %v", err)
			}
			if !reflect.DeepEqual(wantObj, gotObj) {
				t.Fatalf("payload mismatch: want=%v got=%v", wantObj, gotObj)
			}
		})
	}
}

func TestErrorsFixtureContract(t *testing.T) {
	var fx struct {
		RequestIDHeader       string `json:"requestIdHeader"`
		DeviceHeader          string `json:"deviceHeader"`
		DeviceQueryParam      string `json:"deviceQueryParam"`
		ServerDeviceIDPattern string `json:"serverDeviceIdPattern"`
		CookieNamePrefix      string `json:"cookieNamePrefix"`
		Errors                []struct {
			Code       v1.ErrorCode      `json:"code"`
			HTTPStatus int               `json:"httpStatus"`
			Headers    map[string]string `json:"headers"`
			Body       v1.ErrorBody      `json:"body"`
		} `json:"errors"`
	}
	loadFixture(t, "errors.json", &fx)

	if fx.RequestIDHeader != v1.RequestIDHeader ||
		fx.DeviceHeader != v1.DeviceHeader ||
		fx.DeviceQueryParam != v1.DeviceQueryParam ||
		fx.ServerDeviceIDPattern != v1.ServerDeviceIDRegex.String() ||
		fx.CookieNamePrefix != v1.GrantCookiePrefix {
		t.Fatalf("error metadata mismatch with fixture")
	}

	for _, item := range fx.Errors {
		t.Run(string(item.Code), func(t *testing.T) {
			rec := httptest.NewRecorder()
			req := httptest.NewRequest("GET", "/api/room", nil)
			req.Header.Set(v1.RequestIDHeader, item.Body.RequestID)
			var extra [][2]string
			for k, v := range item.Headers {
				extra = append(extra, [2]string{k, v})
			}
			v1.WriteError(rec, req, item.Code, extra...)
			if rec.Code != item.HTTPStatus {
				t.Fatalf("status mismatch: want=%d got=%d", item.HTTPStatus, rec.Code)
			}
			if gotHeader := rec.Header().Get(v1.RequestIDHeader); gotHeader != item.Body.RequestID {
				t.Fatalf("X-Request-Id header mismatch: want=%q got=%q", item.Body.RequestID, gotHeader)
			}
			for k, wantV := range item.Headers {
				if gotV := rec.Header().Get(k); gotV != wantV {
					t.Fatalf("header %s mismatch: want=%q got=%q", k, wantV, gotV)
				}
			}
			var gotBody v1.ErrorBody
			if err := json.Unmarshal(rec.Body.Bytes(), &gotBody); err != nil {
				t.Fatalf("decode error body: %v", err)
			}
			if gotBody != item.Body {
				t.Fatalf("error body mismatch: want=%+v got=%+v", item.Body, gotBody)
			}
		})
	}
}

func TestPairingFixtureContract(t *testing.T) {
	var fx struct {
		CookiePolicy struct {
			GrantPrefix           string `json:"grantPrefix"`
			ClaimCookie           string `json:"claimCookie"`
			GrantMaxAgeSeconds    int    `json:"grantMaxAgeSeconds"`
			PairingTTLSeconds     int    `json:"pairingTtlSeconds"`
			ClaimMemoryTTLSeconds int    `json:"claimMemoryTtlSeconds"`
		} `json:"cookiePolicy"`
		AccessResponses             []v1.AccessResponse            `json:"accessResponses"`
		CreatePairingRequest        v1.CreatePairingRequest        `json:"createPairingRequest"`
		CreatePairingResponse       v1.PairingTicket               `json:"createPairingResponse"`
		PairingStatusSamples        []v1.PairingTicket             `json:"pairingStatusSamples"`
		ClaimPairingResponse        v1.ClaimPairingResponse        `json:"claimPairingResponse"`
		DeviceAuthChallengeRequest  v1.DeviceAuthChallengeRequest  `json:"deviceAuthChallengeRequest"`
		DeviceAuthChallengeResponse v1.DeviceAuthChallengeResponse `json:"deviceAuthChallengeResponse"`
		DeviceAuthExchangeRequest   v1.DeviceAuthExchangeRequest   `json:"deviceAuthExchangeRequest"`
		DeviceAuthExchangeResponse  v1.DeviceAuthExchangeResponse  `json:"deviceAuthExchangeResponse"`
	}
	loadFixture(t, "pairing.json", &fx)

	if fx.CookiePolicy.GrantPrefix != v1.GrantCookiePrefix ||
		fx.CookiePolicy.ClaimCookie != v1.ClaimCookieName ||
		fx.CookiePolicy.GrantMaxAgeSeconds != v1.GrantMaxAgeSeconds ||
		fx.CookiePolicy.PairingTTLSeconds != v1.PairingTTLSeconds ||
		fx.CookiePolicy.ClaimMemoryTTLSeconds != v1.ClaimMemoryTTLSeconds {
		t.Fatalf("pairing policy mismatch: %+v", fx.CookiePolicy)
	}
	if len(fx.AccessResponses) != 4 || len(fx.PairingStatusSamples) != 5 {
		t.Fatalf("unexpected fixture sample counts")
	}
	if fx.ClaimPairingResponse.Status != "claimed" {
		t.Fatalf("unexpected claim fixture response: %+v", fx.ClaimPairingResponse)
	}
	if fx.DeviceAuthChallengeRequest.ClientDeviceID == "" || fx.DeviceAuthChallengeResponse.ChallengeID == "" {
		t.Fatalf("unexpected device auth challenge fixture: req=%+v resp=%+v", fx.DeviceAuthChallengeRequest, fx.DeviceAuthChallengeResponse)
	}
	if fx.DeviceAuthExchangeRequest.Signature == "" || fx.DeviceAuthExchangeResponse.Status != "authorized" {
		t.Fatalf("unexpected device auth exchange fixture: req=%+v resp=%+v", fx.DeviceAuthExchangeRequest, fx.DeviceAuthExchangeResponse)
	}
}

func TestPairRequestPayloadOptionalDeviceIdentityOmitEmpty(t *testing.T) {
	legacy := v1.PairRequestPayload{
		RequestID:      "pair_1",
		ServerDeviceID: "pc-home-01",
		DeviceLabel:    "Web Browser",
		Fingerprint:    "abcd1234",
		ConfirmCode:    "123456",
		ExpiresAt:      "2026-12-12T12:00:00Z",
	}
	raw, err := v1.EncodeJSONFrame(v1.FramePairRequest, 0, v1.FlagFin, legacy)
	if err != nil {
		t.Fatalf("encode legacy pair request: %v", err)
	}
	frame, err := v1.DecodeFrame(raw)
	if err != nil {
		t.Fatalf("decode legacy pair request: %v", err)
	}
	var fields map[string]any
	if err := json.Unmarshal(frame.Payload, &fields); err != nil {
		t.Fatalf("unmarshal legacy map: %v", err)
	}
	for _, omitted := range []string{
		"clientDeviceId",
		"clientKeyAlgorithm",
		"clientPublicKey",
		"clientProof",
		"clientProofIssuedAt",
	} {
		if _, exists := fields[omitted]; exists {
			t.Fatalf("expected optional field %q to be omitted for legacy payload, got %v", omitted, fields)
		}
	}

	withIdentity := legacy
	withIdentity.ClientDeviceID = "and-9f8e7d6c5b4a3210"
	withIdentity.ClientKeyAlgorithm = "ecdsa-p256"
	withIdentity.ClientPublicKey = "spki-key-b64url"
	withIdentity.ClientProof = "sig-proof-b64url"
	withIdentity.ClientProofIssuedAt = "2026-12-12T11:45:00Z"

	rawWithID, err := v1.EncodeJSONFrame(v1.FramePairRequest, 0, v1.FlagFin, withIdentity)
	if err != nil {
		t.Fatalf("encode device identity pair request: %v", err)
	}
	frameWithID, err := v1.DecodeFrame(rawWithID)
	if err != nil {
		t.Fatalf("decode device identity pair request: %v", err)
	}
	decoded, err := v1.DecodeJSONPayload[v1.PairRequestPayload](frameWithID)
	if err != nil {
		t.Fatalf("decode typed pair request: %v", err)
	}
	if decoded != withIdentity {
		t.Fatalf("round-trip mismatch: want=%+v got=%+v", withIdentity, decoded)
	}
}

func TestDeviceAuthFramesTypedRoundTrip(t *testing.T) {
	for _, ft := range []v1.FrameType{
		v1.FrameDeviceAuthChallenge,
		v1.FrameDeviceAuthChallengeResult,
		v1.FrameDeviceAuthExchange,
		v1.FrameDeviceAuthExchangeResult,
	} {
		if !v1.IsValidFrameType(ft) {
			t.Fatalf("expected frame type %d to be valid", ft)
		}
	}

	chal := v1.DeviceAuthChallengePayload{
		RequestID:      "req-1",
		ClientDeviceID: "and-9f8e7d6c5b4a3210",
		AccessMode:     "gate",
	}
	rawChal, err := v1.EncodeJSONFrame(v1.FrameDeviceAuthChallenge, 0, v1.FlagFin, chal)
	if err != nil {
		t.Fatalf("encode challenge: %v", err)
	}
	fChal, err := v1.DecodeFrame(rawChal)
	if err != nil {
		t.Fatalf("decode challenge frame: %v", err)
	}
	gotChal, err := v1.DecodeJSONPayload[v1.DeviceAuthChallengePayload](fChal)
	if err != nil || gotChal != chal {
		t.Fatalf("challenge round-trip mismatch: want=%+v got=%+v err=%v", chal, gotChal, err)
	}

	chalErr := v1.DeviceAuthChallengeResultPayload{
		RequestID: "req-1",
		OK:        false,
		ErrorCode: string(v1.CodeDeviceNotTrusted),
	}
	rawChalErr, err := v1.EncodeJSONFrame(v1.FrameDeviceAuthChallengeResult, 0, v1.FlagFin, chalErr)
	if err != nil {
		t.Fatalf("encode challenge error result: %v", err)
	}
	fChalErr, err := v1.DecodeFrame(rawChalErr)
	if err != nil {
		t.Fatalf("decode challenge error frame: %v", err)
	}
	gotChalErr, err := v1.DecodeJSONPayload[v1.DeviceAuthChallengeResultPayload](fChalErr)
	if err != nil || gotChalErr != chalErr {
		t.Fatalf("challenge error round-trip mismatch: want=%+v got=%+v err=%v", chalErr, gotChalErr, err)
	}

	exch := v1.DeviceAuthExchangePayload{
		RequestID:      "req-2",
		ChallengeID:    "chl_123",
		ClientDeviceID: "and-9f8e7d6c5b4a3210",
		Signature:      "sig_abc",
		AccessMode:     "gate",
	}
	rawExch, err := v1.EncodeJSONFrame(v1.FrameDeviceAuthExchange, 0, v1.FlagFin, exch)
	if err != nil {
		t.Fatalf("encode exchange: %v", err)
	}
	fExch, err := v1.DecodeFrame(rawExch)
	if err != nil {
		t.Fatalf("decode exchange frame: %v", err)
	}
	gotExch, err := v1.DecodeJSONPayload[v1.DeviceAuthExchangePayload](fExch)
	if err != nil || gotExch != exch {
		t.Fatalf("exchange round-trip mismatch: want=%+v got=%+v err=%v", exch, gotExch, err)
	}

	exchOK := v1.DeviceAuthExchangeResultPayload{
		RequestID:      "req-2",
		OK:             true,
		GrantID:        "grant-99",
		DeviceToken:    "tok-99",
		ServerDeviceID: "pc-home-01",
	}
	rawExchOK, err := v1.EncodeJSONFrame(v1.FrameDeviceAuthExchangeResult, 0, v1.FlagFin, exchOK)
	if err != nil {
		t.Fatalf("encode exchange result: %v", err)
	}
	fExchOK, err := v1.DecodeFrame(rawExchOK)
	if err != nil {
		t.Fatalf("decode exchange result frame: %v", err)
	}
	gotExchOK, err := v1.DecodeJSONPayload[v1.DeviceAuthExchangeResultPayload](fExchOK)
	if err != nil || gotExchOK != exchOK {
		t.Fatalf("exchange result round-trip mismatch: want=%+v got=%+v err=%v", exchOK, gotExchOK, err)
	}
}

func TestIsValidClientDeviceID(t *testing.T) {
	valid := []string{"abcd", "and-9f8e7d6c5b4a3210", "workpc_01-AZ", "a234567890123456789012345678901234567890123456789012345678901234"}
	for _, id := range valid {
		if !v1.IsValidClientDeviceID(id) {
			t.Fatalf("expected valid clientDeviceId %q", id)
		}
	}
	invalid := []string{"", "abc", "bad id", "bad/id", "a2345678901234567890123456789012345678901234567890123456789012345"}
	for _, id := range invalid {
		if v1.IsValidClientDeviceID(id) {
			t.Fatalf("expected invalid clientDeviceId %q", id)
		}
	}
}
