package static

import (
	"crypto/sha256"
	"encoding/base64"
	"mime"
	"net/http"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"strings"
	"sync"

	v1 "conflua/gate/protocol/v1"
)

const (
	cfAnalyticsScriptOrigin  = "https://static.cloudflareinsights.com"
	cfAnalyticsConnectOrigin = "https://cloudflareinsights.com"
)

var inlineScriptRe = regexp.MustCompile(`(?is)<script([^>]*)>(.*?)</script>`)
var scriptSrcAttrRe = regexp.MustCompile(`(?i)\bsrc\s*=`)
var cfAnalyticsScriptSrcRe = regexp.MustCompile(`(?i)\bsrc\s*=\s*(?:"https://static\.cloudflareinsights\.com/beacon\.min\.js(?:[/?#][^"]*)?"|'https://static\.cloudflareinsights\.com/beacon\.min\.js(?:[/?#][^']*)?')`)

type Options struct {
	StaticDir string
	PortalDir string
	DocsDir   string
}

type cspCacheEntry struct {
	modUnix int64
	size    int64
	csp     string
}

type Handler struct {
	rootAbs   string
	portalAbs string
	docsAbs   string

	mu       sync.RWMutex
	cspCache map[string]cspCacheEntry
}

func NewHandler(staticDir string) (*Handler, error) {
	return NewHandlerWithOptions(Options{StaticDir: staticDir})
}

func NewHandlerWithOptions(opts Options) (*Handler, error) {
	abs, err := filepath.Abs(opts.StaticDir)
	if err != nil {
		return nil, err
	}
	var portalAbs string
	if trimmed := strings.TrimSpace(opts.PortalDir); trimmed != "" {
		portalAbs, err = filepath.Abs(trimmed)
		if err != nil {
			return nil, err
		}
	}
	var docsAbs string
	if trimmed := strings.TrimSpace(opts.DocsDir); trimmed != "" {
		docsAbs, err = filepath.Abs(trimmed)
		if err != nil {
			return nil, err
		}
	}
	return &Handler{
		rootAbs:   abs,
		portalAbs: portalAbs,
		docsAbs:   docsAbs,
		cspCache:  make(map[string]cspCacheEntry),
	}, nil
}

func (h *Handler) BuildCSP() string {
	return h.BuildCSPForFile(filepath.Join(h.rootAbs, "index.html"))
}

func (h *Handler) BuildCSPForFile(htmlPath string) string {
	info, err := os.Stat(htmlPath)
	var modUnix int64
	var size int64
	if err == nil {
		modUnix = info.ModTime().UnixNano()
		size = info.Size()
	}

	h.mu.RLock()
	if entry, ok := h.cspCache[htmlPath]; ok && entry.csp != "" && entry.modUnix == modUnix && entry.size == size {
		h.mu.RUnlock()
		return entry.csp
	}
	h.mu.RUnlock()

	scriptHashes := ""
	allowCloudflareAnalytics := false
	if raw, readErr := os.ReadFile(htmlPath); readErr == nil {
		var hashes []string
		seen := make(map[string]struct{})
		for _, match := range inlineScriptRe.FindAllSubmatch(raw, -1) {
			attrs := match[1]
			body := match[2]
			if scriptSrcAttrRe.Match(attrs) {
				if cfAnalyticsScriptSrcRe.Match(attrs) {
					allowCloudflareAnalytics = true
				}
				continue
			}
			if len(body) == 0 {
				continue
			}
			sum := sha256.Sum256(body)
			token := "'sha256-" + base64.StdEncoding.EncodeToString(sum[:]) + "'"
			if _, dup := seen[token]; dup {
				continue
			}
			seen[token] = struct{}{}
			hashes = append(hashes, token)
		}
		if len(hashes) > 0 {
			scriptHashes = " " + strings.Join(hashes, " ")
		}
	}

	scriptSrc := "script-src 'self'" + scriptHashes
	connectSrc := "connect-src 'self' ws: wss:"
	if allowCloudflareAnalytics {
		scriptSrc += " " + cfAnalyticsScriptOrigin
		connectSrc += " " + cfAnalyticsConnectOrigin
	}

	csp := strings.Join([]string{
		"default-src 'self'",
		scriptSrc,
		"style-src 'self' 'unsafe-inline'",
		"img-src 'self' data: blob: https:",
		"font-src 'self' data:",
		connectSrc,
		"object-src 'none'",
		"base-uri 'self'",
		"form-action 'self'",
		"frame-ancestors 'none'",
	}, "; ")

	h.mu.Lock()
	h.cspCache[htmlPath] = cspCacheEntry{
		modUnix: modUnix,
		size:    size,
		csp:     csp,
	}
	h.mu.Unlock()
	return csp
}

