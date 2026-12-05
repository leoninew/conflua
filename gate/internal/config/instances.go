package config

import (
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"log/slog"
	"os"
	"path/filepath"
	"runtime"
	"sort"
	"strings"
	"sync"
	"time"

	v1 "conflua/gate/protocol/v1"
)

const (
	instanceStoreVersion = 1
	sha256Prefix         = "sha256:"
)

var (
	ErrInstanceExists   = errors.New("instance already exists")
	ErrInstanceNotFound = errors.New("instance not found")
	ErrInstanceRevoked  = errors.New("instance is revoked")
	ErrInvalidInstance  = errors.New("invalid instance identifier")
)

type InstanceRecord struct {
	InstanceID string     `json:"instanceId"`
	SecretHash string     `json:"secretHash"`
	Revoked    bool       `json:"revoked,omitempty"`
	CreatedAt  time.Time  `json:"createdAt"`
	UpdatedAt  time.Time  `json:"updatedAt"`
	RevokedAt  *time.Time `json:"revokedAt,omitempty"`
}

type InstanceSummary struct {
	InstanceID       string     `json:"instanceId"`
	Status           string     `json:"status"`
	CreatedAt        time.Time  `json:"createdAt"`
	UpdatedAt        time.Time  `json:"updatedAt"`
	RevokedAt        *time.Time `json:"revokedAt,omitempty"`
	SecretDigestHint string     `json:"secretDigestHint"`
}

type ClientConnectConfig struct {
	GateURL        string `json:"gateUrl"`
	InstanceID     string `json:"instanceId"`
	InstanceSecret string `json:"instanceSecret"`
}

type persistedInstances struct {
	Version   int                       `json:"version"`
	Instances map[string]InstanceRecord `json:"instances"`
}

type InstanceStore struct {
	mu        sync.RWMutex
	path      string
	instances map[string]InstanceRecord
}

func NewMemoryInstanceStore(initial map[string]string) (*InstanceStore, error) {
	store := &InstanceStore{
		instances: make(map[string]InstanceRecord),
	}
	now := time.Now().UTC()
	for id, secret := range initial {
		if !v1.IsValidInstanceID(id) {
			return nil, fmt.Errorf("%w: %s", ErrInvalidInstance, id)
		}
		if strings.TrimSpace(secret) == "" {
			return nil, fmt.Errorf("empty secret for instance %s", id)
		}
		store.instances[id] = InstanceRecord{
			InstanceID: id,
			SecretHash: HashSecret(secret),
			CreatedAt:  now,
			UpdatedAt:  now,
		}
	}
	return store, nil
}

func OpenInstanceStore(path string) (*InstanceStore, error) {
	absPath, err := filepath.Abs(path)
	if err != nil {
		return nil, fmt.Errorf("resolve instances file path: %w", err)
	}
	store := &InstanceStore{
		path:      absPath,
		instances: make(map[string]InstanceRecord),
	}
	if err := store.Reload(); err != nil {
		return nil, err
	}
	return store, nil
}

func (s *InstanceStore) Reload() error {
	if s.path == "" {
		return nil
	}
	raw, err := os.ReadFile(s.path)
	if errors.Is(err, os.ErrNotExist) {
		s.mu.Lock()
		s.instances = make(map[string]InstanceRecord)
		s.mu.Unlock()
		return nil
	}
	if err != nil {
		return fmt.Errorf("read instances file: %w", err)
	}
	if len(strings.TrimSpace(string(raw))) == 0 {
		s.mu.Lock()
		s.instances = make(map[string]InstanceRecord)
		s.mu.Unlock()
		return nil
	}
	var parsed persistedInstances
	if err := json.Unmarshal(raw, &parsed); err != nil {
		return fmt.Errorf("parse instances file: %w", err)
	}
	loaded := make(map[string]InstanceRecord, len(parsed.Instances))
	for id, rec := range parsed.Instances {
		if rec.InstanceID == "" {
			rec.InstanceID = id
		}
		if !v1.IsValidInstanceID(rec.InstanceID) {
			return fmt.Errorf("%w: %s", ErrInvalidInstance, rec.InstanceID)
		}
		if _, err := parseDigestHex(rec.SecretHash); err != nil {
			return fmt.Errorf("invalid digest for instance %s: %w", rec.InstanceID, err)
		}
		loaded[rec.InstanceID] = rec
	}
	s.mu.Lock()
	s.instances = loaded
	s.mu.Unlock()
	return nil
}

