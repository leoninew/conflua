package config_test

import (
	"crypto/tls"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"conflua/gate/internal/config"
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
	if cfg1.InstanceID != "pc-home-01" || cfg1.GateURL != "https://gate.example.com" || cfg1.InstanceSecret == "" {
		t.Fatalf("unexpected connect config: %+v", cfg1)
	}
	if !store.VerifySecret("pc-home-01", cfg1.InstanceSecret) {
		t.Fatal("expected issued secret to verify")
	}
	if store.VerifySecret("pc-home-01", "wrong-secret") {
		t.Fatal("expected wrong secret to fail")
	}

	// Plaintext secret must never exist in file on disk.
	rawDisk, err := os.ReadFile(path)
	if err != nil {
		t.Fatalf("read instances file: %v", err)
	}
	if strings.Contains(string(rawDisk), cfg1.InstanceSecret) {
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
	if cfg2.InstanceSecret == cfg1.InstanceSecret {
		t.Fatal("expected rotated secret to differ")
	}
	if store.VerifySecret("pc-home-01", cfg1.InstanceSecret) {
		t.Fatal("old secret must fail after rotate")
	}
	if !store.VerifySecret("pc-home-01", cfg2.InstanceSecret) {
		t.Fatal("new secret must verify after rotate")
	}

	// Reload from disk preserves hashed credentials.
	reloaded, err := config.OpenInstanceStore(path)
	if err != nil {
		t.Fatalf("reopen instances file: %v", err)
	}
	if !reloaded.VerifySecret("pc-home-01", cfg2.InstanceSecret) {
		t.Fatal("reloaded store failed to verify rotated secret")
	}

	// Revoke disables verification & active check.
	if err := reloaded.Revoke("pc-home-01"); err != nil {
		t.Fatalf("revoke instance: %v", err)
	}
	if reloaded.HasActiveInstance("pc-home-01") {
		t.Fatal("revoked instance must not be active")
	}
	if reloaded.VerifySecret("pc-home-01", cfg2.InstanceSecret) {
		t.Fatal("revoked instance secret must be rejected")
	}
	list := reloaded.List()
	if len(list) != 1 || list[0].Status != "revoked" {
		t.Fatalf("unexpected instance summary list: %+v", list)
	}
}