func (h *Handler) applySecurityHeaders(w http.ResponseWriter, csp string) {
	hdr := w.Header()
	hdr.Set("Content-Security-Policy", csp)
	hdr.Set("X-Frame-Options", "DENY")
	hdr.Set("Cross-Origin-Resource-Policy", "same-origin")
	hdr.Set("X-Content-Type-Options", "nosniff")
	hdr.Set("Referrer-Policy", "no-referrer")
}

func (h *Handler) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	h.applySecurityHeaders(w, h.BuildCSP())
	if r.Method != http.MethodGet && r.Method != http.MethodHead {
		w.WriteHeader(http.StatusMethodNotAllowed)
		return
	}

	rawEscaped := r.URL.EscapedPath()
	lowerEscaped := strings.ToLower(rawEscaped)
	if strings.Contains(lowerEscaped, "%2f") ||
		strings.Contains(lowerEscaped, "%5c") ||
		strings.Contains(lowerEscaped, "%00") ||
		strings.Contains(r.URL.Path, "\\") ||
		strings.Contains(r.URL.Path, "\x00") {
		http.NotFound(w, r)
		return
	}
	for _, seg := range strings.Split(r.URL.Path, "/") {
		if seg == ".." {
			http.NotFound(w, r)
			return
		}
	}

	reqPath := path.Clean("/" + r.URL.Path)
	hasTrailingSlash := strings.HasSuffix(r.URL.Path, "/")

	if h.docsAbs != "" && (reqPath == "/docs" || strings.HasPrefix(reqPath, "/docs/")) {
		h.serveDocs(w, r, reqPath, hasTrailingSlash)
		return
	}

	if h.portalAbs != "" && h.tryServePortal(w, r, reqPath, hasTrailingSlash) {
		return
	}

	rel := strings.TrimPrefix(reqPath, "/")
	if rel == "static" {
		rel = ""
	} else if strings.HasPrefix(rel, "static/") {
		rel = strings.TrimPrefix(rel, "static/")
	}

	if rel != "" {
		candidate := filepath.Join(h.rootAbs, filepath.FromSlash(rel))
		if isInsideDir(h.rootAbs, candidate) {
			if info, err := os.Stat(candidate); err == nil && !info.IsDir() {
				if strings.HasPrefix(rel, "assets/") {
					w.Header().Set("Cache-Control", "public, max-age=31536000, immutable")
				} else if rel == "index.html" || rel == "sw.js" || rel == "manifest.webmanifest" {
					w.Header().Set("Cache-Control", "no-cache")
				} else {
					w.Header().Set("Cache-Control", "public, max-age=3600")
				}
				h.serveFile(w, r, candidate)
				return
			}
		}
		if path.Ext(rel) != "" || rel == "assets" || strings.HasPrefix(rel, "assets/") {
			http.NotFound(w, r)
			return
		}
	}

	indexFile := filepath.Join(h.rootAbs, "index.html")
	info, err := os.Stat(indexFile)
	if err != nil || info.IsDir() {
		http.NotFound(w, r)
		return
	}
	w.Header().Set("Cache-Control", "no-cache")
	h.serveFile(w, r, indexFile)
}

func (h *Handler) tryServePortal(w http.ResponseWriter, r *http.Request, reqPath string, hasTrailingSlash bool) bool {
	if reqPath == "/" && !r.URL.Query().Has(v1.DeviceQueryParam) {
		indexFile := filepath.Join(h.portalAbs, "index.html")
		if isRegularFile(indexFile) {
			w.Header().Set("Cache-Control", "no-cache")
			h.serveFile(w, r, indexFile)
			return true
		}
		return false
	}

	if reqPath == "/en" {
		indexFile := filepath.Join(h.portalAbs, "en", "index.html")
		if !isRegularFile(indexFile) {
			return false
		}
		if !hasTrailingSlash {
			http.Redirect(w, r, "/en/", http.StatusMovedPermanently)
			return true
		}
		w.Header().Set("Cache-Control", "no-cache")
		h.serveFile(w, r, indexFile)
		return true
	}

	if reqPath == "/portal" || strings.HasPrefix(reqPath, "/portal/") {
		rel := strings.TrimPrefix(reqPath, "/")
		candidate := filepath.Join(h.portalAbs, filepath.FromSlash(rel))
		if isInsideDir(h.portalAbs, candidate) && isRegularFile(candidate) {
			if strings.EqualFold(filepath.Ext(candidate), ".html") {
				w.Header().Set("Cache-Control", "no-cache")
			} else {
				w.Header().Set("Cache-Control", "public, max-age=3600")
			}
			h.serveFile(w, r, candidate)
			return true
		}
		http.NotFound(w, r)
		return true
	}

	if reqPath == "/robots.txt" || reqPath == "/sitemap.xml" {
		candidate := filepath.Join(h.portalAbs, strings.TrimPrefix(reqPath, "/"))
		if isInsideDir(h.portalAbs, candidate) && isRegularFile(candidate) {
			w.Header().Set("Cache-Control", "public, max-age=3600")
			h.serveFile(w, r, candidate)
			return true
		}
		return false
	}

	if reqPath == "/manifest.webmanifest" || reqPath == "/static/manifest.webmanifest" {
		candidate := filepath.Join(h.portalAbs, "manifest.webmanifest")
		if isInsideDir(h.portalAbs, candidate) && isRegularFile(candidate) {
			w.Header().Set("Cache-Control", "no-cache")
			h.serveFile(w, r, candidate)
			return true
		}
		return false
	}

	return false
}

