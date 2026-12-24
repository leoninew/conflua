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

_DEBUG_KEYSTORE_KEYS = (
    "CONFLUA_ANDROID_DEBUG_KEYSTORE_PATH",
    "CONFLUA_ANDROID_DEBUG_KEYSTORE_PASSWORD",
    "CONFLUA_ANDROID_DEBUG_KEY_ALIAS",
    "CONFLUA_ANDROID_DEBUG_KEY_PASSWORD",
)

_RELEASE_KEYSTORE_KEYS = (
    "CONFLUA_ANDROID_KEYSTORE_PATH",
    "CONFLUA_ANDROID_KEYSTORE_PASSWORD",
    "CONFLUA_ANDROID_KEY_ALIAS",
    "CONFLUA_ANDROID_KEY_PASSWORD",
)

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
        *_RELEASE_KEYSTORE_KEYS,
        *_DEBUG_KEYSTORE_KEYS,
        "CONFLUA_ANDROID_REQUIRE_SIGNED",
        "CONFLUA_ANDROID_VERSION_NAME",
        "CONFLUA_ANDROID_VERSION_CODE",
    }
)


def _parse_bool_env(raw: str | None, *, name: str) -> bool | None:
    if raw is None:
        return None
    normalized = raw.strip().lower()
    if not normalized:
        return None
    if normalized in {"1", "true", "yes"}:
        return True
    if normalized in {"0", "false", "no"}:
        return False
    raise ValueError(f"Invalid boolean value for {name}: {raw!r} (expected 1/0/true/false/yes/no)")


def default_variant_for_profile(profile: str) -> str:
    return "release" if profile.strip().lower() == "prod" else "debug"


def _expand_repo_path(raw_path: str, repo_root: Path) -> Path:
    candidate = Path(raw_path.strip()).expanduser()
    return candidate.resolve() if candidate.is_absolute() else (repo_root / candidate).resolve()


def resolve_keystore_file(raw_path: str, repo_root: Path) -> Path | None:
    """Resolve an explicitly configured keystore path relative to repo_root (or absolute)."""
    cleaned = raw_path.strip()
    if not cleaned:
        return None
    resolved = _expand_repo_path(cleaned, repo_root)
    return resolved if resolved.is_file() else None


def _has_release_keystore_properties(repo_root: Path) -> bool:
    props_path = repo_root / "mobile" / "android" / "keystore.properties"
    if not props_path.is_file():
        return False
    props: dict[str, str] = {}
    for raw_line in props_path.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        if not line or line.startswith(("#", "!")):
            continue
        sep = "=" if "=" in line else (":" if ":" in line else "")
        if not sep:
            continue
        key, value = line.split(sep, 1)
        props[key.strip()] = value.strip()
    if not all(props.get(k) for k in ("storeFile", "storePassword", "keyAlias", "keyPassword")):
        return False
    store_file = Path(props["storeFile"]).expanduser()
    resolved = (
        store_file.resolve()
        if store_file.is_absolute()
        else (repo_root / "mobile" / "android" / "app" / store_file).resolve()
    )
    return resolved.is_file()


