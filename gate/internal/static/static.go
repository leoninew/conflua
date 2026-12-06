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
)

var inlineScriptRe = regexp.MustCompile(`(?is)<script([^>]*)>(.*?)</script>`)
var scriptSrcAttrRe = regexp.MustCompile(`(?i)\bsrc\s*=`)

type Handler struct {
	rootAbs string

	mu            sync.RWMutex
	cachedModTime int64
	cachedCSP     string
}

func NewHandler(staticDir string) (*Handler, error) {
	abs, err := filepath.Abs(staticDir)
	if err != nil {
		return nil, err
	}
	return &Handler{
		rootAbs: abs,
	}, nil
}

func (h *Handler) BuildCSP() string {
	indexPath := filepath.Join(h.rootAbs, "index.html")
	info, err := os.Stat(indexPath)
	var modUnix int64
	if err == nil {
		modUnix = info.ModTime().UnixNano()
	}

	h.mu.RLock()
	if h.cachedCSP != "" && h.cachedModTime == modUnix {
		csp := h.cachedCSP
		h.mu.RUnlock()
		return csp
	}
	h.mu.RUnlock()

	scriptHashes := ""
	if raw, readErr := os.ReadFile(indexPath); readErr == nil {
		var hashes []string
		for _, match := range inlineScriptRe.FindAllSubmatch(raw, -1) {
			attrs := match[1]
			body := match[2]
			if scriptSrcAttrRe.Match(attrs) || len(body) == 0 {
				continue
			}
			sum := sha256.Sum256(body)
			hashes = append(hashes, "'sha256-"+base64.StdEncoding.EncodeToString(sum[:])+"'")
		}
		if len(hashes) > 0 {
			scriptHashes = " " + strings.Join(hashes, " ")
		}
	}

	csp := strings.Join([]string{
		"default-src 'self'",
		"script-src 'self'" + scriptHashes,
		"style-src 'self' 'unsafe-inline'",
		"img-src 'self' data: blob:",
		"font-src 'self' data:",
		"connect-src 'self' ws: wss:",
		"object-src 'none'",
		"base-uri 'self'",
		"form-action 'self'",
		"frame-ancestors 'none'",
	}, "; ")

	h.mu.Lock()
	h.cachedModTime = modUnix
	h.cachedCSP = csp
	h.mu.Unlock()
	return csp
}

func (h *Handler) applySecurityHeaders(w http.ResponseWriter) {
	hdr := w.Header()
	hdr.Set("Content-Security-Policy", h.BuildCSP())
	hdr.Set("X-Frame-Options", "DENY")
	hdr.Set("Cross-Origin-Resource-Policy", "same-origin")
	hdr.Set("X-Content-Type-Options", "nosniff")
	hdr.Set("Referrer-Policy", "no-referrer")
}

func (h *Handler) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	h.applySecurityHeaders(w)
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
	extension := filepath.Ext(filePath)
	if extension == ".webmanifest" {
		w.Header().Set("Content-Type", "application/manifest+json; charset=utf-8")
	} else if ct := mime.TypeByExtension(extension); ct != "" {
		w.Header().Set("Content-Type", ct)
	}
	http.ServeContent(w, r, info.Name(), info.ModTime(), f)
}

func isInsideDir(base, target string) bool {
	rel, err := filepath.Rel(base, target)
	if err != nil {
		return false
	}
	return rel != ".." && !strings.HasPrefix(rel, ".."+string(filepath.Separator))
}
