package config

import (
	"encoding/json"
	"errors"
	"fmt"
	"net"
	"net/http"
	"net/url"
	"os"
	"strconv"
	"strings"
	"time"

	v1 "conflua/gate/protocol/v1"
)

const MaxPairingTTL = time.Duration(v1.MaxPairingTTLSeconds) * time.Second

type TLSConfig struct {
	CertFile string `json:"certFile"`
	KeyFile  string `json:"keyFile"`
}

type Config struct {
	ListenAddr                string        `json:"listenAddr"`
	PublicOrigin              string        `json:"publicOrigin"`
	StaticDir                 string        `json:"staticDir"`
	PortalDir                 string        `json:"portalDir"`
	DocsDir                   string        `json:"docsDir"`
	InstancesFile             string        `json:"instancesFile"`
	TLS                       TLSConfig     `json:"tls"`
	TrustedProxy              bool          `json:"trustedProxy"`
	TrustedProxyCIDRs         []string      `json:"trustedProxyCidrs"`
	AllowInsecureHTTP         bool          `json:"allowInsecureHttp"`
	AutoRegister              bool          `json:"autoRegister"`
	MaxRegisteredInstances    int           `json:"maxRegisteredInstances"`
	HeartbeatInterval         time.Duration `json:"heartbeatInterval"`
	HeartbeatTimeout          time.Duration `json:"heartbeatTimeout"`
	UpstreamTimeout           time.Duration `json:"upstreamTimeout"`
	MaxConcurrentStreams      int           `json:"maxConcurrentStreams"`
	StreamWindowBytes         int           `json:"streamWindowBytes"`
	MaxBodyBytes              int           `json:"maxBodyBytes"`
	MaxUploadBytes            int           `json:"maxUploadBytes"`
	PairRateLimitPerMinute    int           `json:"pairRateLimitPerMinute"`
	PairMaxPendingPerInstance int           `json:"pairMaxPendingPerInstance"`
	PairingTTL                time.Duration `json:"pairingTtl"`
	ClaimMemoryTTL            time.Duration `json:"claimMemoryTtl"`

	parsedTrustedCIDRs []*net.IPNet
}

func Default() Config {
	return Config{
		ListenAddr:                ":8443",
		StaticDir:                 "../web/dist",
		InstancesFile:             "./gate-instances.json",
		AutoRegister:              true,
		MaxRegisteredInstances:    128,
		HeartbeatInterval:         v1.HeartbeatInterval,
		HeartbeatTimeout:          v1.HeartbeatTimeout,
		UpstreamTimeout:           30 * time.Second,
		MaxConcurrentStreams:      v1.MaxConcurrentStreams,
		StreamWindowBytes:         v1.StreamWindowBytes,
		MaxBodyBytes:              v1.MaxBodyBytes,
		MaxUploadBytes:            v1.MaxUploadBytes,
		PairRateLimitPerMinute:    10,
		PairMaxPendingPerInstance: 5,
		PairingTTL:                time.Duration(v1.PairingTTLSeconds) * time.Second,
		ClaimMemoryTTL:            time.Duration(v1.ClaimMemoryTTLSeconds) * time.Second,
	}
}

func LoadFile(path string) (Config, error) {
	cfg := Default()
	raw, err := os.ReadFile(path)
	if err != nil {
		return cfg, fmt.Errorf("read config file: %w", err)
	}
	if err := json.Unmarshal(raw, &cfg); err != nil {
		return cfg, fmt.Errorf("parse config file: %w", err)
	}
	return cfg, nil
}

func (c *Config) applyDefaults() {
	def := Default()
	if c.ListenAddr == "" {
		c.ListenAddr = def.ListenAddr
	}
	if c.StaticDir == "" {
		c.StaticDir = def.StaticDir
	}
	if c.InstancesFile == "" {
		c.InstancesFile = def.InstancesFile
	}
	if c.MaxRegisteredInstances <= 0 {
		c.MaxRegisteredInstances = def.MaxRegisteredInstances
	}
	if c.HeartbeatInterval <= 0 {
		c.HeartbeatInterval = def.HeartbeatInterval
	}
	if c.HeartbeatTimeout <= 0 {
		c.HeartbeatTimeout = def.HeartbeatTimeout
	}
	if c.UpstreamTimeout <= 0 {
		c.UpstreamTimeout = def.UpstreamTimeout
	}
	if c.MaxConcurrentStreams <= 0 {
		c.MaxConcurrentStreams = def.MaxConcurrentStreams
	}
	if c.StreamWindowBytes <= 0 {
		c.StreamWindowBytes = def.StreamWindowBytes
	}
	if c.MaxBodyBytes <= 0 {
		c.MaxBodyBytes = def.MaxBodyBytes
	}
	if c.MaxUploadBytes <= 0 {
		c.MaxUploadBytes = def.MaxUploadBytes
	}
	if c.PairRateLimitPerMinute <= 0 {
		c.PairRateLimitPerMinute = def.PairRateLimitPerMinute
	}
	if c.PairMaxPendingPerInstance <= 0 {
		c.PairMaxPendingPerInstance = def.PairMaxPendingPerInstance
	}
	if c.PairingTTL <= 0 {
		c.PairingTTL = def.PairingTTL
	}
	if c.ClaimMemoryTTL <= 0 {
		c.ClaimMemoryTTL = def.ClaimMemoryTTL
	}
}