def build_android_env(
    repo_root: Path,
    profile: str,
    *,
    variant: str | None = None,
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

    effective_variant = (variant or "").strip() or default_variant_for_profile(profile)
    is_prod = profile.strip().lower() == "prod"
    require_signed = bool(
        _parse_bool_env(
            env.get("CONFLUA_ANDROID_REQUIRE_SIGNED"),
            name="CONFLUA_ANDROID_REQUIRE_SIGNED",
        )
    )

    if effective_variant == "debug":
        debug_path = (env.get("CONFLUA_ANDROID_DEBUG_KEYSTORE_PATH") or "").strip()
        debug_store_password = (env.get("CONFLUA_ANDROID_DEBUG_KEYSTORE_PASSWORD") or "").strip()
        debug_key_alias = (env.get("CONFLUA_ANDROID_DEBUG_KEY_ALIAS") or "").strip()
        debug_key_password = (env.get("CONFLUA_ANDROID_DEBUG_KEY_PASSWORD") or "").strip()
        if not is_prod:
            debug_path = debug_path or (env.get("CONFLUA_ANDROID_KEYSTORE_PATH") or "").strip()
            debug_store_password = (
                debug_store_password or (env.get("CONFLUA_ANDROID_KEYSTORE_PASSWORD") or "").strip()
            )
            debug_key_alias = (
                debug_key_alias or (env.get("CONFLUA_ANDROID_KEY_ALIAS") or "").strip()
            )
            debug_key_password = (
                debug_key_password or (env.get("CONFLUA_ANDROID_KEY_PASSWORD") or "").strip()
            )

        for key in (*_DEBUG_KEYSTORE_KEYS, *_RELEASE_KEYSTORE_KEYS):
            env.pop(key, None)

        debug_fields = {
            "CONFLUA_ANDROID_DEBUG_KEYSTORE_PATH": debug_path,
            "CONFLUA_ANDROID_DEBUG_KEYSTORE_PASSWORD": debug_store_password,
            "CONFLUA_ANDROID_DEBUG_KEY_ALIAS": debug_key_alias,
            "CONFLUA_ANDROID_DEBUG_KEY_PASSWORD": debug_key_password,
        }
        if any(debug_fields.values()):
            missing = [name for name, val in debug_fields.items() if not val]
            if missing:
                raise ValueError(
                    "Incomplete Android debug keystore configuration; missing: "
                    + ", ".join(missing)
                )
            resolved = resolve_keystore_file(debug_path, repo_root)
            if resolved is None:
                expected = _expand_repo_path(debug_path, repo_root)
                raise FileNotFoundError(f"Debug keystore not found: {expected}")
            env["CONFLUA_ANDROID_DEBUG_KEYSTORE_PATH"] = str(resolved)
            env["CONFLUA_ANDROID_DEBUG_KEYSTORE_PASSWORD"] = debug_store_password
            env["CONFLUA_ANDROID_DEBUG_KEY_ALIAS"] = debug_key_alias
            env["CONFLUA_ANDROID_DEBUG_KEY_PASSWORD"] = debug_key_password
    else:
        for key in _DEBUG_KEYSTORE_KEYS:
            env.pop(key, None)

        release_path = (env.get("CONFLUA_ANDROID_KEYSTORE_PATH") or "").strip()
        release_store_password = (env.get("CONFLUA_ANDROID_KEYSTORE_PASSWORD") or "").strip()
        release_key_alias = (env.get("CONFLUA_ANDROID_KEY_ALIAS") or "").strip()
        release_key_password = (env.get("CONFLUA_ANDROID_KEY_PASSWORD") or "").strip()
        release_fields = {
            "CONFLUA_ANDROID_KEYSTORE_PATH": release_path,
            "CONFLUA_ANDROID_KEYSTORE_PASSWORD": release_store_password,
            "CONFLUA_ANDROID_KEY_ALIAS": release_key_alias,
            "CONFLUA_ANDROID_KEY_PASSWORD": release_key_password,
        }
        if any(release_fields.values()):
            missing = [name for name, val in release_fields.items() if not val]
            if missing:
                raise ValueError(
                    "Incomplete Android release keystore configuration; missing: "
                    + ", ".join(missing)
                )
            resolved = resolve_keystore_file(release_path, repo_root)
            if resolved is None:
                expected = _expand_repo_path(release_path, repo_root)
                raise FileNotFoundError(f"Release keystore not found: {expected}")
            env["CONFLUA_ANDROID_KEYSTORE_PATH"] = str(resolved)
            env["CONFLUA_ANDROID_KEYSTORE_PASSWORD"] = release_store_password
            env["CONFLUA_ANDROID_KEY_ALIAS"] = release_key_alias
            env["CONFLUA_ANDROID_KEY_PASSWORD"] = release_key_password
        else:
            if require_signed and not _has_release_keystore_properties(repo_root):
                raise RuntimeError(
                    "CONFLUA_ANDROID_REQUIRE_SIGNED is enabled, but Android release keystore "
                    "variables (CONFLUA_ANDROID_KEYSTORE_PATH/PASSWORD/KEY_ALIAS/KEY_PASSWORD) "
                    "and valid release entries in mobile/android/keystore.properties are not "
                    "configured."
                )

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
    build_parser.add_argument("--variant", default="")
    build_parser.add_argument("--gradle-flags", default="")

    install_parser = subparsers.add_parser("install")
    install_parser.add_argument("--profile", default="dev")
    install_parser.add_argument("--variant", default="")
    install_parser.add_argument("--serial", default="")

    args = parser.parse_args(argv)
    effective_variant = (
        "debug"
        if args.action == "test"
        else ((args.variant or "").strip() or default_variant_for_profile(args.profile))
    )
    try:
        env = build_android_env(repo_root, args.profile, variant=effective_variant)
    except (FileNotFoundError, RuntimeError, ValueError) as error:
        print(str(error), file=sys.stderr)
        return 1
    android_dir = repo_root / "mobile" / "android"

    if args.action == "test":
        cmd = gradle_command("testDebugUnitTest", gradle_flags=args.gradle_flags, env=env)
        return subprocess.run(cmd, cwd=android_dir, env=env, check=False).returncode

    if args.action == "build":
        try:
            expected_apk, unsigned_apk = apk_paths(repo_root, effective_variant)
        except ValueError as error:
            print(str(error), file=sys.stderr)
            return 1
        if effective_variant == "debug":
            debug_ks = env.get("CONFLUA_ANDROID_DEBUG_KEYSTORE_PATH")
            if debug_ks:
                print(f"Android debug signing: {debug_ks}")
            else:
                print("Android debug signing: default user keystore (~/.android/debug.keystore)")
        else:
            release_ks = env.get("CONFLUA_ANDROID_KEYSTORE_PATH")
            if release_ks:
                if not Path(release_ks).is_file():
                    print(f"Release keystore not found: {release_ks}", file=sys.stderr)
                    return 1
                print(f"Android release signing: {release_ks}")
            else:
                print(
                    "Android release signing: not configured "
                    "(using mobile/android/keystore.properties if present, else unsigned)"
                )
        task = "assembleRelease" if effective_variant == "release" else "assembleDebug"
        cmd = gradle_command(task, gradle_flags=args.gradle_flags, env=env)
        rc = subprocess.run(cmd, cwd=android_dir, env=env, check=False).returncode
        if rc != 0:
            return rc
        if (
            effective_variant == "release"
            and not expected_apk.is_file()
            and unsigned_apk
            and unsigned_apk.is_file()
        ):
            if _parse_bool_env(
                env.get("CONFLUA_ANDROID_REQUIRE_SIGNED"),
                name="CONFLUA_ANDROID_REQUIRE_SIGNED",
            ):
                print(
                    "CONFLUA_ANDROID_REQUIRE_SIGNED is enabled, but only unsigned Release APK "
                    f"was produced: {unsigned_apk.relative_to(repo_root).as_posix()}",
                    file=sys.stderr,
                )
                return 1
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
        expected_apk, _ = apk_paths(repo_root, effective_variant)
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
