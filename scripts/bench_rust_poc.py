#!/usr/bin/env python3
"""Benchmark the Rust Conflua CLI in isolated temp environments."""

from __future__ import annotations

import argparse
import contextlib
import json
import os
import platform
import shlex
import shutil
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from dataclasses import asdict, dataclass
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

import psutil

MIB = 1024 * 1024
MCP_PROTOCOL_VERSION = "2025-03-26"


@dataclass(frozen=True)
class MetricSummary:
    median: float
    min: float
    max: float
    samples: list[float]


@dataclass(frozen=True)
class BackendBenchmark:
    label: str
    command: list[str]
    binary_size_mib: float | None
    version_ms: MetricSummary
    migrate_ms: MetricSummary
    mcp_handshake_ms: MetricSummary
    desktop_ready_ms: MetricSummary
    desktop_idle_rss_mib: MetricSummary


def _default_rust_bin() -> Path:
    repo_root = Path(__file__).resolve().parents[1]
    exe_name = "conflua-cli.exe" if sys.platform == "win32" else "conflua-cli"
    for profile in ("release", "debug"):
        candidate = repo_root / "target" / profile / exe_name
        if candidate.is_file():
            return candidate
    resolved = shutil.which("conflua-cli") or shutil.which("conflua")
    if resolved is not None:
        return Path(resolved)
    raise RuntimeError(
        "Could not locate Rust conflua-cli binary; build with `cargo build -p conflua-cli` "
        "or pass --rust-bin"
    )


def _summarize(samples: list[float]) -> MetricSummary:
    rounded = [round(value, 2) for value in samples]
    return MetricSummary(
        median=round(statistics.median(samples), 2),
        min=round(min(samples), 2),
        max=round(max(samples), 2),
        samples=rounded,
    )


def _binary_size_mib(path: Path | None) -> float | None:
    if path is None or not path.is_file():
        return None
    return round(path.stat().st_size / MIB, 2)


def _make_isolated_env(temp_root: Path) -> tuple[dict[str, str], Path]:
    home = temp_root / "home"
    user_root = home / ".conflua"
    static_dir = temp_root / "static"
    user_root.mkdir(parents=True, exist_ok=True)
    static_dir.mkdir(parents=True, exist_ok=True)
    (static_dir / "index.html").write_text(
        "<!doctype html><html><body>bench</body></html>",
        encoding="utf-8",
    )
    (user_root / ".env").write_text(
        "CONFLUA_SERVER__PORT=0\nCONFLUA_REMOTE_ACCESS__ENABLED=false\n",
        encoding="utf-8",
    )
    env = dict(os.environ)
    env["HOME"] = str(home)
    env["USERPROFILE"] = str(home)
    env["CONFLUA_PROFILE"] = ""
    env["CONFLUA_SERVER__PORT"] = "0"
    env["CONFLUA_REMOTE_ACCESS__ENABLED"] = "false"
    env["CONFLUA_STATIC__DIRECTORY"] = str(static_dir)
    env["PYTHONUTF8"] = "1"
    env["PYTHONUNBUFFERED"] = "1"
    env.pop("CONFLUA_DATABASE__URL", None)
    return env, temp_root


def _read_json_line(
    process: subprocess.Popen[str], *, timeout: float = 30.0, label: str = "stdout"
) -> dict[str, Any]:
    assert process.stdout is not None
    result: list[str] = []
    error: list[BaseException] = []

    def _reader() -> None:
        assert process.stdout is not None
        try:
            result.append(process.stdout.readline())
        except BaseException as exc:
            error.append(exc)

    thread = threading.Thread(target=_reader, daemon=True)
    thread.start()
    thread.join(timeout=timeout)
    if thread.is_alive():
        raise TimeoutError(f"Timed out after {timeout:.1f}s waiting for {label}")
    if error:
        raise error[0]
    line = result[0] if result else ""
    if not line:
        raise RuntimeError(f"Process closed stdout before {label} (rc={process.poll()})")
    payload = json.loads(line)
    if not isinstance(payload, dict):
        raise RuntimeError(f"Expected JSON object for {label}, got {payload!r}")
    return payload


