package config_test

import (
	"bytes"
	"crypto/tls"
	"log/slog"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"conflua/gate/internal/config"
	v1 "conflua/gate/protocol/v1"
)

func TestConfigValidationModes(t *testing.T) {
	// Missing TLS, trustedProxy, and allowInsecureHttp must fail.
	cfg := config.Default()
	if err := cfg.Validate(); err == nil {
		t.Fatal("expected error when no TLS or proxy mode configured")
	}

	// Partial TLS flags must fail.
	partial := config.Default()
	partial.TLS.CertFile = "cert.pem"
	if err := partial.Validate(); err == nil {
		t.Fatal("expected error when only certFile is set")
	}

	// Direct TLS mode passes.
	direct := config.Default()
	direct.TLS.CertFile = "cert.pem"
	direct.TLS.KeyFile = "key.pem"
	if err := direct.Validate(); err != nil {
		t.Fatalf("direct TLS validation failed: %v", err)
	}

	// Direct TLS + TrustedProxy mutually exclusive.
	both := direct
	both.TrustedProxy = true
	both.PublicOrigin = "https://gate.example.com"
	if err := both.Validate(); err == nil {
		t.Fatal("expected error when both direct TLS and trustedProxy are set")
	}

	// TrustedProxy without https publicOrigin must fail.
	proxyNoOrigin := config.Default()
	proxyNoOrigin.TrustedProxy = true
	if err := proxyNoOrigin.Validate(); err == nil {
		t.Fatal("expected error when trustedProxy lacks publicOrigin")
	}

	proxyHTTPOrigin := config.Default()
	proxyHTTPOrigin.TrustedProxy = true
	proxyHTTPOrigin.PublicOrigin = "http://gate.example.com"
	if err := proxyHTTPOrigin.Validate(); err == nil {
		t.Fatal("expected error when trustedProxy uses http:// origin without allowInsecureHttp")
	}

	// Valid trustedProxy mode.
	proxyOK := config.Default()
	proxyOK.TrustedProxy = true
	proxyOK.PublicOrigin = "https://gate.example.com/"
	proxyOK.TrustedProxyCIDRs = []string{"10.0.0.0/8", "127.0.0.1"}
	if err := proxyOK.Validate(); err != nil {
		t.Fatalf("trustedProxy validation failed: %v", err)
	}
	if proxyOK.PublicOrigin != "https://gate.example.com" {
		t.Fatalf("unexpected normalized publicOrigin: %s", proxyOK.PublicOrigin)
	}

	// Origin & Secure enforcement in trustedProxy mode.
	req := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:8443/api/room", nil)
	req.RemoteAddr = "10.1.2.3:50000"
	req.Header.Set("Origin", "https://gate.example.com")
	req.Header.Set("X-Forwarded-Proto", "https")
	req.Header.Set("X-Forwarded-For", "203.0.113.9, 10.1.2.3")
	if !proxyOK.OriginAllowed(req) {
		t.Fatal("expected matching origin in trustedProxy mode")
	}
	if !proxyOK.IsSecureRequest(req) {
		t.Fatal("expected secure request via trustedProxy")
	}
	if gotIP := proxyOK.ClientIP(req); gotIP != "203.0.113.9" {
		t.Fatalf("unexpected client IP: %s", gotIP)
	}

	badOrigin := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:8443/api/room", nil)
	badOrigin.Header.Set("Origin", "https://evil.example.com")
	if proxyOK.OriginAllowed(badOrigin) {
		t.Fatal("expected cross-origin request to be rejected")
	}

	// Traefik / reverse proxies set X-Forwarded-Proto: wss (or comma-separated wss,https) on TLS WebSocket upgrades.
	wsReq := httptest.NewRequest(http.MethodGet, "http://127.0.0.1:8443/api/channel/c1/event/stream", nil)
	wsReq.RemoteAddr = "10.1.2.3:50001"
	wsReq.Header.Set("Origin", "https://gate.example.com")
	wsReq.Header.Set("X-Forwarded-Proto", "wss")
	if !proxyOK.OriginAllowed(wsReq) {
		t.Fatal("expected matching origin with X-Forwarded-Proto: wss to be allowed")
	}
	wsReqMulti := httptest.NewRequest(http.MethodGet, "http://127.0.0.1:8443/api/channel/c1/event/stream", nil)
	wsReqMulti.RemoteAddr = "10.1.2.3:50002"
	wsReqMulti.Header.Set("Origin", "https://gate.example.com")
	wsReqMulti.Header.Set("X-Forwarded-Proto", "wss, https")
	if !proxyOK.OriginAllowed(wsReqMulti) {
		t.Fatal("expected matching origin with X-Forwarded-Proto: wss, https to be allowed")
	}
	wsReqInsecure := httptest.NewRequest(http.MethodGet, "http://127.0.0.1:8443/api/channel/c1/event/stream", nil)
	wsReqInsecure.RemoteAddr = "10.1.2.3:50003"
	wsReqInsecure.Header.Set("Origin", "https://gate.example.com")
	wsReqInsecure.Header.Set("X-Forwarded-Proto", "ws")
	if proxyOK.OriginAllowed(wsReqInsecure) {
		t.Fatal("expected insecure X-Forwarded-Proto: ws to be rejected in trustedProxy HTTPS mode")
	}

	// Direct TLS request origin check without PublicOrigin.
	directLocal := direct
	tlsReq := httptest.NewRequest(http.MethodPost, "https://localhost:8443/api/room", nil)
	tlsReq.Host = "localhost:8443"
	tlsReq.TLS = &tls.ConnectionState{}
	tlsReq.Header.Set("Origin", "https://localhost:8443")
	if !directLocal.OriginAllowed(tlsReq) {
		t.Fatal("expected same-origin direct TLS request to succeed")
	}
}

