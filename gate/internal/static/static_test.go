package static_test

import (
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"conflua/gate/internal/static"
)

func TestStaticServingSPARefresh404MissingAssetAndStrictCSP(t *testing.T) {
	dir := t.TempDir()
	assetsDir := filepath.Join(dir, "assets")
	if err := os.MkdirAll(assetsDir, 0o755); err != nil {
		t.Fatal(err)
	}
	indexHTML := `<!doctype html><html><head><script>console.log("boot");</script><style>body{margin:0}</style></head><body><div id="app"></div></body></html>`
	if err := os.WriteFile(filepath.Join(dir, "index.html"), []byte(indexHTML), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(assetsDir, "app.js"), []byte("console.log('ok');"), 0o644); err != nil {
		t.Fatal(err)
	}

	h, err := static.NewHandler(dir)
	if err != nil {
		t.Fatal(err)
	}

	// SPA refresh routes and root serve index.html with strict CSP + CORP + frame-ancestors.
	for _, route := range []string{"/", "/remote", "/remote/pair?instance=pc-home-01", "/channel/0SD123", "/static/", "/static"} {
		req := httptest.NewRequest(http.MethodGet, route, nil)
		rec := httptest.NewRecorder()
		h.ServeHTTP(rec, req)
		if rec.Code != http.StatusOK {
			t.Fatalf("route %s expected 200, got %d", route, rec.Code)
		}
		if !strings.Contains(rec.Body.String(), `id="app"`) {
			t.Fatalf("route %s did not return index.html", route)
		}
		csp := rec.Header().Get("Content-Security-Policy")
		if !strings.Contains(csp, "frame-ancestors 'none'") || !strings.Contains(csp, "'sha256-") {
			t.Fatalf("expected strict CSP with script sha256 and frame-ancestors none, got %q", csp)
		}
		if strings.Contains(strings.Split(csp, "style-src")[0], "'unsafe-inline'") {
			t.Fatalf("script-src must not allow unsafe-inline: %q", csp)
		}
		if got := rec.Header().Get("Cross-Origin-Resource-Policy"); got != "same-origin" {
			t.Fatalf("expected CORP same-origin, got %q", got)
		}
		if got := rec.Header().Get("X-Content-Type-Options"); got != "nosniff" {
			t.Fatalf("expected nosniff, got %q", got)
		}
	}

	// Existing static asset serves JS with immutable cache.
	assetReq := httptest.NewRequest(http.MethodGet, "/static/assets/app.js", nil)
	assetRec := httptest.NewRecorder()
	h.ServeHTTP(assetRec, assetReq)
	if assetRec.Code != http.StatusOK || !strings.Contains(assetRec.Body.String(), "console.log('ok')") {
		t.Fatalf("expected static asset 200, got %d", assetRec.Code)
	}

	// Missing static asset or unknown /static/assets/* path returns 404 (not SPA fallback).
	for _, missing := range []string{"/static/missing.js", "/missing.css", "/static/assets/missing", "/static/%2e%2e/secret.txt"} {
		mReq := httptest.NewRequest(http.MethodGet, missing, nil)
		mRec := httptest.NewRecorder()
		h.ServeHTTP(mRec, mReq)
		if mRec.Code != http.StatusNotFound {
			t.Fatalf("missing path %s expected 404, got %d", missing, mRec.Code)
		}
	}
}

func TestPWAStaticHeaders(t *testing.T) {
	dir := t.TempDir()
	for _, filename := range []string{"manifest.webmanifest", "sw.js"} {
		if err := os.WriteFile(filepath.Join(dir, filename), []byte("{}"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	h, err := static.NewHandler(dir)
	if err != nil {
		t.Fatal(err)
	}
	for _, route := range []string{"/sw.js", "/static/sw.js", "/manifest.webmanifest", "/static/manifest.webmanifest"} {
		for _, method := range []string{http.MethodGet, http.MethodHead} {
			t.Run(method+route, func(t *testing.T) {
				rec := httptest.NewRecorder()
				h.ServeHTTP(rec, httptest.NewRequest(method, route, nil))
				if rec.Code != http.StatusOK {
					t.Fatalf("expected 200, got %d", rec.Code)
				}
				if got := rec.Header().Get("Cache-Control"); got != "no-cache" {
					t.Errorf("expected no-cache, got %q", got)
				}
				if strings.HasSuffix(route, ".webmanifest") {
					if got := rec.Header().Get("Content-Type"); got != "application/manifest+json; charset=utf-8" {
						t.Errorf("unexpected manifest Content-Type %q", got)
					}
				}
			})
		}
	}
}

func TestBuiltWebDistSmokeIfPresent(t *testing.T) {
	distDir := filepath.Join("..", "..", "..", "web", "dist")
	if _, err := os.Stat(filepath.Join(distDir, "index.html")); err != nil {
		t.Skip("web/dist not built in workspace; skipping smoke test")
	}
	h, err := static.NewHandler(distDir)
	if err != nil {
		t.Fatal(err)
	}
	req := httptest.NewRequest(http.MethodGet, "/remote/pair?instance=pc-home-01", nil)
	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK || !strings.Contains(rec.Body.String(), "/static/assets/") {
		t.Fatalf("expected built index.html referencing /static/assets/, got status=%d", rec.Code)
	}
	csp := rec.Header().Get("Content-Security-Policy")
	if !strings.Contains(csp, "'sha256-") || !strings.Contains(csp, "style-src 'self' 'unsafe-inline'") {
		t.Fatalf("unexpected built dist CSP: %q", csp)
	}
}
