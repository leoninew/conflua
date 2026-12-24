from __future__ import annotations

import hashlib
import json
import os
from datetime import UTC, datetime, timedelta
from pathlib import Path

import pytest
from fastapi import FastAPI
from pytest import MonkeyPatch

from conflua.application.dto.remote_access import PendingPairing
from conflua.application.errors.remote_access import DeviceAuthError
from conflua.application.remote_access.device_crypto import (
    KEY_ALGORITHM,
    b64url_decode,
    build_device_auth_message,
    build_pairing_proof_message,
    format_rfc3339_utc,
    generate_ecdsa_p256_keypair,
    public_key_fingerprint,
    sign_payload,
    verify_device_auth_signature,
    verify_pairing_proof,
    verify_signature,
)
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.paths import load_app_settings
from conflua.bootstrap.remote_access import (
    create_desktop_remote_access,
    resolve_device_identity_path,
)
from conflua.infrastructure.remote_access import device_identity as device_identity_module
from conflua.infrastructure.remote_access.device_identity import DeviceIdentityStore


def test_device_identity_store_creates_0600_file_and_redacts_secrets(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    chmod_calls: list[tuple[Path, int]] = []
    monkeypatch.setattr(device_identity_module, "_is_posix", lambda: True)
    monkeypatch.setattr(os, "chmod", lambda path, mode: chmod_calls.append((Path(path), mode)))

    device_path = tmp_path / "nested" / "device.json"
    store = DeviceIdentityStore(device_path)
    assert store.load() is None

    created = store.get_or_create(hostname="Studio-MacBook.local")
    assert device_path.exists()
    assert (device_path.resolve(), 0o600) in chmod_calls
    assert created.version == 1
    assert created.device_id.startswith("studio-macbook-")
    assert len(created.device_secret) >= 32
    assert created.key_algorithm == KEY_ALGORITHM
    assert "=" not in created.public_key and "=" not in created.private_key

    # Secrets must not appear in repr()
    assert created.device_secret not in repr(created)
    assert created.private_key not in repr(created)

    raw = json.loads(device_path.read_text(encoding="utf-8"))
    assert raw["version"] == 1
    assert raw["deviceId"] == created.device_id
    assert raw["deviceSecret"] == created.device_secret
    assert raw["keyAlgorithm"] == "ecdsa-p256"
    assert raw["publicKey"] == created.public_key
    assert raw["privateKey"] == created.private_key
    assert raw["createdAt"].endswith("Z")
    assert raw["updatedAt"].endswith("Z")

    # Reloading is strictly idempotent
    reloaded = DeviceIdentityStore(device_path).get_or_create()
    assert reloaded == created


def test_resetting_or_deleting_preferences_preserves_device_identity_and_grants(
    tmp_path: Path,
) -> None:
    settings = load_settings()
    first = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=settings,
    )
    try:
        initial_config = first.service.get_config()
        device_id = initial_config.server_device_id
        secret = initial_config.device_secret
        assert device_id and secret

        now = datetime.now(UTC)
        assert first.service.register_pair_request(
            PendingPairing(
                request_id="pair_keep",
                server_device_id=device_id,
                device_label="Pixel",
                fingerprint="fp-pixel",
                confirm_code="123456",
                received_at=now,
                expires_at=now + timedelta(minutes=2),
            )
        )
        approved = first.service.approve_pairing("pair_keep")
        assert approved.device_token is not None
        raw_token = approved.device_token
        first_identity = first.store.device_identity_store.load()
        assert first_identity is not None
    finally:
        first.close()

    # Simulate user deleting or resetting preferences.json
    prefs_path = tmp_path / "preferences.json"
    prefs_path.unlink()

    second = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=settings,
    )
    try:
        restarted_config = second.service.get_config()
        assert restarted_config.server_device_id == device_id
        assert restarted_config.device_secret == secret
        assert second.store.device_identity_store.load() == first_identity

        # Re-enabling gate keeps existing grants functional with the preserved deviceId
        second.service.set_enabled(True)
        verified = second.service.verify_grant_token(device_id, raw_token, access_mode="gate")
        assert verified is not None
        assert verified.grant_id == approved.grant.grant_id  # type: ignore[union-attr]
    finally:
        second.close()