func (h *Handler) serveDocs(w http.ResponseWriter, r *http.Request, reqPath string, hasTrailingSlash bool) {
	if reqPath == "/docs" && !hasTrailingSlash {
		http.Redirect(w, r, "/docs/", http.StatusMovedPermanently)
		return
	}

	sub := strings.TrimPrefix(reqPath, "/docs")
	sub = strings.TrimPrefix(sub, "/")

	if sub == "" {
		indexFile := filepath.Join(h.docsAbs, "index.html")
		if isRegularFile(indexFile) {
			w.Header().Set("Cache-Control", "no-cache")
			h.serveFile(w, r, indexFile)
			return
		}
		h.serveDocsNotFound(w, r)
		return
	}

	candidate := filepath.Join(h.docsAbs, filepath.FromSlash(sub))
	if !isInsideDir(h.docsAbs, candidate) {
		http.NotFound(w, r)
		return
	}

	info, err := os.Stat(candidate)
	if err == nil {
		if info.IsDir() {
			indexFile := filepath.Join(candidate, "index.html")
			if isRegularFile(indexFile) {
				if !hasTrailingSlash {
					http.Redirect(w, r, reqPath+"/", http.StatusMovedPermanently)
					return
				}
				w.Header().Set("Cache-Control", "no-cache")
				h.serveFile(w, r, indexFile)
				return
			}
			h.serveDocsNotFound(w, r)
			return
		}

		if strings.HasPrefix(sub, "assets/") {
			w.Header().Set("Cache-Control", "public, max-age=31536000, immutable")
		} else if strings.EqualFold(filepath.Ext(candidate), ".html") {
			w.Header().Set("Cache-Control", "no-cache")
		} else {
			w.Header().Set("Cache-Control", "public, max-age=3600")
		}
		h.serveFile(w, r, candidate)
		return
	}

	h.serveDocsNotFound(w, r)
}

func (h *Handler) serveDocsNotFound(w http.ResponseWriter, r *http.Request) {
	notFoundFile := filepath.Join(h.docsAbs, "404.html")
	if isInsideDir(h.docsAbs, notFoundFile) && isRegularFile(notFoundFile) {
		raw, err := os.ReadFile(notFoundFile)
		if err == nil {
			h.applySecurityHeaders(w, h.BuildCSPForFile(notFoundFile))
			w.Header().Set("Cache-Control", "no-cache")
			w.Header().Set("Content-Type", "text/html; charset=utf-8")
			w.WriteHeader(http.StatusNotFound)
			if r.Method != http.MethodHead {
				_, _ = w.Write(raw)
			}
			return
		}
	}
	http.NotFound(w, r)
}

func (h *Handler) serveFile(w http.ResponseWriter, r *http.Request, filePath string) {
	f, err := os.Open(filePath)
	if err != nil {
		http.NotFound(w, r)
		return
	}
	defer f.Close()
	info, err := f.Stat()
	if err != nil || info.IsDir() {
		http.NotFound(w, r)
		return
	}
	extension := strings.ToLower(filepath.Ext(filePath))
	if extension == ".html" || extension == ".htm" {
		h.applySecurityHeaders(w, h.BuildCSPForFile(filePath))
	}
	if extension == ".webmanifest" {
		w.Header().Set("Content-Type", "application/manifest+json; charset=utf-8")
	} else if ct := mime.TypeByExtension(extension); ct != "" {
		w.Header().Set("Content-Type", ct)
	}
	http.ServeContent(w, r, info.Name(), info.ModTime(), f)
}

func isRegularFile(filePath string) bool {
	info, err := os.Stat(filePath)
	return err == nil && !info.IsDir()
}

func isInsideDir(base, target string) bool {
	rel, err := filepath.Rel(base, target)
	if err != nil {
		return false
	}
	return rel != ".." && !strings.HasPrefix(rel, ".."+string(filepath.Separator))
}
