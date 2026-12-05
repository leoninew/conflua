package main

import (
	"bytes"
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"conflua/gate/internal/config"
)

func TestCLIInstanceAddListRotateRevoke(t *testing.T) {
	dir := t.TempDir()
	instancesPath := filepath.Join(dir, "instances.json")

	// 1. Add instance -> outputs RemoteAccessCard.vue compatible JSON config.
	var out, errBuf bytes.Buffer
	code := run([]string{
		"instance", "add",
		"--id", "pc-office-01",
		"--instances-file", instancesPath,
		"--public-origin", "https://gate.example.com",
	}, &out, &errBuf)
	if code != 0 {
		t.Fatalf("add failed (code=%d): %s", code, errBuf.String())
	}
	var addCfg config.ClientConnectConfig
	if err := json.Unmarshal(out.Bytes(), &addCfg); err != nil {
		t.Fatalf("unmarshal add output: %v (%s)", err, out.String())
	}
	if addCfg.GateURL != "https://gate.example.com" || addCfg.InstanceID != "pc-office-01" || addCfg.InstanceSecret == "" {
		t.Fatalf("unexpected add output: %+v", addCfg)
	}

	// Verify file on disk never stores plaintext secret.
	rawDisk, err := os.ReadFile(instancesPath)
	if err != nil {
		t.Fatal(err)
	}
	if strings.Contains(string(rawDisk), addCfg.InstanceSecret) {
		t.Fatal("plaintext secret leaked to disk")
	}

	// 2. List instance in JSON -> shows active instance without plaintext secret.
	out.Reset()
	errBuf.Reset()
	code = run([]string{
		"instance", "list",
		"--instances-file", instancesPath,
		"--json",
	}, &out, &errBuf)
	if code != 0 {
		t.Fatalf("list failed (code=%d): %s", code, errBuf.String())
	}
	if strings.Contains(out.String(), addCfg.InstanceSecret) {
		t.Fatal("list output leaked plaintext secret")
	}
	var list []config.InstanceSummary
	if err := json.Unmarshal(out.Bytes(), &list); err != nil || len(list) != 1 || list[0].Status != "active" {
		t.Fatalf("unexpected list output: err=%v list=%+v", err, list)
	}

	// 3. Rotate instance -> outputs new secret cleanly.
	out.Reset()
	errBuf.Reset()
	code = run([]string{
		"instance", "rotate",
		"--id", "pc-office-01",
		"--instances-file", instancesPath,
		"--public-origin", "https://gate.example.com",
	}, &out, &errBuf)
	if code != 0 {
		t.Fatalf("rotate failed (code=%d): %s", code, errBuf.String())
	}
	var rotCfg config.ClientConnectConfig
	if err := json.Unmarshal(out.Bytes(), &rotCfg); err != nil {
		t.Fatalf("unmarshal rotate output: %v", err)
	}
	if rotCfg.InstanceSecret == "" || rotCfg.InstanceSecret == addCfg.InstanceSecret {
		t.Fatalf("expected rotated secret to change: %+v", rotCfg)
	}

	// 4. Revoke instance -> updates status to revoked.
	out.Reset()
	errBuf.Reset()
	code = run([]string{
		"instance", "revoke",
		"--id", "pc-office-01",
		"--instances-file", instancesPath,
	}, &out, &errBuf)
	if code != 0 {
		t.Fatalf("revoke failed (code=%d): %s", code, errBuf.String())
	}

	out.Reset()
	errBuf.Reset()
	_ = run([]string{"instance", "list", "--instances-file", instancesPath, "--json"}, &out, &errBuf)
	var after []config.InstanceSummary
	_ = json.Unmarshal(out.Bytes(), &after)
	if len(after) != 1 || after[0].Status != "revoked" {
		t.Fatalf("expected revoked status after revoke, got %+v", after)
	}
}