def test_ecdsa_p256_sign_verify_fingerprint_and_canonical_messages() -> None:
    pub, priv = generate_ecdsa_p256_keypair()
    spki_der = b64url_decode(pub)
    assert public_key_fingerprint(pub) == hashlib.sha256(spki_der).hexdigest()[:16]

    sig = sign_payload(priv, "hello conflua")
    assert "=" not in sig
    assert verify_signature(pub, "hello conflua", sig) is True
    assert verify_signature(pub, "tampered", sig) is False
    assert verify_signature("invalid", "hello conflua", sig) is False

    now = datetime(2026, 12, 12, 12, 0, 0, tzinfo=UTC)
    issued_at = format_rfc3339_utc(now)
    pair_msg = build_pairing_proof_message(
        server_device_id="pc-target-01",
        access_mode="gate",
        client_device_id="and-1234567890abcdef",
        issued_at=issued_at,
    )
    pair_sig = sign_payload(priv, pair_msg)
    fp = verify_pairing_proof(
        expected_server_device_id="pc-target-01",
        access_mode="gate",
        client_device_id="and-1234567890abcdef",
        client_key_algorithm="ecdsa-p256",
        client_public_key=pub,
        client_proof=pair_sig,
        client_proof_issued_at=issued_at,
        now=now + timedelta(seconds=299),
    )
    assert fp == public_key_fingerprint(pub)

    # Empty serverDeviceId is allowed on LAN only, never on Gate
    lan_empty_msg = build_pairing_proof_message(
        server_device_id="",
        access_mode="lan",
        client_device_id="and-1234567890abcdef",
        issued_at=issued_at,
    )
    lan_empty_sig = sign_payload(priv, lan_empty_msg)
    assert (
        verify_pairing_proof(
            expected_server_device_id="pc-target-01",
            access_mode="lan",
            client_device_id="and-1234567890abcdef",
            client_key_algorithm="ecdsa-p256",
            client_public_key=pub,
            client_proof=lan_empty_sig,
            client_proof_issued_at=issued_at,
            now=now,
        )
        == fp
    )

    gate_empty_sig = sign_payload(
        priv,
        build_pairing_proof_message(
            server_device_id="",
            access_mode="gate",
            client_device_id="and-1234567890abcdef",
            issued_at=issued_at,
        ),
    )
    with pytest.raises(DeviceAuthError) as exc_info:
        verify_pairing_proof(
            expected_server_device_id="pc-target-01",
            access_mode="gate",
            client_device_id="and-1234567890abcdef",
            client_key_algorithm="ecdsa-p256",
            client_public_key=pub,
            client_proof=gate_empty_sig,
            client_proof_issued_at=issued_at,
            now=now,
        )
    assert exc_info.value.code == "invalid_device_signature"

    # Clock skew > 300s is rejected
    with pytest.raises(DeviceAuthError) as skew_exc:
        verify_pairing_proof(
            expected_server_device_id="pc-target-01",
            access_mode="gate",
            client_device_id="and-1234567890abcdef",
            client_key_algorithm="ecdsa-p256",
            client_public_key=pub,
            client_proof=pair_sig,
            client_proof_issued_at=issued_at,
            now=now + timedelta(seconds=301),
        )
    assert skew_exc.value.code == "invalid_device_auth"

    # Silent device auth canonical signature & domain separation
    auth_msg = build_device_auth_message(
        challenge_id="chl_abc",
        nonce="nonce_xyz",
        server_device_id="pc-target-01",
        access_mode="lan",
        client_device_id="workpc-12345678",
    )
    auth_sig = sign_payload(priv, auth_msg)
    assert (
        verify_device_auth_signature(
            public_key=pub,
            challenge_id="chl_abc",
            nonce="nonce_xyz",
            server_device_id="pc-target-01",
            access_mode="lan",
            client_device_id="workpc-12345678",
            signature=auth_sig,
        )
        is True
    )
    # Cross-mode replay rejected
    assert (
        verify_device_auth_signature(
            public_key=pub,
            challenge_id="chl_abc",
            nonce="nonce_xyz",
            server_device_id="pc-target-01",
            access_mode="gate",
            client_device_id="workpc-12345678",
            signature=auth_sig,
        )
        is False
    )


def test_resolve_device_identity_path_respects_profile(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.setenv("CONFLUA_PROFILE", "debug")
    load_settings.cache_clear()
    debug_settings = load_app_settings(user_root=tmp_path)
    expected_debug = debug_settings.data.directory / "device.json"
    assert resolve_device_identity_path(debug_settings) == expected_debug
    assert (
        resolve_device_identity_path(debug_settings, user_root=tmp_path) == tmp_path / "device.json"
    )

    monkeypatch.delenv("CONFLUA_PROFILE", raising=False)
    load_settings.cache_clear()
    app_settings = load_app_settings(user_root=tmp_path)
    assert resolve_device_identity_path(app_settings).name == "device.json"