func (s *InstanceStore) Add(instanceID, gateURL string) (ClientConnectConfig, error) {
	if !v1.IsValidInstanceID(instanceID) {
		return ClientConnectConfig{}, fmt.Errorf("%w: %s", ErrInvalidInstance, instanceID)
	}
	secret, err := GenerateSecret()
	if err != nil {
		return ClientConnectConfig{}, err
	}
	now := time.Now().UTC()
	rec := InstanceRecord{
		InstanceID: instanceID,
		SecretHash: HashSecret(secret),
		Revoked:    false,
		CreatedAt:  now,
		UpdatedAt:  now,
	}

	s.mu.Lock()
	defer s.mu.Unlock()
	if _, exists := s.instances[instanceID]; exists {
		return ClientConnectConfig{}, fmt.Errorf("%w: %s", ErrInstanceExists, instanceID)
	}
	s.instances[instanceID] = rec
	if err := s.saveLocked(); err != nil {
		delete(s.instances, instanceID)
		return ClientConnectConfig{}, err
	}
	return ClientConnectConfig{
		GateURL:        strings.TrimRight(gateURL, "/"),
		InstanceID:     instanceID,
		InstanceSecret: secret,
	}, nil
}

func (s *InstanceStore) Rotate(instanceID, gateURL string) (ClientConnectConfig, error) {
	if !v1.IsValidInstanceID(instanceID) {
		return ClientConnectConfig{}, fmt.Errorf("%w: %s", ErrInvalidInstance, instanceID)
	}
	secret, err := GenerateSecret()
	if err != nil {
		return ClientConnectConfig{}, err
	}

	s.mu.Lock()
	defer s.mu.Unlock()
	prev, exists := s.instances[instanceID]
	if !exists {
		return ClientConnectConfig{}, fmt.Errorf("%w: %s", ErrInstanceNotFound, instanceID)
	}
	if prev.Revoked {
		return ClientConnectConfig{}, fmt.Errorf("%w: %s", ErrInstanceRevoked, instanceID)
	}
	next := prev
	next.SecretHash = HashSecret(secret)
	next.UpdatedAt = time.Now().UTC()
	s.instances[instanceID] = next
	if err := s.saveLocked(); err != nil {
		s.instances[instanceID] = prev
		return ClientConnectConfig{}, err
	}
	return ClientConnectConfig{
		GateURL:        strings.TrimRight(gateURL, "/"),
		InstanceID:     instanceID,
		InstanceSecret: secret,
	}, nil
}