func parseEnvBool(raw string) (bool, error) {
	switch strings.ToLower(strings.TrimSpace(raw)) {
	case "1", "true", "yes", "on":
		return true, nil
	case "0", "false", "no", "off":
		return false, nil
	default:
		return strconv.ParseBool(strings.TrimSpace(raw))
	}
}

func (c *Config) ApplyEnv() error {
	if raw, ok := os.LookupEnv("CONFLUA_GATE_PUBLIC_ORIGIN"); ok && strings.TrimSpace(raw) != "" {
		c.PublicOrigin = strings.TrimSpace(raw)
	}
	if raw, ok := os.LookupEnv("CONFLUA_GATE_ALLOW_HTTP"); ok && strings.TrimSpace(raw) != "" {
		val, err := parseEnvBool(raw)
		if err != nil {
			return fmt.Errorf("invalid CONFLUA_GATE_ALLOW_HTTP value %q: %w", raw, err)
		}
		c.AllowInsecureHTTP = val
	}
	if raw, ok := os.LookupEnv("CONFLUA_GATE_AUTO_REGISTER"); ok && strings.TrimSpace(raw) != "" {
		val, err := parseEnvBool(raw)
		if err != nil {
			return fmt.Errorf("invalid CONFLUA_GATE_AUTO_REGISTER value %q: %w", raw, err)
		}
		c.AutoRegister = val
	}
	if raw, ok := os.LookupEnv("CONFLUA_GATE_MAX_INSTANCES"); ok && strings.TrimSpace(raw) != "" {
		val, err := strconv.Atoi(strings.TrimSpace(raw))
		if err != nil || val <= 0 {
			return fmt.Errorf("invalid CONFLUA_GATE_MAX_INSTANCES value %q: must be a positive integer", raw)
		}
		c.MaxRegisteredInstances = val
	}
	if raw, ok := os.LookupEnv("CONFLUA_GATE_TLS_CERT"); ok && strings.TrimSpace(raw) != "" {
		c.TLS.CertFile = strings.TrimSpace(raw)
	}
	if raw, ok := os.LookupEnv("CONFLUA_GATE_TLS_KEY"); ok && strings.TrimSpace(raw) != "" {
		c.TLS.KeyFile = strings.TrimSpace(raw)
	}
	if raw, ok := os.LookupEnv("CONFLUA_GATE_PORTAL_DIR"); ok && strings.TrimSpace(raw) != "" {
		c.PortalDir = strings.TrimSpace(raw)
	}
	if raw, ok := os.LookupEnv("CONFLUA_GATE_DOCS_DIR"); ok && strings.TrimSpace(raw) != "" {
		c.DocsDir = strings.TrimSpace(raw)
	}
	return nil
}

func (c *Config) Validate() error {
	c.applyDefaults()
	if c.PairingTTL > MaxPairingTTL {
		return fmt.Errorf("pairingTtl must not exceed %s", MaxPairingTTL)
	}
	c.PublicOrigin = strings.TrimRight(strings.TrimSpace(c.PublicOrigin), "/")
	if c.PublicOrigin != "" {
		parsed, err := url.Parse(c.PublicOrigin)
		if err != nil || parsed.Host == "" || parsed.User != nil || parsed.RawQuery != "" || parsed.Fragment != "" || (parsed.Path != "" && parsed.Path != "/") {
			return errors.New("publicOrigin must be a bare origin (e.g. https://conflua.example.com)")
		}
		switch strings.ToLower(parsed.Scheme) {
		case "https":
		case "http":
			if !c.AllowInsecureHTTP {
				return errors.New("publicOrigin must use https:// unless allowInsecureHttp is enabled")
			}
		default:
			return errors.New("publicOrigin scheme must be https or http")
		}
		c.PublicOrigin = strings.ToLower(parsed.Scheme) + "://" + parsed.Host
	}

	hasCert := strings.TrimSpace(c.TLS.CertFile) != ""
	hasKey := strings.TrimSpace(c.TLS.KeyFile) != ""
	if hasCert != hasKey {
		return errors.New("tls.certFile and tls.keyFile must both be provided")
	}
	hasDirectTLS := hasCert && hasKey
	if hasDirectTLS && c.TrustedProxy {
		return errors.New("direct TLS and trustedProxy mode are mutually exclusive")
	}
	if !hasDirectTLS && !c.TrustedProxy && !c.AllowInsecureHTTP {
		if c.PublicOrigin != "" {
			c.TrustedProxy = true
		} else {
			return errors.New("gate requires CONFLUA_GATE_PUBLIC_ORIGIN (https://...), direct TLS certificates, or CONFLUA_GATE_ALLOW_HTTP=true")
		}
	}
	if c.TrustedProxy && !c.AllowInsecureHTTP && c.PublicOrigin == "" {
		return errors.New("trustedProxy mode requires publicOrigin with https:// scheme")
	}

	c.parsedTrustedCIDRs = nil
	for _, rawCIDR := range c.TrustedProxyCIDRs {
		cidr := strings.TrimSpace(rawCIDR)
		if cidr == "" {
			continue
		}
		_, ipNet, err := net.ParseCIDR(cidr)
		if err != nil {
			if ip := net.ParseIP(cidr); ip != nil {
				maskBits := 32
				if ip.To4() == nil {
					maskBits = 128
				}
				ipNet = &net.IPNet{IP: ip, Mask: net.CIDRMask(maskBits, maskBits)}
			} else {
				return fmt.Errorf("invalid trustedProxyCidrs entry %q: %w", cidr, err)
			}
		}
		c.parsedTrustedCIDRs = append(c.parsedTrustedCIDRs, ipNet)
	}
	return nil
}

