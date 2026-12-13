package main

import (
	"context"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"log/slog"
	"os"
	"os/signal"
	"strings"
	"syscall"

	"conflua/gate/internal/config"
	"conflua/gate/internal/server"
)

func main() {
	os.Exit(run(os.Args[1:], os.Stdout, os.Stderr))
}

func run(args []string, stdout, stderr io.Writer) int {
	if len(args) == 0 {
		printUsage(stderr)
		return 2
	}
	switch args[0] {
	case "serve":
		return runServe(args[1:], stdout, stderr)
	case "instance":
		return runInstance(args[1:], stdout, stderr)
	case "-h", "--help", "help":
		printUsage(stdout)
		return 0
	default:
		fmt.Fprintf(stderr, "unknown subcommand %q\n", args[0])
		printUsage(stderr)
		return 2
	}
}

func printUsage(w io.Writer) {
	fmt.Fprintln(w, "Usage:")
	fmt.Fprintln(w, "  gate serve [flags]")
	fmt.Fprintln(w, "  gate instance <add|list|rotate|revoke> [flags]")
}

func runServe(args []string, stdout, stderr io.Writer) int {
	fs := flag.NewFlagSet("serve", flag.ContinueOnError)
	fs.SetOutput(stderr)

	configPath := fs.String("config", "", "Path to JSON config file")
	listenAddr := fs.String("listen", "", "Listen address (e.g. :8443)")
	publicOrigin := fs.String("public-origin", "", "Public origin (e.g. https://conflua.example.com)")
	staticDir := fs.String("static-dir", "", "Path to built web/dist directory")
	portalDir := fs.String("portal-dir", "", "Optional path to built portal/dist directory")
	docsDir := fs.String("docs-dir", "", "Optional path to built help/.vitepress/dist directory served under /docs/")
	instancesFile := fs.String("instances-file", "", "Path to hashed instances JSON store")
	tlsCert := fs.String("tls-cert", "", "TLS certificate file path")
	tlsKey := fs.String("tls-key", "", "TLS private key file path")
	trustedProxy := fs.Bool("trusted-proxy", false, "Run behind a TLS-terminating trusted reverse proxy")
	allowInsecureHTTP := fs.Bool("allow-insecure-http", false, "Allow plain HTTP for local testing")
	autoRegister := fs.Bool("auto-register", true, "Auto-register new PC instances on first connect (TOFU)")
	maxInstances := fs.Int("max-instances", 0, "Maximum registered PC instances (default 128)")

	if err := fs.Parse(args); err != nil {
		return 2
	}

	cfg := config.Default()
	if *configPath != "" {
		loaded, err := config.LoadFile(*configPath)
		if err != nil {
			fmt.Fprintf(stderr, "config error: %v\n", err)
			return 1
		}
		cfg = loaded
	}
	if err := cfg.ApplyEnv(); err != nil {
		fmt.Fprintf(stderr, "config env error: %v\n", err)
		return 1
	}

	fs.Visit(func(f *flag.Flag) {
		switch f.Name {
		case "listen":
			cfg.ListenAddr = *listenAddr
		case "public-origin":
			cfg.PublicOrigin = *publicOrigin
		case "static-dir":
			cfg.StaticDir = *staticDir
		case "portal-dir":
			cfg.PortalDir = *portalDir
		case "docs-dir":
			cfg.DocsDir = *docsDir
		case "instances-file":
			cfg.InstancesFile = *instancesFile
		case "tls-cert":
			cfg.TLS.CertFile = *tlsCert
		case "tls-key":
			cfg.TLS.KeyFile = *tlsKey
		case "trusted-proxy":
			cfg.TrustedProxy = *trustedProxy
		case "allow-insecure-http":
			cfg.AllowInsecureHTTP = *allowInsecureHTTP
		case "auto-register":
			cfg.AutoRegister = *autoRegister
		case "max-instances":
			cfg.MaxRegisteredInstances = *maxInstances
		}
	})

	logger := slog.New(slog.NewTextHandler(stdout, &slog.HandlerOptions{
		Level: slog.LevelInfo,
	}))
	slog.SetDefault(logger)

	store, err := config.OpenInstanceStore(cfg.InstancesFile)
	if err != nil {
		slog.Error("open instances store failed", "path", cfg.InstancesFile, "err", err)
		fmt.Fprintf(stderr, "open instances store: %v\n", err)
		return 1
	}

	if err := cfg.Validate(); err != nil {
		slog.Error("invalid gate config", "err", err)
		fmt.Fprintf(stderr, "initialize gate: %v\n", err)
		return 1
	}

	g, err := server.New(cfg, store)
	if err != nil {
		slog.Error("initialize gate failed", "err", err)
		fmt.Fprintf(stderr, "initialize gate: %v\n", err)
		return 1
	}

	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()

	slog.Info("conflua gate starting",
		"listen", cfg.ListenAddr,
		"mode", cfg.Mode(),
		"publicOrigin", cfg.PublicOrigin,
		"allowHttp", cfg.AllowInsecureHTTP,
		"autoRegister", cfg.AutoRegister,
		"maxInstances", cfg.MaxRegisteredInstances,
		"instancesCount", len(store.List()),
		"instancesFile", cfg.InstancesFile,
		"staticDir", cfg.StaticDir,
		"portalDir", cfg.PortalDir,
		"docsDir", cfg.DocsDir,
	)
	if err := g.ListenAndServe(ctx); err != nil {
		slog.Error("conflua gate stopped with error", "err", err)
		fmt.Fprintf(stderr, "gate server stopped with error: %v\n", err)
		return 1
	}
	slog.Info("conflua gate stopped")
	return 0
}

