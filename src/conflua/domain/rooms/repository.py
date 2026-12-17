from __future__ import annotations

import re
from ipaddress import IPv6Address
from urllib.parse import urlsplit

_SUPPORTED_SCHEMES = frozenset({"ssh", "http", "https", "git"})
_DEFAULT_PORTS: dict[str, int] = {
    "ssh": 22,
    "http": 80,
    "https": 443,
    "git": 9418,
}
_HOST_PATTERN = re.compile(r"^[a-z0-9._-]+$")
_SCP_PATTERN = re.compile(
    r"^(?:(?P<user>[^@/\s]+)@)?(?P<host>[A-Za-z0-9._-]+|\[[0-9A-Fa-f:]+\]):(?P<path>[^/\s].*)$"
)


def _normalize_host(raw_host: str) -> str | None:
    if raw_host.startswith("[") and raw_host.endswith("]"):
        inner = raw_host[1:-1]
        if not inner or "%" in inner:
            return None
        try:
            parsed = IPv6Address(inner)
        except ValueError:
            return None
        return f"[{parsed.compressed.lower()}]"
    if ":" in raw_host:
        if "%" in raw_host:
            return None
        try:
            parsed = IPv6Address(raw_host)
        except ValueError:
            return None
        return f"[{parsed.compressed.lower()}]"
    host = raw_host.rstrip(".").lower()
    if (
        not host
        or ".." in host
        or host.startswith((".", "-"))
        or host.endswith("-")
        or not _HOST_PATTERN.fullmatch(host)
    ):
        return None
    return host


def _normalize_path(raw_path: str) -> str | None:
    cleaned = raw_path.strip("/")
    if not cleaned:
        return None
    segments = [segment for segment in cleaned.split("/") if segment]
    if not segments or any(segment == ".." for segment in segments):
        return None
    joined = "/".join(segments)
    if joined.lower().endswith(".git"):
        joined = joined[:-4]
    joined = joined.strip("/")
    if not joined:
        return None
    final_segments = [segment for segment in joined.split("/") if segment]
    if not final_segments or any(segment == ".." for segment in final_segments):
        return None
    return "/".join(final_segments).lower()


def normalize_repository_url(raw: str) -> str | None:
    """Normalize a Git remote URL to a credential-free lowercase ``host[:port]/path`` key.

    Supports SCP-style remotes (``git@host:owner/repo.git``) and ``ssh``/``http``/``https``/``git``
    URLs. Strips credentials, query strings, fragments, default ports, and ``.git`` suffixes, and
    rejects local filesystem paths.
    """
    if not isinstance(raw, str):
        return None
    value = raw.strip()
    if not value:
        return None
    if any(
        ord(char) < 0x20 or ord(char) == 0x7F or not char.isprintable() or char.isspace()
        for char in value
    ):
        return None
    if "\\" in value:
        return None
    lower = value.lower()
    if (
        lower.startswith("file:")
        or value.startswith(("/", "./", "../", "~/"))
        or value in {".", "..", "~"}
        or (len(value) >= 2 and value[0].isalpha() and value[1] == ":")
    ):
        return None

    if "://" in value:
        try:
            parts = urlsplit(value)
        except ValueError:
            return None
        scheme = parts.scheme.lower()
        if scheme not in _SUPPORTED_SCHEMES:
            return None
        authority = parts.netloc.rsplit("@", 1)[-1]
        if not authority or (authority.endswith(":") and not authority.endswith("]")):
            return None
        try:
            port = parts.port
        except ValueError:
            return None
        if port == 0:
            return None
        if not parts.hostname:
            return None
        host = _normalize_host(parts.hostname)
        if host is None:
            return None
        host_with_port = (
            f"{host}:{port}" if port is not None and port != _DEFAULT_PORTS[scheme] else host
        )
        path = _normalize_path(parts.path)
        if path is None:
            return None
        return f"{host_with_port}/{path}".lower()

    match = _SCP_PATTERN.fullmatch(value)
    if match is None:
        return None
    user = match.group("user")
    raw_host = match.group("host")
    raw_path = match.group("path").split("#", 1)[0].split("?", 1)[0]
    if user is None and raw_host.lower() in (_SUPPORTED_SCHEMES | {"file"}):
        return None
    first_segment = raw_path.split("/", 1)[0]
    if first_segment.isdigit():
        return None
    host = _normalize_host(raw_host)
    if host is None:
        return None
    path = _normalize_path(raw_path)
    if path is None:
        return None
    return f"{host}/{path}".lower()