def _measure_command(command: list[str], args: list[str]) -> float:
    with tempfile.TemporaryDirectory(prefix="conflua-bench-") as tmp:
        env, cwd = _make_isolated_env(Path(tmp))
        start = time.perf_counter()
        completed = subprocess.run(
            [*command, *args],
            env=env,
            cwd=cwd,
            capture_output=True,
            text=True,
            encoding="utf-8",
            timeout=60.0,
            check=False,
        )
        elapsed_ms = (time.perf_counter() - start) * 1000.0
        if completed.returncode != 0:
            raise RuntimeError(
                f"Command {[*command, *args]} failed (rc={completed.returncode}): "
                f"{completed.stderr.strip()}"
            )
        return elapsed_ms


def _measure_mcp_handshake(command: list[str]) -> float:
    with tempfile.TemporaryDirectory(prefix="conflua-bench-mcp-") as tmp:
        env, cwd = _make_isolated_env(Path(tmp))
        start = time.perf_counter()
        process = subprocess.Popen(
            [*command, "mcp"],
            env=env,
            cwd=cwd,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            bufsize=1,
        )
        try:
            assert process.stdin is not None
            process.stdin.write(
                json.dumps(
                    {
                        "jsonrpc": "2.0",
                        "id": 1,
                        "method": "initialize",
                        "params": {
                            "protocolVersion": MCP_PROTOCOL_VERSION,
                            "capabilities": {},
                            "clientInfo": {"name": "conflua-bench", "version": "1.0.0"},
                        },
                    },
                    separators=(",", ":"),
                )
                + "\n"
            )
            process.stdin.flush()
            init_resp = _read_json_line(process, timeout=30.0, label="MCP initialize")
            if init_resp.get("id") != 1 or "error" in init_resp:
                raise RuntimeError(f"Unexpected MCP initialize response: {init_resp!r}")

            process.stdin.write(
                json.dumps(
                    {"jsonrpc": "2.0", "method": "notifications/initialized"},
                    separators=(",", ":"),
                )
                + "\n"
            )
            process.stdin.write(
                json.dumps(
                    {"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}},
                    separators=(",", ":"),
                )
                + "\n"
            )
            process.stdin.flush()
            tools_resp = _read_json_line(process, timeout=30.0, label="MCP tools/list")
            elapsed_ms = (time.perf_counter() - start) * 1000.0
            if tools_resp.get("id") != 2 or "error" in tools_resp:
                raise RuntimeError(f"Unexpected MCP tools/list response: {tools_resp!r}")

            process.stdin.close()
            process.wait(timeout=10.0)
            return elapsed_ms
        finally:
            if process.poll() is None:
                process.kill()
                process.wait(timeout=5.0)
            for stream in (process.stdin, process.stdout, process.stderr):
                if stream is not None:
                    stream.close()


def _measure_process_tree_rss_mib(pid: int) -> float:
    proc = psutil.Process(pid)
    total_bytes = int(proc.memory_info().rss)
    for child in proc.children(recursive=True):
        try:
            total_bytes += int(child.memory_info().rss)
        except psutil.NoSuchProcess:
            continue
    return total_bytes / MIB


def _default_server_bin() -> Path:
    repo_root = Path(__file__).resolve().parents[1]
    exe_name = "conflua-server.exe" if sys.platform == "win32" else "conflua-server"
    for profile in ("release", "debug"):
        candidate = repo_root / "target" / profile / exe_name
        if candidate.is_file():
            return candidate
    raise RuntimeError(
        "Could not locate Rust conflua-server binary; build with `cargo build -p conflua-server` "
        "or pass --server-bin"
    )


def _measure_server_ready(server_command: list[str]) -> tuple[float, float]:
    with tempfile.TemporaryDirectory(prefix="conflua-bench-server-") as tmp:
        tmp_path = Path(tmp)
        env, cwd = _make_isolated_env(tmp_path)
        ready_file = tmp_path / "server-ready.json"
        env["CONFLUA_SERVER__READY_FILE"] = str(ready_file)
        env["CONFLUA_REMOTE_ACCESS__VISIBLE"] = "true"
        start = time.perf_counter()
        process = subprocess.Popen(
            server_command,
            env=env,
            cwd=cwd,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
        )
        try:
            deadline = time.monotonic() + 30.0
            ready_ms: float | None = None
            while time.monotonic() < deadline:
                if ready_file.is_file():
                    try:
                        payload = json.loads(ready_file.read_text(encoding="utf-8"))
                    except (OSError, json.JSONDecodeError):
                        payload = None
                    if isinstance(payload, dict) and str(payload.get("url") or "").startswith(
                        "http://127.0.0.1:"
                    ):
                        ready_ms = (time.perf_counter() - start) * 1000.0
                        break
                if process.poll() is not None:
                    stderr = process.stderr.read() if process.stderr is not None else ""
                    raise RuntimeError(
                        f"conflua-server exited before ready (rc={process.returncode}): {stderr}"
                    )
                time.sleep(0.02)
            if ready_ms is None:
                raise TimeoutError("Timed out waiting for conflua-server ready file")
            time.sleep(0.5)
            rss_mib = _measure_process_tree_rss_mib(process.pid)
            process.terminate()
            with contextlib.suppress(subprocess.TimeoutExpired):
                process.wait(timeout=10.0)
            return ready_ms, rss_mib
        finally:
            if process.poll() is None:
                process.kill()
                process.wait(timeout=5.0)
            if process.stderr is not None:
                process.stderr.close()


def benchmark_backend(
    label: str,
    command: list[str],
    *,
    server_command: list[str],
    binary_path: Path | None,
    warmup: int,
    runs: int,
) -> BackendBenchmark:
    for _ in range(warmup):
        _measure_command(command, ["--version"])
    version_samples = [_measure_command(command, ["--version"]) for _ in range(runs)]

    for _ in range(warmup):
        _measure_command(command, ["migrate", "-o", "json"])
    migrate_samples = [_measure_command(command, ["migrate", "-o", "json"]) for _ in range(runs)]

    for _ in range(warmup):
        _measure_mcp_handshake(command)
    mcp_samples = [_measure_mcp_handshake(command) for _ in range(runs)]

    for _ in range(warmup):
        _measure_server_ready(server_command)
    ready_samples: list[float] = []
    rss_samples: list[float] = []
    for _ in range(runs):
        ready_ms, rss_mib = _measure_server_ready(server_command)
        ready_samples.append(ready_ms)
        rss_samples.append(rss_mib)

    return BackendBenchmark(
        label=label,
        command=command,
        binary_size_mib=_binary_size_mib(binary_path),
        version_ms=_summarize(version_samples),
        migrate_ms=_summarize(migrate_samples),
        mcp_handshake_ms=_summarize(mcp_samples),
        desktop_ready_ms=_summarize(ready_samples),
        desktop_idle_rss_mib=_summarize(rss_samples),
    )


def _format_size(size_mib: float | None) -> str:
    return f"{size_mib:.2f} MiB" if size_mib is not None else "N/A (venv)"


def _format_ratio(py_val: float, rust_val: float) -> str:
    if rust_val <= 0:
        return "N/A"
    return f"{py_val / rust_val:.2f}x"


@dataclass(frozen=True)
class BundleArtifact:
    label: str
    path: str
    size_mib: float


def _dir_size_mib(path: Path) -> float:
    total = 0
    for item in path.rglob("*"):
        if item.is_symlink():
            continue
        if item.is_file():
            total += item.stat().st_size
    return round(total / MIB, 2)


def _resolve_bundle_artifacts(
    *,
    macos_app: Path | None,
    archive: Path | None,
) -> list[BundleArtifact]:
    artifacts: list[BundleArtifact] = []
    repo_dist = Path(__file__).resolve().parents[1] / "dist"

    resolved_app: Path | None = None
    if macos_app is not None:
        candidate = macos_app.resolve()
        if not candidate.is_dir():
            raise SystemExit(f"macOS app bundle not found: {candidate}")
        resolved_app = candidate
    else:
        default_app = repo_dist / "Conflua.app"
        if default_app.is_dir():
            resolved_app = default_app.resolve()
    if resolved_app is not None:
        artifacts.append(
            BundleArtifact(
                label=f"macOS app bundle (`{resolved_app.name}`)",
                path=str(resolved_app),
                size_mib=_dir_size_mib(resolved_app),
            )
        )

    resolved_archive: Path | None = None
    if archive is not None:
        candidate = archive.resolve()
        if not candidate.is_file():
            raise SystemExit(f"Archive not found: {candidate}")
        resolved_archive = candidate
    elif repo_dist.is_dir():
        matches = sorted(
            (p for p in repo_dist.glob("conflua-*-macos-*.zip") if p.is_file()),
            key=lambda p: p.stat().st_mtime,
            reverse=True,
        )
        if matches:
            resolved_archive = matches[0].resolve()
    if resolved_archive is not None:
        artifacts.append(
            BundleArtifact(
                label=f"Desktop archive (`{resolved_archive.name}`)",
                path=str(resolved_archive),
                size_mib=round(resolved_archive.stat().st_size / MIB, 2),
            )
        )
    return artifacts


def render_markdown(
    results: list[BackendBenchmark],
    *,
    warmup: int,
    runs: int,
    bundles: list[BundleArtifact] | None = None,
) -> str:
    lines = [
        "### Conflua Backend Benchmark (isolated `/tmp` + temp `HOME`)",
        "",
        f"- Platform: `{platform.system()} {platform.machine()}` (`{platform.platform()}`)",
        f"- Warmup: `{warmup}`, Measured runs: `{runs}` (median reported)",
        "",
    ]
    if len(results) == 2:
        py_res, rs_res = results
        mcp_ratio = _format_ratio(py_res.mcp_handshake_ms.median, rs_res.mcp_handshake_ms.median)
        ready_ratio = _format_ratio(py_res.desktop_ready_ms.median, rs_res.desktop_ready_ms.median)
        rss_ratio = _format_ratio(
            py_res.desktop_idle_rss_mib.median, rs_res.desktop_idle_rss_mib.median
        )
        lines.extend(
            [
                "| Metric | Python | Rust PoC | Ratio (Python / Rust) |",
                "| --- | ---: | ---: | ---: |",
                f"| Binary size | {_format_size(py_res.binary_size_mib)} "
                f"| {_format_size(rs_res.binary_size_mib)} | N/A |",
                f"| `--version` (ms) | {py_res.version_ms.median:.2f} "
                f"| {rs_res.version_ms.median:.2f} "
                f"| {_format_ratio(py_res.version_ms.median, rs_res.version_ms.median)} |",
                f"| Offline `migrate -o json` (ms) | {py_res.migrate_ms.median:.2f} "
                f"| {rs_res.migrate_ms.median:.2f} "
                f"| {_format_ratio(py_res.migrate_ms.median, rs_res.migrate_ms.median)} |",
                f"| `mcp` stdio handshake (ms) | {py_res.mcp_handshake_ms.median:.2f} "
                f"| {rs_res.mcp_handshake_ms.median:.2f} | {mcp_ratio} |",
                f"| `conflua-server` ready (ms) | {py_res.desktop_ready_ms.median:.2f} "
                f"| {rs_res.desktop_ready_ms.median:.2f} | {ready_ratio} |",
                f"| `conflua-server` idle RSS (MiB) | {py_res.desktop_idle_rss_mib.median:.2f} "
                f"| {rs_res.desktop_idle_rss_mib.median:.2f} | {rss_ratio} |",
            ]
        )
    else:
        res = results[0]
        lines.extend(
            [
                f"| Metric | {res.label} (median) | Min | Max |",
                "| --- | ---: | ---: | ---: |",
                f"| Binary size | {_format_size(res.binary_size_mib)} | - | - |",
                f"| `--version` (ms) | {res.version_ms.median:.2f} "
                f"| {res.version_ms.min:.2f} | {res.version_ms.max:.2f} |",
                f"| Offline `migrate -o json` (ms) | {res.migrate_ms.median:.2f} "
                f"| {res.migrate_ms.min:.2f} | {res.migrate_ms.max:.2f} |",
                f"| `mcp` stdio handshake (ms) | {res.mcp_handshake_ms.median:.2f} "
                f"| {res.mcp_handshake_ms.min:.2f} | {res.mcp_handshake_ms.max:.2f} |",
                f"| `conflua-server` ready (ms) | {res.desktop_ready_ms.median:.2f} "
                f"| {res.desktop_ready_ms.min:.2f} | {res.desktop_ready_ms.max:.2f} |",
                f"| `conflua-server` idle RSS (MiB) | {res.desktop_idle_rss_mib.median:.2f} "
                f"| {res.desktop_idle_rss_mib.min:.2f} "
                f"| {res.desktop_idle_rss_mib.max:.2f} |",
            ]
        )
    if bundles:
        lines.extend(
            [
                "",
                "| Bundle Artifact | Size (MiB) |",
                "| --- | ---: |",
            ]
        )
        for item in bundles:
            lines.append(f"| {item.label} | {item.size_mib:.2f} |")
    return "\n".join(lines)


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Benchmark the Rust Conflua CLI.")
    parser.add_argument(
        "--rust-bin",
        type=Path,
        default=None,
        help="Path to Rust conflua-cli binary (defaults to target/{release,debug}/conflua-cli).",
    )
    parser.add_argument(
        "--server-bin",
        type=Path,
        default=None,
        help=(
            "Path to Rust conflua-server binary "
            "(defaults to target/{release,debug}/conflua-server)."
        ),
    )
    parser.add_argument(
        "--baseline-cmd",
        default="",
        help="Optional baseline command for side-by-side comparison.",
    )
    parser.add_argument("--warmup", type=int, default=1, help="Warmup iterations per metric.")
    parser.add_argument("--runs", type=int, default=5, help="Measured iterations per metric.")
    parser.add_argument(
        "--macos-app",
        type=Path,
        default=None,
        help="Optional path to packaged Conflua.app bundle (auto-detects dist/Conflua.app).",
    )
    parser.add_argument(
        "--archive",
        type=Path,
        default=None,
        help=(
            "Optional path to packaged desktop ZIP archive "
            "(auto-detects dist/conflua-*-macos-*.zip)."
        ),
    )
    parser.add_argument(
        "--json-out",
        type=Path,
        default=None,
        help="Optional path to write structured JSON results.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if args.warmup < 0 or args.runs <= 0:
        raise SystemExit("--warmup must be >= 0 and --runs must be > 0")

    rust_bin = args.rust_bin.resolve() if args.rust_bin is not None else _default_rust_bin()
    if not rust_bin.is_file():
        raise SystemExit(f"Rust binary not found: {rust_bin}")
    server_bin = args.server_bin.resolve() if args.server_bin is not None else _default_server_bin()
    if not server_bin.is_file():
        raise SystemExit(f"Rust server binary not found: {server_bin}")

    results: list[BackendBenchmark] = []
    if args.baseline_cmd.strip():
        results.append(
            benchmark_backend(
                "Baseline",
                shlex.split(args.baseline_cmd),
                server_command=[str(server_bin)],
                binary_path=None,
                warmup=args.warmup,
                runs=args.runs,
            )
        )
    results.append(
        benchmark_backend(
            "Rust",
            [str(rust_bin)],
            server_command=[str(server_bin)],
            binary_path=rust_bin,
            warmup=args.warmup,
            runs=args.runs,
        )
    )

    bundles = _resolve_bundle_artifacts(macos_app=args.macos_app, archive=args.archive)
    print(render_markdown(results, warmup=args.warmup, runs=args.runs, bundles=bundles))

    if args.json_out is not None:
        payload: dict[str, Any] = {
            "generatedAt": datetime.now(UTC).isoformat(),
            "platform": platform.platform(),
            "system": platform.system(),
            "machine": platform.machine(),
            "pythonVersion": platform.python_version(),
            "warmup": args.warmup,
            "runs": args.runs,
            "results": [asdict(item) for item in results],
        }
        if bundles:
            payload["bundleArtifacts"] = [asdict(item) for item in bundles]
        args.json_out.parent.mkdir(parents=True, exist_ok=True)
        args.json_out.write_text(
            json.dumps(payload, ensure_ascii=False, indent=2) + "\n",
            encoding="utf-8",
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
