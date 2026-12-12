from __future__ import annotations

import os
import platform
import ssl
from collections.abc import Iterable

_LINUX_CA_FILE_CANDIDATES: tuple[str, ...] = (
    "/etc/ssl/cert.pem",
    "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem",
    "/etc/pki/tls/cert.pem",
    "/etc/ssl/certs/ca-certificates.crt",
    "/etc/ssl/ca-bundle.pem",
)


def _find_ca_file(candidates: Iterable[str] = _LINUX_CA_FILE_CANDIDATES) -> str | None:
    for candidate in candidates:
        if os.path.isfile(candidate):
            return candidate
    return None


def create_client_ssl_context(*, ignore_unexpected_eof: bool = False) -> ssl.SSLContext:
    """Build a client SSLContext using env CA overrides or the native OS trust store."""
    cafile = os.environ.get("SSL_CERT_FILE")
    capath = os.environ.get("SSL_CERT_DIR")
    if cafile or capath:
        context: ssl.SSLContext = ssl.create_default_context(
            cafile=cafile or None,
            capath=capath or None,
        )
    elif platform.system() in {"Darwin", "Windows"}:
        import truststore

        context = truststore.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    else:
        defaults = ssl.get_default_verify_paths()
        if defaults.cafile or defaults.capath:
            context = ssl.create_default_context()
        elif fallback := _find_ca_file():
            context = ssl.create_default_context(cafile=fallback)
        else:
            context = ssl.create_default_context()

    if ignore_unexpected_eof:
        ignore_eof = getattr(ssl, "OP_IGNORE_UNEXPECTED_EOF", 0)
        if ignore_eof:
            context.options |= ignore_eof
    return context