func (s *InstanceStore) Revoke(instanceID string) error {
	if !v1.IsValidInstanceID(instanceID) {
		return fmt.Errorf("%w: %s", ErrInvalidInstance, instanceID)
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	prev, exists := s.instances[instanceID]
	if !exists {
		return fmt.Errorf("%w: %s", ErrInstanceNotFound, instanceID)
	}
	if prev.Revoked {
		return nil
	}
	now := time.Now().UTC()
	next := prev
	next.Revoked = true
	next.UpdatedAt = now
	next.RevokedAt = &now
	s.instances[instanceID] = next
	if err := s.saveLocked(); err != nil {
		s.instances[instanceID] = prev
		return err
	}
	return nil
}

func (s *InstanceStore) List() []InstanceSummary {
	s.mu.RLock()
	defer s.mu.RUnlock()
	out := make([]InstanceSummary, 0, len(s.instances))
	for _, rec := range s.instances {
		status := "active"
		if rec.Revoked {
			status = "revoked"
		}
		hint := rec.SecretHash
		if len(hint) > 19 {
			hint = hint[:19] + "..."
		}
		out = append(out, InstanceSummary{
			InstanceID:       rec.InstanceID,
			Status:           status,
			CreatedAt:        rec.CreatedAt,
			UpdatedAt:        rec.UpdatedAt,
			RevokedAt:        rec.RevokedAt,
			SecretDigestHint: hint,
		})
	}
	sort.Slice(out, func(i, j int) bool {
		return out[i].InstanceID < out[j].InstanceID
	})
	return out
}

func (s *InstanceStore) HasActiveInstance(instanceID string) bool {
	if !v1.IsValidInstanceID(instanceID) {
		return false
	}
	s.mu.RLock()
	rec, ok := s.instances[instanceID]
	s.mu.RUnlock()
	return ok && !rec.Revoked
}

func (s *InstanceStore) VerifySecret(instanceID, secret string) bool {
	if !v1.IsValidInstanceID(instanceID) || secret == "" {
		return false
	}
	candidate := sha256.Sum256([]byte(secret))
	s.mu.RLock()
	rec, ok := s.instances[instanceID]
	s.mu.RUnlock()
	if !ok || rec.Revoked {
		var dummy [sha256.Size]byte
		_ = subtle.ConstantTimeCompare(candidate[:], dummy[:])
		return false
	}
	expectedBytes, err := parseDigestHex(rec.SecretHash)
	if err != nil {
		return false
	}
	return subtle.ConstantTimeCompare(candidate[:], expectedBytes) == 1
}

const minAutoRegisterSecretLen = 16

// AuthenticateOrRegister verifies credentials for an existing instance or, when
// autoRegister is enabled and the instance ID is unseen, registers its SHA-256
// digest on first connect (TOFU). Revoked instances are never re-registered.
func (s *InstanceStore) AuthenticateOrRegister(
	instanceID, secret string,
	autoRegister bool,
	maxInstances int,
) bool {
	if !v1.IsValidInstanceID(instanceID) || secret == "" {
		slog.Warn("tunnel auth rejected", "instanceId", instanceID, "reason", "invalid_request")
		return false
	}
	candidate := sha256.Sum256([]byte(secret))
	s.mu.Lock()
	defer s.mu.Unlock()

	if rec, ok := s.instances[instanceID]; ok {
		if rec.Revoked {
			var dummy [sha256.Size]byte
			_ = subtle.ConstantTimeCompare(candidate[:], dummy[:])
			slog.Warn("tunnel auth rejected", "instanceId", instanceID, "reason", "instance_revoked")
			return false
		}
		expectedBytes, err := parseDigestHex(rec.SecretHash)
		if err != nil {
			slog.Error("tunnel auth rejected", "instanceId", instanceID, "reason", "corrupt_digest", "err", err)
			return false
		}
		if subtle.ConstantTimeCompare(candidate[:], expectedBytes) != 1 {
			slog.Warn("tunnel auth rejected", "instanceId", instanceID, "reason", "secret_mismatch")
			return false
		}
		return true
	}

	if !autoRegister {
		var dummy [sha256.Size]byte
		_ = subtle.ConstantTimeCompare(candidate[:], dummy[:])
		slog.Warn("tunnel auth rejected", "instanceId", instanceID, "reason", "auto_register_disabled")
		return false
	}
	if len(strings.TrimSpace(secret)) < minAutoRegisterSecretLen {
		var dummy [sha256.Size]byte
		_ = subtle.ConstantTimeCompare(candidate[:], dummy[:])
		slog.Warn("tunnel auth rejected", "instanceId", instanceID, "reason", "secret_too_short")
		return false
	}

	if maxInstances > 0 {
		active := 0
		for _, rec := range s.instances {
			if !rec.Revoked {
				active++
			}
		}
		if active >= maxInstances {
			slog.Warn("tunnel auth rejected", "instanceId", instanceID, "reason", "max_instances_reached", "maxInstances", maxInstances)
			return false
		}
	}

	now := time.Now().UTC()
	s.instances[instanceID] = InstanceRecord{
		InstanceID: instanceID,
		SecretHash: HashSecret(secret),
		CreatedAt:  now,
		UpdatedAt:  now,
	}
	if err := s.saveLocked(); err != nil {
		delete(s.instances, instanceID)
		slog.Error("tunnel auto-register persist failed", "instanceId", instanceID, "path", s.path, "err", err)
		return false
	}
	slog.Info("tunnel instance auto-registered", "instanceId", instanceID, "path", s.path)
	return true
}

func (s *InstanceStore) saveLocked() error {
	if s.path == "" {
		return nil
	}
	if err := os.MkdirAll(filepath.Dir(s.path), 0o700); err != nil {
		return fmt.Errorf("create instances dir: %w", err)
	}
	payload := persistedInstances{
		Version:   instanceStoreVersion,
		Instances: s.instances,
	}
	raw, err := json.MarshalIndent(payload, "", "  ")
	if err != nil {
		return fmt.Errorf("marshal instances file: %w", err)
	}
	raw = append(raw, '\n')

	tmpFile, err := os.CreateTemp(filepath.Dir(s.path), ".gate-instances-*.tmp")
	if err != nil {
		return fmt.Errorf("create temp instances file: %w", err)
	}
	tmpPath := tmpFile.Name()
	cleanup := true
	defer func() {
		if cleanup {
			_ = tmpFile.Close()
			_ = os.Remove(tmpPath)
		}
	}()

	if runtime.GOOS != "windows" {
		_ = tmpFile.Chmod(0o600)
	}
	if _, err := tmpFile.Write(raw); err != nil {
		return fmt.Errorf("write temp instances file: %w", err)
	}
	if err := tmpFile.Sync(); err != nil {
		return fmt.Errorf("sync temp instances file: %w", err)
	}
	if err := tmpFile.Close(); err != nil {
		return fmt.Errorf("close temp instances file: %w", err)
	}
	if err := os.Rename(tmpPath, s.path); err != nil {
		return fmt.Errorf("replace instances file: %w", err)
	}
	cleanup = false
	if runtime.GOOS != "windows" {
		_ = os.Chmod(s.path, 0o600)
	}
	return nil
}

func GenerateSecret() (string, error) {
	var buf [32]byte
	if _, err := rand.Read(buf[:]); err != nil {
		return "", fmt.Errorf("generate instance secret: %w", err)
	}
	return "sec_" + base64.RawURLEncoding.EncodeToString(buf[:]), nil
}

func HashSecret(secret string) string {
	digest := sha256.Sum256([]byte(secret))
	return sha256Prefix + hex.EncodeToString(digest[:])
}

func parseDigestHex(raw string) ([]byte, error) {
	trimmed := strings.TrimPrefix(strings.TrimSpace(raw), sha256Prefix)
	decoded, err := hex.DecodeString(trimmed)
	if err != nil || len(decoded) != sha256.Size {
		return nil, errors.New("expected 32-byte sha256 hex digest")
	}
	return decoded, nil
}
