from __future__ import annotations

import platform
import ssl
from types import SimpleNamespace

import pytest
import truststore

from conflua.infrastructure import tls


@pytest.mark.parametrize("system", ["Darwin", "Windows"])
def test_create_client_ssl_context_uses_truststore_on_desktop_platforms(
    monkeypatch: pytest.MonkeyPatch, system: str
) -> None:
    monkeypatch.delenv("SSL_CERT_FILE", raising=False)
    monkeypatch.delenv("SSL_CERT_DIR", raising=False)
    monkeypatch.setattr(platform, "system", lambda: system)

    sentinel = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    calls: list[int] = []

    def fake_truststore_context(protocol: int) -> ssl.SSLContext:
        calls.append(protocol)
        return sentinel

    monkeypatch.setattr(truststore, "SSLContext", fake_truststore_context)

    context = tls.create_client_ssl_context(ignore_unexpected_eof=True)

    assert context is sentinel
    assert calls == [ssl.PROTOCOL_TLS_CLIENT]
    ignore_eof = getattr(ssl, "OP_IGNORE_UNEXPECTED_EOF", 0)
    if ignore_eof:
        assert context.options & ignore_eof


def test_create_client_ssl_context_prefers_ssl_cert_env_vars(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setenv("SSL_CERT_FILE", "/custom/ca.pem")
    monkeypatch.delenv("SSL_CERT_DIR", raising=False)
    monkeypatch.setattr(platform, "system", lambda: "Darwin")

    sentinel = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    received: list[tuple[str | None, str | None]] = []

    def fake_default_context(
        *, cafile: str | None = None, capath: str | None = None
    ) -> ssl.SSLContext:
        received.append((cafile, capath))
        return sentinel

    monkeypatch.setattr(ssl, "create_default_context", fake_default_context)

    assert tls.create_client_ssl_context() is sentinel
    assert received == [("/custom/ca.pem", None)]


def test_create_client_ssl_context_uses_linux_ca_fallback_when_defaults_missing(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.delenv("SSL_CERT_FILE", raising=False)
    monkeypatch.delenv("SSL_CERT_DIR", raising=False)
    monkeypatch.setattr(platform, "system", lambda: "Linux")
    monkeypatch.setattr(
        ssl,
        "get_default_verify_paths",
        lambda: SimpleNamespace(cafile=None, capath=None),
    )
    monkeypatch.setattr(tls, "_find_ca_file", lambda: "/etc/ssl/certs/ca-certificates.crt")

    sentinel = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    received: list[str | None] = []

    def fake_default_context(*, cafile: str | None = None) -> ssl.SSLContext:
        received.append(cafile)
        return sentinel

    monkeypatch.setattr(ssl, "create_default_context", fake_default_context)

    assert tls.create_client_ssl_context() is sentinel
    assert received == ["/etc/ssl/certs/ca-certificates.crt"]
