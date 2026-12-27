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
	for _, route := range []string{"/", "/remote", "/remote/pair?device=pc-home-01", "/channel/0SD123", "/static/", "/static"} {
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
		if !strings.Contains(csp, "img-src 'self' data: blob: https:") {
			t.Fatalf("expected img-src to allow third-party https images without http/wildcard, got %q", csp)
		}
		if got := rec.Header().Get("Referrer-Policy"); got != "no-referrer" {
			t.Fatalf("expected Referrer-Policy no-referrer, got %q", got)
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
	req := httptest.NewRequest(http.MethodGet, "/remote/pair?device=pc-home-01", nil)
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

func TestPortalAndDocsRoutingPreservesSPAAndPerFileCSP(t *testing.T) {
	webDir := t.TempDir()
	portalDir := t.TempDir()
	docsDir := t.TempDir()

	// Web App dist
	if err := os.MkdirAll(filepath.Join(webDir, "assets"), 0o755); err != nil {
		t.Fatal(err)
	}
	webHTML := `<!doctype html><html><head><script>window.__web=1;</script></head><body><div id="app">web-spa</div></body></html>`
	if err := os.WriteFile(filepath.Join(webDir, "index.html"), []byte(webHTML), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(webDir, "assets", "app.js"), []byte("console.log('web');"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(webDir, "sw.js"), []byte("self.skipWaiting();"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(webDir, "manifest.webmanifest"), []byte(`{"start_url":"/"}`), 0o644); err != nil {
		t.Fatal(err)
	}

	// Portal dist
	if err := os.MkdirAll(filepath.Join(portalDir, "en"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.MkdirAll(filepath.Join(portalDir, "portal"), 0o755); err != nil {
		t.Fatal(err)
	}
	zhPortalHTML := `<!doctype html><html lang="zh-CN"><head><script>window.__portal="zh";</script></head><body>portal-zh</body></html>`
	enPortalHTML := `<!doctype html><html lang="en"><head><script>window.__portal="en";</script></head><body>portal-en</body></html>`
	if err := os.WriteFile(filepath.Join(portalDir, "index.html"), []byte(zhPortalHTML), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(portalDir, "en", "index.html"), []byte(enPortalHTML), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(portalDir, "portal", "portal.css"), []byte("body{color:#000}"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(portalDir, "manifest.webmanifest"), []byte(`{"start_url":"/connections"}`), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(portalDir, "robots.txt"), []byte("User-agent: *\nAllow: /\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(portalDir, "sitemap.xml"), []byte("<urlset></urlset>"), 0o644); err != nil {
		t.Fatal(err)
	}

	// Docs dist
	if err := os.MkdirAll(filepath.Join(docsDir, "en"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.MkdirAll(filepath.Join(docsDir, "assets"), 0o755); err != nil {
		t.Fatal(err)
	}
	docsIndexHTML := `<!doctype html><html><head><script>window.__docs=1;</script></head><body>docs-zh</body></html>`
	docsEnHTML := `<!doctype html><html><head><script>window.__docs="en";</script></head><body>docs-en</body></html>`
	docs404HTML := `<!doctype html><html><body>docs-404</body></html>`
	if err := os.WriteFile(filepath.Join(docsDir, "index.html"), []byte(docsIndexHTML), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(docsDir, "en", "index.html"), []byte(docsEnHTML), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(docsDir, "404.html"), []byte(docs404HTML), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(docsDir, "assets", "chunk.js"), []byte("export const ok = 1;"), 0o644); err != nil {
		t.Fatal(err)
	}

	h, err := static.NewHandlerWithOptions(static.Options{
		StaticDir: webDir,
		PortalDir: portalDir,
		DocsDir:   docsDir,
	})
	if err != nil {
		t.Fatal(err)
	}

	// 1. Bare root serves zh portal with its own inline script hash.
	rootRec := httptest.NewRecorder()
	h.ServeHTTP(rootRec, httptest.NewRequest(http.MethodGet, "/", nil))
	if rootRec.Code != http.StatusOK || !strings.Contains(rootRec.Body.String(), "portal-zh") {
		t.Fatalf("expected zh portal at /, got status=%d body=%q", rootRec.Code, rootRec.Body.String())
	}
	portalCSP := rootRec.Header().Get("Content-Security-Policy")
	if !strings.Contains(portalCSP, "'sha256-") || strings.Contains(strings.Split(portalCSP, "style-src")[0], "'unsafe-inline'") {
		t.Fatalf("unexpected portal CSP: %q", portalCSP)
	}

	// 2. /en redirects to /en/; /en/ serves English portal with a distinct CSP hash.
	enRedir := httptest.NewRecorder()
	h.ServeHTTP(enRedir, httptest.NewRequest(http.MethodGet, "/en", nil))
	if enRedir.Code != http.StatusMovedPermanently || enRedir.Header().Get("Location") != "/en/" {
		t.Fatalf("expected 301 /en -> /en/, got %d %q", enRedir.Code, enRedir.Header().Get("Location"))
	}
	enRec := httptest.NewRecorder()
	h.ServeHTTP(enRec, httptest.NewRequest(http.MethodGet, "/en/", nil))
	if enRec.Code != http.StatusOK || !strings.Contains(enRec.Body.String(), "portal-en") {
		t.Fatalf("expected en portal at /en/, got status=%d", enRec.Code)
	}
	if enRec.Header().Get("Content-Security-Policy") == portalCSP {
		t.Fatal("expected distinct per-HTML inline script hash CSP between zh and en portal pages")
	}

	// 3. Portal assets and SEO files serve directly; missing /portal/* returns 404.
	cssRec := httptest.NewRecorder()
	h.ServeHTTP(cssRec, httptest.NewRequest(http.MethodGet, "/portal/portal.css", nil))
	if cssRec.Code != http.StatusOK || !strings.Contains(cssRec.Body.String(), "body{color:#000}") {
		t.Fatalf("expected portal css 200, got %d", cssRec.Code)
	}
	missingPortal := httptest.NewRecorder()
	h.ServeHTTP(missingPortal, httptest.NewRequest(http.MethodGet, "/portal/missing", nil))
	if missingPortal.Code != http.StatusNotFound {
		t.Fatalf("expected 404 for missing /portal asset, got %d", missingPortal.Code)
	}
	for _, seoPath := range []string{"/robots.txt", "/sitemap.xml"} {
		rec := httptest.NewRecorder()
		h.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, seoPath, nil))
		if rec.Code != http.StatusOK {
			t.Fatalf("expected 200 for %s, got %d", seoPath, rec.Code)
		}
	}

	// 4. Root with ?device= and all Web App routes continue serving SPA with web CSP.
	for _, spaRoute := range []string{"/?device=pc-home-01", "/connections", "/remote", "/remote/pair?device=pc-home-01", "/room/r1", "/channel/c1", "/client-settings"} {
		rec := httptest.NewRecorder()
		h.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, spaRoute, nil))
		if rec.Code != http.StatusOK || !strings.Contains(rec.Body.String(), "web-spa") {
			t.Fatalf("expected web SPA for %s, got status=%d body=%q", spaRoute, rec.Code, rec.Body.String())
		}
		if rec.Header().Get("Content-Security-Policy") == portalCSP {
			t.Fatalf("expected web SPA CSP to differ from portal CSP on %s", spaRoute)
		}
	}

	// 5. Gate manifest override points start_url to /connections on both root and /static paths.
	for _, manifestPath := range []string{"/manifest.webmanifest", "/static/manifest.webmanifest"} {
		rec := httptest.NewRecorder()
		h.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, manifestPath, nil))
		if rec.Code != http.StatusOK || !strings.Contains(rec.Body.String(), `"/connections"`) {
			t.Fatalf("expected portal manifest override for %s, got status=%d body=%q", manifestPath, rec.Code, rec.Body.String())
		}
		if got := rec.Header().Get("Cache-Control"); got != "no-cache" {
			t.Fatalf("expected no-cache for %s, got %q", manifestPath, got)
		}
		if got := rec.Header().Get("Content-Type"); got != "application/manifest+json; charset=utf-8" {
			t.Fatalf("unexpected manifest content-type %q", got)
		}
	}

	// 6. Docs routing: redirects, index, assets, and custom 404 without SPA fallback.
	docsRedir := httptest.NewRecorder()
	h.ServeHTTP(docsRedir, httptest.NewRequest(http.MethodGet, "/docs", nil))
	if docsRedir.Code != http.StatusMovedPermanently || docsRedir.Header().Get("Location") != "/docs/" {
		t.Fatalf("expected 301 /docs -> /docs/, got %d %q", docsRedir.Code, docsRedir.Header().Get("Location"))
	}
	docsEnRedir := httptest.NewRecorder()
	h.ServeHTTP(docsEnRedir, httptest.NewRequest(http.MethodGet, "/docs/en", nil))
	if docsEnRedir.Code != http.StatusMovedPermanently || docsEnRedir.Header().Get("Location") != "/docs/en/" {
		t.Fatalf("expected 301 /docs/en -> /docs/en/, got %d %q", docsEnRedir.Code, docsEnRedir.Header().Get("Location"))
	}
	docsRec := httptest.NewRecorder()
	h.ServeHTTP(docsRec, httptest.NewRequest(http.MethodGet, "/docs/", nil))
	if docsRec.Code != http.StatusOK || !strings.Contains(docsRec.Body.String(), "docs-zh") {
		t.Fatalf("expected docs index at /docs/, got status=%d", docsRec.Code)
	}
	docsAsset := httptest.NewRecorder()
	h.ServeHTTP(docsAsset, httptest.NewRequest(http.MethodGet, "/docs/assets/chunk.js", nil))
	if docsAsset.Code != http.StatusOK || !strings.Contains(docsAsset.Header().Get("Cache-Control"), "immutable") {
		t.Fatalf("expected immutable docs asset, got status=%d cc=%q", docsAsset.Code, docsAsset.Header().Get("Cache-Control"))
	}
	docsMissing := httptest.NewRecorder()
	h.ServeHTTP(docsMissing, httptest.NewRequest(http.MethodGet, "/docs/no-such-page", nil))
	if docsMissing.Code != http.StatusNotFound || !strings.Contains(docsMissing.Body.String(), "docs-404") {
		t.Fatalf("expected 404 docs page, got status=%d body=%q", docsMissing.Code, docsMissing.Body.String())
	}

	// 7. Traversal attacks under /portal and /docs are blocked.
	for _, attack := range []string{"/portal/%2e%2e/secret", "/docs/../secret", "/docs/%2e%2e/secret"} {
		rec := httptest.NewRecorder()
		h.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, attack, nil))
		if rec.Code != http.StatusNotFound {
			t.Fatalf("expected 404 for traversal %s, got %d", attack, rec.Code)
		}
	}
}