func runInstance(args []string, stdout, stderr io.Writer) int {
	if len(args) == 0 {
		fmt.Fprintln(stderr, "Usage: gate instance <add|list|rotate|revoke> [flags]")
		return 2
	}
	action := args[0]
	fs := flag.NewFlagSet("instance "+action, flag.ContinueOnError)
	fs.SetOutput(stderr)

	configPath := fs.String("config", "", "Path to JSON config file")
	instancesFile := fs.String("instances-file", "", "Path to hashed instances JSON store")
	serverDeviceID := fs.String("id", "", "Instance ID matching ^[a-zA-Z0-9_-]{4,32}$")
	publicOrigin := fs.String("public-origin", "", "Gate URL / public origin for client import JSON")
	gateURL := fs.String("gate-url", "", "Alias for --public-origin")
	jsonOutput := fs.Bool("json", false, "Format list output as JSON")

	if err := fs.Parse(args[1:]); err != nil {
		return 2
	}

	cfg := config.Default()
	if *configPath != "" {
		loaded, err := config.LoadFile(*configPath)
		if err != nil {
			fmt.Fprintf(stderr, "config error: %v\n", err)
			return 1
		}
		cfg = loaded
	}
	if *instancesFile != "" {
		cfg.InstancesFile = *instancesFile
	}
	origin := cfg.PublicOrigin
	if strings.TrimSpace(*publicOrigin) != "" {
		origin = strings.TrimSpace(*publicOrigin)
	}
	if strings.TrimSpace(*gateURL) != "" {
		origin = strings.TrimSpace(*gateURL)
	}
	if origin == "" {
		origin = "https://conflua.example.com"
	}

	store, err := config.OpenInstanceStore(cfg.InstancesFile)
	if err != nil {
		fmt.Fprintf(stderr, "open instances store: %v\n", err)
		return 1
	}

	switch action {
	case "add":
		if strings.TrimSpace(*serverDeviceID) == "" {
			fmt.Fprintln(stderr, "--id is required")
			return 2
		}
		out, err := store.Add(*serverDeviceID, origin)
		if err != nil {
			fmt.Fprintf(stderr, "add instance failed: %v\n", err)
			return 1
		}
		return printJSON(stdout, stderr, out)

	case "rotate":
		if strings.TrimSpace(*serverDeviceID) == "" {
			fmt.Fprintln(stderr, "--id is required")
			return 2
		}
		out, err := store.Rotate(*serverDeviceID, origin)
		if err != nil {
			fmt.Fprintf(stderr, "rotate instance failed: %v\n", err)
			return 1
		}
		return printJSON(stdout, stderr, out)

	case "revoke":
		if strings.TrimSpace(*serverDeviceID) == "" {
			fmt.Fprintln(stderr, "--id is required")
			return 2
		}
		if err := store.Revoke(*serverDeviceID); err != nil {
			fmt.Fprintf(stderr, "revoke instance failed: %v\n", err)
			return 1
		}
		return printJSON(stdout, stderr, map[string]string{
			"serverDeviceId": *serverDeviceID,
			"status":         "revoked",
		})

	case "list":
		items := store.List()
		if *jsonOutput {
			return printJSON(stdout, stderr, items)
		}
		for _, item := range items {
			fmt.Fprintf(stdout, "%s\t%s\t%s\t%s\n", item.ServerDeviceID, item.Status, item.UpdatedAt.Format("2006-01-02T15:04:05Z"), item.SecretDigestHint)
		}
		return 0

	default:
		if !errors.Is(nil, nil) {
			return 2
		}
		fmt.Fprintf(stderr, "unknown instance subcommand %q\n", action)
		return 2
	}
}

func printJSON(stdout, stderr io.Writer, v any) int {
	enc := json.NewEncoder(stdout)
	enc.SetIndent("", "  ")
	if err := enc.Encode(v); err != nil {
		fmt.Fprintf(stderr, "encode json: %v\n", err)
		return 1
	}
	return 0
}