func TestInstanceStoreLifecycleAndZeroPlaintextPersistence(t *testing.T) {
	dir := t.TempDir()
	path := filepath.Join(dir, "instances.json")

	store, err := config.OpenInstanceStore(path)
	if err != nil {
		t.Fatalf("open empty store: %v", err)
	}

	cfg1, err := store.Add("pc-home-01", "https://gate.example.com")
	if err != nil {
		t.Fatalf("add instance: %v", err)
	}
	if cfg1.ServerDeviceID != "pc-home-01" || cfg1.GateURL != "https://gate.example.com" || cfg1.DeviceSecret == "" {
		t.Fatalf("unexpected connect config: %+v", cfg1)
	}
	if !store.AuthenticateOrRegister("pc-home-01", cfg1.DeviceSecret, false, 0) {
		t.Fatal("expected issued secret to verify")
	}
	if store.AuthenticateOrRegister("pc-home-01", "wrong-secret", false, 0) {
		t.Fatal("expected wrong secret to fail")
	}

	// Plaintext secret must never exist in file on disk.
	rawDisk, err := os.ReadFile(path)
	if err != nil {
		t.Fatalf("read instances file: %v", err)
	}
	if strings.Contains(string(rawDisk), cfg1.DeviceSecret) {
		t.Fatal("plaintext instance secret must never be persisted to disk")
	}

	// Duplicate add fails.
	if _, err := store.Add("pc-home-01", "https://gate.example.com"); err == nil {
		t.Fatal("expected duplicate instance add error")
	}

	// Rotate invalidates previous secret and issues a fresh secret.
	cfg2, err := store.Rotate("pc-home-01", "https://gate.example.com")
	if err != nil {
		t.Fatalf("rotate instance: %v", err)
	}
	if cfg2.DeviceSecret == cfg1.DeviceSecret {
		t.Fatal("expected rotated secret to differ")
	}
	if store.AuthenticateOrRegister("pc-home-01", cfg1.DeviceSecret, false, 0) {
		t.Fatal("old secret must fail after rotate")
	}
	if !store.AuthenticateOrRegister("pc-home-01", cfg2.DeviceSecret, false, 0) {
		t.Fatal("new secret must verify after rotate")
	}

	// Reload from disk preserves hashed credentials.
	reloaded, err := config.OpenInstanceStore(path)
	if err != nil {
		t.Fatalf("reopen instances file: %v", err)
	}
	if !reloaded.AuthenticateOrRegister("pc-home-01", cfg2.DeviceSecret, false, 0) {
		t.Fatal("reloaded store failed to verify rotated secret")
	}

	// Revoke disables verification & active check.
	if err := reloaded.Revoke("pc-home-01"); err != nil {
		t.Fatalf("revoke instance: %v", err)
	}
	if reloaded.HasActiveInstance("pc-home-01") {
		t.Fatal("revoked instance must not be active")
	}
	if reloaded.AuthenticateOrRegister("pc-home-01", cfg2.DeviceSecret, false, 0) {
		t.Fatal("revoked instance secret must be rejected")
	}
	list := reloaded.List()
	if len(list) != 1 || list[0].Status != "revoked" {
		t.Fatalf("unexpected instance summary list: %+v", list)
	}
}

