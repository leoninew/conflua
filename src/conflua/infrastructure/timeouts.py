from __future__ import annotations

GIT_WORKTREE_TIMEOUT_SECONDS = 30.0
CODEX_CONFIG_COMMAND_TIMEOUT_SECONDS = 8.0
ACP_CANCEL_MAX_TIMEOUT_SECONDS = 5.0
ACP_CLOSE_TIMEOUT_SECONDS = 5.0
CODEX_RESUME_MAX_TIMEOUT_SECONDS = 55.0


def codex_daemon_start_timeout(rpc_timeout: float) -> float:
    """Clamp the best-effort Codex daemon start timeout to [10s, 30s]."""
    return min(max(float(rpc_timeout), 10.0), 30.0)


def codex_daemon_restart_timeout(rpc_timeout: float) -> float:
    """Compute the Codex daemon restart timeout capped at 55s (< client RUNTIME 60s)."""
    # Keep at least 5s headroom under the 60s client RUNTIME profile so the API
    # can return a structured 503 error instead of racing the client read timeout.
    return min(max(float(rpc_timeout) * 1.5, 30.0), CODEX_RESUME_MAX_TIMEOUT_SECONDS)


def codex_resume_timeout(rpc_timeout: float) -> float:
    """Cap a single Codex resume operation below the 60s client RUNTIME timeout."""
    return min(float(rpc_timeout), CODEX_RESUME_MAX_TIMEOUT_SECONDS)