func (c *Config) HasDirectTLS() bool {
	return strings.TrimSpace(c.TLS.CertFile) != "" && strings.TrimSpace(c.TLS.KeyFile) != ""
}

func (c *Config) Mode() string {
	if c.HasDirectTLS() {
		return "direct_tls"
	}
	if c.AllowInsecureHTTP {
		return "http"
	}
	if c.TrustedProxy {
		return "trusted_proxy"
	}
	return "unconfigured"
}

func (c *Config) IsTrustedPeer(r *http.Request) bool {
	if !c.TrustedProxy || r == nil {
		return false
	}
	if len(c.parsedTrustedCIDRs) == 0 {
		return true
	}
	host := extractHostIP(r.RemoteAddr)
	ip := net.ParseIP(host)
	if ip == nil {
		return false
	}
	for _, cidr := range c.parsedTrustedCIDRs {
		if cidr.Contains(ip) {
			return true
		}
	}
	return false
}

func isSecureForwardedProto(raw string) bool {
	first, _, _ := strings.Cut(raw, ",")
	proto := strings.TrimSpace(first)
	return strings.EqualFold(proto, "https") || strings.EqualFold(proto, "wss")
}

func (c *Config) IsSecureRequest(r *http.Request) bool {
	if r != nil && r.TLS != nil {
		return true
	}
	if !c.AllowInsecureHTTP {
		return true
	}
	if c.IsTrustedPeer(r) && isSecureForwardedProto(r.Header.Get("X-Forwarded-Proto")) {
		return true
	}
	return false
}

func (c *Config) OriginAllowed(r *http.Request) bool {
	if r == nil {
		return false
	}
	origin := strings.TrimSpace(r.Header.Get("Origin"))
	if origin == "" {
		return false
	}
	if c.TrustedProxy && !c.AllowInsecureHTTP && r.TLS == nil {
		if proto := strings.TrimSpace(r.Header.Get("X-Forwarded-Proto")); proto != "" && !isSecureForwardedProto(proto) {
			return false
		}
	}
	if c.PublicOrigin != "" {
		return strings.EqualFold(origin, c.PublicOrigin)
	}
	scheme := "http"
	if r.TLS != nil || (c.IsTrustedPeer(r) && isSecureForwardedProto(r.Header.Get("X-Forwarded-Proto"))) {
		scheme = "https"
	}
	host := r.Host
	if c.IsTrustedPeer(r) {
		if xfHost := strings.TrimSpace(r.Header.Get("X-Forwarded-Host")); xfHost != "" {
			host = xfHost
		}
	}
	if host == "" {
		return false
	}
	return strings.EqualFold(origin, scheme+"://"+host)
}

func (c *Config) ClientIP(r *http.Request) string {
	if r == nil {
		return "unknown"
	}
	peer := extractHostIP(r.RemoteAddr)
	if c.IsTrustedPeer(r) {
		if realIP := strings.TrimSpace(r.Header.Get("X-Real-Ip")); realIP != "" {
			if parsed := net.ParseIP(realIP); parsed != nil {
				return parsed.String()
			}
		}
		if xff := strings.TrimSpace(r.Header.Get("X-Forwarded-For")); xff != "" {
			parts := strings.Split(xff, ",")
			for i := len(parts) - 1; i >= 0; i-- {
				cand := strings.TrimSpace(parts[i])
				if parsed := net.ParseIP(cand); parsed != nil {
					if !c.isIPInTrustedCIDRs(parsed) {
						return parsed.String()
					}
				}
			}
			for _, part := range parts {
				if parsed := net.ParseIP(strings.TrimSpace(part)); parsed != nil {
					return parsed.String()
				}
			}
		}
	}
	if peer == "" {
		return "unknown"
	}
	return peer
}

func (c *Config) isIPInTrustedCIDRs(ip net.IP) bool {
	for _, cidr := range c.parsedTrustedCIDRs {
		if cidr.Contains(ip) {
			return true
		}
	}
	return false
}

func extractHostIP(remoteAddr string) string {
	if remoteAddr == "" {
		return ""
	}
	host, _, err := net.SplitHostPort(remoteAddr)
	if err == nil {
		return host
	}
	return remoteAddr
}