func TestConfigEnvOverridesAndSmartTrustedProxyDefault(t *testing.T) {
	t.Setenv("CONFLUA_GATE_PUBLIC_ORIGIN", "https://conflua.example.com/")
	t.Setenv("CONFLUA_GATE_ALLOW_HTTP", "false")
	t.Setenv("CONFLUA_GATE_AUTO_REGISTER", "false")
	t.Setenv("CONFLUA_GATE_MAX_INSTANCES", "256")
	t.Setenv("CONFLUA_GATE_PORTAL_DIR", "/srv/conflua/portal")
	t.Setenv("CONFLUA_GATE_DOCS_DIR", "/srv/conflua/docs")

	cfg := config.Default()
	if err := cfg.ApplyEnv(); err != nil {
		t.Fatalf("ApplyEnv failed: %v", err)
	}
	if err := cfg.Validate(); err != nil {
		t.Fatalf("Validate with only CONFLUA_GATE_PUBLIC_ORIGIN failed: %v", err)
	}
	if !cfg.TrustedProxy {
		t.Fatal("expected TrustedProxy=true to be inferred when only https CONFLUA_GATE_PUBLIC_ORIGIN is set")
	}
	if cfg.PublicOrigin != "https://conflua.example.com" {
		t.Fatalf("unexpected publicOrigin: %s", cfg.PublicOrigin)
	}
	if cfg.AutoRegister {
		t.Fatal("expected CONFLUA_GATE_AUTO_REGISTER=false to disable auto-register")
	}
	if cfg.PortalDir != "/srv/conflua/portal" || cfg.DocsDir != "/srv/conflua/docs" {
		t.Fatalf("unexpected portal/docs dir overrides: portal=%q docs=%q", cfg.PortalDir, cfg.DocsDir)
	}
	if cfg.MaxRegisteredInstances != 256 {
		t.Fatalf("expected CONFLUA_GATE_MAX_INSTANCES=256, got %d", cfg.MaxRegisteredInstances)
	}

	// Invalid CONFLUA_GATE_MAX_INSTANCES must fail.
	t.Setenv("CONFLUA_GATE_MAX_INSTANCES", "0")
	badMaxCfg := config.Default()
	if err := badMaxCfg.ApplyEnv(); err == nil {
		t.Fatal("expected ApplyEnv to reject CONFLUA_GATE_MAX_INSTANCES=0")
	}
	t.Setenv("CONFLUA_GATE_MAX_INSTANCES", "")

	// HTTP toggle mode requires no PUBLIC_ORIGIN or TLS certs.
	t.Setenv("CONFLUA_GATE_PUBLIC_ORIGIN", "")
	t.Setenv("CONFLUA_GATE_ALLOW_HTTP", "true")
	t.Setenv("CONFLUA_GATE_AUTO_REGISTER", "true")
	httpCfg := config.Default()
	if err := httpCfg.ApplyEnv(); err != nil {
		t.Fatalf("ApplyEnv HTTP mode failed: %v", err)
	}
	if err := httpCfg.Validate(); err != nil {
		t.Fatalf("Validate with CONFLUA_GATE_ALLOW_HTTP=true failed: %v", err)
	}
	if !httpCfg.AllowInsecureHTTP || !httpCfg.AutoRegister {
		t.Fatalf("unexpected HTTP config: %+v", httpCfg)
	}
}

func TestInstanceStoreAutoRegisterTOFUAndRevokeLockout(t *testing.T) {
	dir := t.TempDir()
	path := filepath.Join(dir, "instances.json")

	store, err := config.OpenInstanceStore(path)
	if err != nil {
		t.Fatalf("open store: %v", err)
	}

	secret1 := "auto_generated_secret_token_1234567890"
	// Weak secret rejected even when autoRegister=true.
	if store.AuthenticateOrRegister("pc-tofu-01", "short", true, 2) {
		t.Fatal("expected weak secret to be rejected")
	}
	// Disabled autoRegister rejects unseen instance.
	if store.AuthenticateOrRegister("pc-tofu-01", secret1, false, 2) {
		t.Fatal("expected unseen instance to be rejected when autoRegister=false")
	}
	// First connect registers SHA-256 digest on disk.
	if !store.AuthenticateOrRegister("pc-tofu-01", secret1, true, 2) {
		t.Fatal("expected first TOFU connect to succeed")
	}
	rawDisk, err := os.ReadFile(path)
	if err != nil {
		t.Fatalf("read instances file: %v", err)
	}
	if strings.Contains(string(rawDisk), secret1) {
		t.Fatal("plaintext secret must never be written to instances.json")
	}
	// Matching reconnect succeeds even with autoRegister=false.
	if !store.AuthenticateOrRegister("pc-tofu-01", secret1, false, 2) {
		t.Fatal("expected registered instance reconnect to succeed")
	}
	// Different secret for same ID must fail (anti-hijack).
	if store.AuthenticateOrRegister("pc-tofu-01", "attacker_different_secret_987654321", true, 2) {
		t.Fatal("expected mismatched secret for registered instance to fail")
	}
	// Max instances cap enforced.
	if !store.AuthenticateOrRegister("pc-tofu-02", "second_machine_secret_token_12345678", true, 2) {
		t.Fatal("expected second instance within cap to register")
	}
	if store.AuthenticateOrRegister("pc-tofu-03", "third_machine_secret_token_123456789", true, 2) {
		t.Fatal("expected third instance exceeding maxInstances=2 to fail")
	}
	// Revoked ID cannot be re-registered even with autoRegister=true.
	if err := store.Revoke("pc-tofu-01"); err != nil {
		t.Fatalf("revoke: %v", err)
	}
	if store.AuthenticateOrRegister("pc-tofu-01", secret1, true, 16) {
		t.Fatal("revoked instance must never re-authenticate or re-register")
	}
}

