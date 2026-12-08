from contextlib import closing
from dataclasses import asdict
from ipaddress import IPv6Address
from pathlib import Path
from urllib.parse import urlsplit

import pytest

from conflua.application.dto.remote_peers import CreatePeerRequest, PeerError, RemotePeerTargetView
from conflua.application.remote_access.peer_service import RemotePeerService
from conflua.infrastructure.remote_access.peer_client import RemotePeerClient
from conflua.infrastructure.remote_access.store import SqliteRemoteAccessStore


@pytest.mark.parametrize(
    "host",
    [
        "10.0.0.0",
        "172.16.0.0",
        "172.31.255.255",
        "192.168.0.0",
        "127.1.2.3",
        "[::1]",
        "[fc00::1]",
        "[fdff::1]",
        "[febf::1]",
        "localhost",
        "pc.local",
    ],
)
def test_private_origins(host: str) -> None:
    for scheme, port in [("http", 80), ("https", 443)]:
        origin = f"{scheme}://{host}"
        assert CreatePeerRequest("lan", f"{origin}:{port}/").base_url == origin


@pytest.mark.parametrize("host", ["::ffff:c0a8:101", "::ffff:7f00:1"])
def test_mapped_lan_origin_preserves_address(host: str) -> None:
    origin = CreatePeerRequest("lan", f"http://[{host}]").base_url
    parsed = urlsplit(origin)
    assert parsed.scheme == "http" and parsed.hostname
    assert IPv6Address(parsed.hostname) == IPv6Address(host)


@pytest.mark.parametrize(
    "authority",
    [
        "8.8.8.8",
        "172.15.255.255",
        "172.32.0.0",
        "0.0.0.0",
        "169.254.3.1",
        "[fec0::1]",
        "[::ffff:8.8.8.8]",
        "[::ffff:808:808]",
        "[fe80::1%eth0]",
        "[::1]suffix.local",
        "public.example",
        "x.local.evil",
        "user@pc.local",
        "pc.local?",
        "pc.local#",
        "pc.local/api",
        "pc.local:0",
        "pc.local:99999",
        "127.1",
        "0177.0.0.1",
        "pc.local\\evil.local",
        "x..local",
        "pc.local:",
    ],
)
def test_invalid_lan_origin(authority: str) -> None:
    for scheme in ["http", "https"]:
        with pytest.raises(PeerError):
            CreatePeerRequest("lan", f"{scheme}://{authority}")


def test_gate_requires_https_and_routable_instance_id() -> None:
    for url, instance in [
        ("http://pc.local", "peer-B"),
        ("https://gate.example", ""),
        ("https://gate.example", "bad/id"),
    ]:
        with pytest.raises(PeerError):
            CreatePeerRequest("gate", url, instance)
    assert (
        CreatePeerRequest("gate", "https://GATE.example:443/", "peer-B").base_url
        == "https://gate.example"
    )
    assert CreatePeerRequest("gate", "https://gate.example", "peer-B").label == "peer-B"
    assert (
        CreatePeerRequest("gate", "https://gate.example", "peer-B", "  Work PC  ").label
        == "Work PC"
    )


def test_restart_secret_boundary_and_stale_revocation(tmp_path: Path) -> None:
    path = tmp_path / "remote_access.db"
    with closing(SqliteRemoteAccessStore(path)) as store:
        target = store.create_peer(CreatePeerRequest("lan", "http://pc.local"))
        first = store.save_peer_access(target, "peer-B", "authorized", "grant1", "token-first")
        store.save_peer_access(first, "peer-B", "authorized", "grant2", "token-second")
    with closing(SqliteRemoteAccessStore(path)) as store:
        service = RemotePeerService(store, RemotePeerClient())
        saved = service.get_target(first.target_id)
        assert saved.grant_token == "token-second" and saved.last_used_at
        assert saved.grant_token not in repr(saved)
        view = asdict(RemotePeerTargetView.from_target(saved))
        assert set(view) == {
            "targetId",
            "label",
            "mode",
            "baseUrl",
            "instanceId",
            "grantId",
            "hasGrant",
            "status",
            "createdAt",
            "updatedAt",
            "lastUsedAt",
        }
        assert view["hasGrant"] is True and saved.grant_token not in str(view)
        with pytest.raises(PeerError, match="peer_credentials_changed"):
            service.mark_revoked(first)
        assert service.mark_revoked(saved).grant_token is None
