"""Run Android Gradle and ADB tasks using repository .env.<profile> configuration."""

from __future__ import annotations

import argparse
import os
import shlex
import subprocess
import sys
from collections.abc import Mapping, Sequence
from pathlib import Path

from dotenv import dotenv_values

REPO_ROOT = Path(__file__).resolve().parent.parent

_ANDROID_ENV_KEYS = frozenset(
    {
        "ANDROID_JAVA_HOME",
        "JAVA_HOME",
        "ANDROID_HOME",
        "ANDROID_SDK_ROOT",
        "ANDROID_GRADLE_FLAGS",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "NO_PROXY",
        "http_proxy",
        "https_proxy",
        "no_proxy",
        "CONFLUA_ANDROID_KEYSTORE_PATH",
        "CONFLUA_ANDROID_KEYSTORE_PASSWORD",
        "CONFLUA_ANDROID_KEY_ALIAS",
        "CONFLUA_ANDROID_KEY_PASSWORD",
        "CONFLUA_ANDROID_VERSION_NAME",
        "CONFLUA_ANDROID_VERSION_CODE",
    }
)


def build_android_env(
    repo_root: Path,
    profile: str,
    *,
    base_env: Mapping[str, str] | None = None,
    platform: str = sys.platform,
) -> dict[str, str]:
    """Merge Android toolchain/signing variables from .env.<profile> under base_env."""
    env = dict(os.environ if base_env is None else base_env)
    env_file = repo_root / f".env.{profile}"
    if env_file.is_file():
        loaded = dotenv_values(env_file, encoding="utf-8", interpolate=False)
        for key, value in loaded.items():
            if key in _ANDROID_ENV_KEYS and value is not None and not env.get(key):
                env[key] = value

    java_home = env.get("ANDROID_JAVA_HOME") or env.get("JAVA_HOME") or ""
    if java_home.strip():
        normalized_java = java_home.strip()
        if platform == "win32":
            normalized_java = normalized_java.replace("/", "\\")
        env["JAVA_HOME"] = normalized_java

    android_home = (env.get("ANDROID_HOME") or env.get("ANDROID_SDK_ROOT") or "").strip()
    if android_home:
        normalized_sdk = android_home.replace("/", "\\") if platform == "win32" else android_home
        env["ANDROID_HOME"] = normalized_sdk
        env["ANDROID_SDK_ROOT"] = normalized_sdk

    keystore_path = (env.get("CONFLUA_ANDROID_KEYSTORE_PATH") or "").strip()
    if keystore_path:
        candidate = Path(keystore_path)
        if not candidate.is_absolute():
            candidate = (repo_root / candidate).resolve()
        env["CONFLUA_ANDROID_KEYSTORE_PATH"] = str(candidate)

    return env


def resolve_adb_executable(env: Mapping[str, str], *, platform: str = sys.platform) -> str:
    exe_name = "adb.exe" if platform == "win32" else "adb"
    sdk_root = (env.get("ANDROID_HOME") or env.get("ANDROID_SDK_ROOT") or "").strip()
    if sdk_root:
        candidate = Path(sdk_root) / "platform-tools" / exe_name
        if candidate.is_file():
            return str(candidate)
    return exe_name


def gradle_command(
    task: str,
    *,
    gradle_flags: str,
    env: Mapping[str, str],
    platform: str = sys.platform,
) -> list[str]:
    raw_flags = gradle_flags.strip() or (env.get("ANDROID_GRADLE_FLAGS") or "").strip()
    extra = shlex.split(raw_flags) if raw_flags else []
    if platform == "win32":
        return ["cmd.exe", "/c", "gradlew.bat", task, *extra]
    return ["./gradlew", task, *extra]


def apk_paths(repo_root: Path, variant: str) -> tuple[Path, Path | None]:
    if variant == "debug":
        return (
            repo_root / "mobile/android/app/build/outputs/apk/debug/app-debug.apk",
            None,
        )
    if variant == "release":
        return (
            repo_root / "mobile/android/app/build/outputs/apk/release/app-release.apk",
            repo_root / "mobile/android/app/build/outputs/apk/release/app-release-unsigned.apk",
        )
    raise ValueError(f"Unsupported variant {variant!r} (expected debug or release)")


def main(argv: Sequence[str] | None = None, *, repo_root: Path = REPO_ROOT) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="action", required=True)

    test_parser = subparsers.add_parser("test")
    test_parser.add_argument("--profile", default="dev")
    test_parser.add_argument("--gradle-flags", default="")

    build_parser = subparsers.add_parser("build")
    build_parser.add_argument("--profile", default="dev")
    build_parser.add_argument("--variant", default="debug")
    build_parser.add_argument("--gradle-flags", default="")

    install_parser = subparsers.add_parser("install")
    install_parser.add_argument("--profile", default="dev")
    install_parser.add_argument("--variant", default="debug")
    install_parser.add_argument("--serial", default="")

    args = parser.parse_args(argv)
    env = build_android_env(repo_root, args.profile)
    android_dir = repo_root / "mobile" / "android"

    if args.action == "test":
        cmd = gradle_command("testDebugUnitTest", gradle_flags=args.gradle_flags, env=env)
        return subprocess.run(cmd, cwd=android_dir, env=env, check=False).returncode

    if args.action == "build":
        try:
            expected_apk, unsigned_apk = apk_paths(repo_root, args.variant)
        except ValueError as error:
            print(str(error), file=sys.stderr)
            return 1
        task = "assembleRelease" if args.variant == "release" else "assembleDebug"
        cmd = gradle_command(task, gradle_flags=args.gradle_flags, env=env)
        rc = subprocess.run(cmd, cwd=android_dir, env=env, check=False).returncode
        if rc != 0:
            return rc
        if (
            args.variant == "release"
            and not expected_apk.is_file()
            and unsigned_apk
            and unsigned_apk.is_file()
        ):
            print(f"Built unsigned Release APK: {unsigned_apk.relative_to(repo_root).as_posix()}")
            return 0
        if not expected_apk.is_file():
            print(
                f"APK not found: {expected_apk.relative_to(repo_root).as_posix()}",
                file=sys.stderr,
            )
            return 1
        print(f"Built APK: {expected_apk.relative_to(repo_root).as_posix()}")
        return 0

    try:
        expected_apk, _ = apk_paths(repo_root, args.variant)
    except ValueError as error:
        print(str(error), file=sys.stderr)
        return 1
    if not expected_apk.is_file():
        print(
            f"Installable signed APK not found: {expected_apk.relative_to(repo_root).as_posix()}",
            file=sys.stderr,
        )
        return 1
    adb = resolve_adb_executable(env)
    cmd = [adb]
    if args.serial.strip():
        cmd.extend(["-s", args.serial.strip()])
    cmd.extend(["install", "-r", str(expected_apk)])
    return subprocess.run(cmd, cwd=repo_root, env=env, check=False).returncode


if __name__ == "__main__":
    raise SystemExit(main())