func TestInstanceAuthLogsStructuredReasonsWithoutSecrets(t *testing.T) {
	var buf bytes.Buffer
	prev := slog.Default()
	slog.SetDefault(slog.New(slog.NewTextHandler(&buf, &slog.HandlerOptions{Level: slog.LevelInfo})))
	t.Cleanup(func() { slog.SetDefault(prev) })

	dir := t.TempDir()
	store, err := config.OpenInstanceStore(filepath.Join(dir, "instances.json"))
	if err != nil {
		t.Fatalf("open store: %v", err)
	}
	secret := "top_secret_never_logged_1234567890"
	wrongSecret := "wrong_secret_never_logged_09876543"

	store.AuthenticateOrRegister("pc-log-01", secret, false, 16)
	store.AuthenticateOrRegister("pc-log-01", secret, true, 16)
	store.AuthenticateOrRegister("pc-log-01", wrongSecret, true, 16)

	logs := buf.String()
	for _, want := range []string{"auto_register_disabled", "tunnel instance auto-registered", "secret_mismatch"} {
		if !strings.Contains(logs, want) {
			t.Fatalf("expected slog output to contain %q, got:\n%s", want, logs)
		}
	}
	for _, forbidden := range []string{secret, wrongSecret} {
		if strings.Contains(logs, forbidden) {
			t.Fatalf("slog output leaked plaintext secret %q:\n%s", forbidden, logs)
		}
	}
}

func TestConfigPairingTTLBounds(t *testing.T) {
	if config.MaxPairingTTL != 3*time.Minute {
		t.Fatalf("expected MaxPairingTTL=3m, got %s", config.MaxPairingTTL)
	}
	def := config.Default()
	if def.PairingTTL != 120*time.Second {
		t.Fatalf("expected default PairingTTL=120s, got %s", def.PairingTTL)
	}
	if def.PairingTTL > config.MaxPairingTTL {
		t.Fatalf("default PairingTTL %s exceeds MaxPairingTTL %s", def.PairingTTL, config.MaxPairingTTL)
	}
	if v1.PairingTTLSeconds > v1.MaxPairingTTLSeconds || v1.MaxPairingTTLSeconds != 180 {
		t.Fatalf("unexpected protocol pairing TTL constants: default=%d max=%d", v1.PairingTTLSeconds, v1.MaxPairingTTLSeconds)
	}

	atMax := config.Default()
	atMax.AllowInsecureHTTP = true
	atMax.PairingTTL = 3 * time.Minute
	if err := atMax.Validate(); err != nil {
		t.Fatalf("expected PairingTTL=3m to be valid, got %v", err)
	}

	overMax := config.Default()
	overMax.AllowInsecureHTTP = true
	overMax.PairingTTL = 181 * time.Second
	if err := overMax.Validate(); err == nil {
		t.Fatal("expected Validate to fail when PairingTTL exceeds 3m")
	}

	zeroTTL := config.Default()
	zeroTTL.AllowInsecureHTTP = true
	zeroTTL.PairingTTL = 0
	if err := zeroTTL.Validate(); err != nil {
		t.Fatalf("expected zero PairingTTL to fall back to default, got %v", err)
	}
	if zeroTTL.PairingTTL != 120*time.Second {
		t.Fatalf("expected default PairingTTL=120s after Validate, got %s", zeroTTL.PairingTTL)
	}
}
