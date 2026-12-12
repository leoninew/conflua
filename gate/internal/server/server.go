package server

import (
	"context"
	"errors"
	"net/http"
	"strings"
	"time"

	"conflua/gate/internal/config"
	"conflua/gate/internal/pairing"
	"conflua/gate/internal/proxy"
	"conflua/gate/internal/registry"
	"conflua/gate/internal/static"
	v1 "conflua/gate/protocol/v1"
)

type Gate struct {
	cfg      config.Config
	store    *config.InstanceStore
	registry *registry.Registry
	broker   *pairing.Broker
	proxy    *proxy.Handler
	static   *static.Handler
	handler  http.Handler
}

func New(cfg config.Config, store *config.InstanceStore) (*Gate, error) {
	if err := cfg.Validate(); err != nil {
		return nil, err
	}
	staticHandler, err := static.NewHandler(cfg.StaticDir)
	if err != nil {
		return nil, err
	}

	g := &Gate{
		cfg:    cfg,
		store:  store,
		static: staticHandler,
	}

	g.registry = registry.NewRegistry(
		store,
		registry.RegistryConfig{
			HeartbeatInterval:      cfg.HeartbeatInterval,
			HeartbeatTimeout:       cfg.HeartbeatTimeout,
			UpstreamTimeout:        cfg.UpstreamTimeout,
			MaxConcurrentStreams:   cfg.MaxConcurrentStreams,
			StreamWindowBytes:      cfg.StreamWindowBytes,
			AutoRegister:           cfg.AutoRegister,
			MaxRegisteredInstances: cfg.MaxRegisteredInstances,
		},
		func(serverDeviceID string, decision v1.PairDecisionPayload) {
			g.broker.HandlePairDecision(serverDeviceID, decision)
		},
	)
	g.broker = pairing.NewBroker(&g.cfg, g.registry)
	g.proxy = proxy.NewHandler(&g.cfg, g.registry)
	g.handler = http.HandlerFunc(g.route)
	return g, nil
}

func (g *Gate) Handler() http.Handler {
	return g.handler
}

func (g *Gate) Registry() *registry.Registry {
	return g.registry
}

func (g *Gate) Broker() *pairing.Broker {
	return g.broker
}

func (g *Gate) Close() {
	g.broker.Close()
	g.registry.CloseAll()
}

func (g *Gate) ListenAndServe(ctx context.Context) error {
	srv := &http.Server{
		Addr:              g.cfg.ListenAddr,
		Handler:           g.handler,
		ReadHeaderTimeout: 10 * time.Second,
	}

	errCh := make(chan error, 1)
	go func() {
		var err error
		if g.cfg.HasDirectTLS() {
			err = srv.ListenAndServeTLS(g.cfg.TLS.CertFile, g.cfg.TLS.KeyFile)
		} else {
			err = srv.ListenAndServe()
		}
		if err != nil && !errors.Is(err, http.ErrServerClosed) {
			errCh <- err
			return
		}
		errCh <- nil
	}()

	select {
	case err := <-errCh:
		g.Close()
		return err
	case <-ctx.Done():
		shutdownCtx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		_ = srv.Shutdown(shutdownCtx)
		cancel()
		g.Close()
		return <-errCh
	}
}

func (g *Gate) route(w http.ResponseWriter, r *http.Request) {
	rawPath := r.URL.Path
	if r.RequestURI != "" {
		rawURIPath, _, _ := strings.Cut(r.RequestURI, "?")
		if rawURIPath != "" {
			rawPath = rawURIPath
		}
	}

	switch {
	case rawPath == "/tunnel/v1":
		g.registry.HandleTunnel(w, r)
		return
	case rawPath == "/gate/access":
		g.broker.HandleAccess(w, r)
		return
	case rawPath == "/gate/auth/challenge":
		g.broker.HandleDeviceAuthChallenge(w, r)
		return
	case rawPath == "/gate/auth/exchange":
		g.broker.HandleDeviceAuthExchange(w, r)
		return
	case rawPath == "/gate/pairing":
		g.broker.HandleCreatePairing(w, r)
		return
	case strings.HasPrefix(rawPath, "/gate/pairing/"):
		rest := strings.TrimPrefix(rawPath, "/gate/pairing/")
		if strings.HasSuffix(rest, "/claim") {
			reqID := strings.TrimSuffix(rest, "/claim")
			if reqID == "" || strings.Contains(reqID, "/") {
				v1.WriteError(w, r, v1.CodePairingExpired)
				return
			}
			g.broker.HandleClaimPairing(w, r, reqID)
			return
		}
		if rest == "" || strings.Contains(rest, "/") {
			v1.WriteError(w, r, v1.CodePairingExpired)
			return
		}
		g.broker.HandlePairingStatus(w, r, rest)
		return
	case rawPath == "/api" || strings.HasPrefix(rawPath, "/api/"):
		g.proxy.ServeHTTP(w, r)
		return
	default:
		g.static.ServeHTTP(w, r)
	}
}
