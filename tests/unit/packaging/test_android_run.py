from __future__ import annotations

from importlib import import_module
from pathlib import Path
from typing import Any

import pytest


def _load_android_run(monkeypatch: pytest.MonkeyPatch) -> Any:
    monkeypatch.syspath_prepend(str(Path(__file__).resolve().parents[3] / "scripts"))
    return import_module("android_run")


def test_build_android_env_loads_profile_dotenv_with_env_override_and_relative_keystore(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    script = _load_android_run(monkeypatch)
    (tmp_path / "data").mkdir()
    ks = tmp_path / "data" / "conflua-release.jks"
    ks.write_bytes(b"fake")
    (tmp_path / ".env.prod").write_text(
        "\n".join(
            [
                "CONFLUA_DATABASE__URL=postgresql+psycopg://ignored/db",
                "ANDROID_JAVA_HOME=/opt/jdk-21",
                "ANDROID_HOME=/opt/android-sdk",
                "ANDROID_GRADLE_FLAGS=-Dhttps.proxyHost=127.0.0.1 -Dhttps.proxyPort=7890",
                "CONFLUA_ANDROID_KEYSTORE_PATH=data/conflua-release.jks",
                "CONFLUA_ANDROID_KEYSTORE_PASSWORD=secret-pw",
                "CONFLUA_ANDROID_KEY_ALIAS=conflua-release",
                "CONFLUA_ANDROID_KEY_PASSWORD=secret-pw",
            ]
        )
        + "\n",
        encoding="utf-8",
    )

    env = script.build_android_env(
        tmp_path,
        "prod",
        base_env={"CONFLUA_ANDROID_KEY_ALIAS": "override-alias"},
        platform="linux",
    )

    assert "CONFLUA_DATABASE__URL" not in env
    assert env["JAVA_HOME"] == "/opt/jdk-21"
    assert env["ANDROID_HOME"] == "/opt/android-sdk"
    assert env["ANDROID_SDK_ROOT"] == "/opt/android-sdk"
    assert env["CONFLUA_ANDROID_KEYSTORE_PATH"] == str(ks.resolve())
    assert env["CONFLUA_ANDROID_KEY_ALIAS"] == "override-alias"
    assert env["CONFLUA_ANDROID_KEYSTORE_PASSWORD"] == "secret-pw"
    assert script.gradle_command("assembleRelease", gradle_flags="", env=env, platform="linux") == [
        "./gradlew",
        "assembleRelease",
        "-Dhttps.proxyHost=127.0.0.1",
        "-Dhttps.proxyPort=7890",
    ]


def test_build_android_env_normalizes_windows_paths_and_resolves_adb(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    script = _load_android_run(monkeypatch)
    sdk_dir = tmp_path / "sdk"
    adb_file = sdk_dir / "platform-tools" / "adb.exe"
    adb_file.parent.mkdir(parents=True)
    adb_file.write_bytes(b"")
    (tmp_path / ".env.dev").write_text(
        f"ANDROID_JAVA_HOME={tmp_path.as_posix()}/jdk-21\nANDROID_HOME={sdk_dir.as_posix()}\n",
        encoding="utf-8",
    )

    env = script.build_android_env(tmp_path, "dev", base_env={}, platform="win32")

    assert env["JAVA_HOME"].endswith("\\jdk-21")
    assert env["ANDROID_HOME"] == env["ANDROID_SDK_ROOT"]
    assert env["ANDROID_HOME"].endswith("\\sdk")
    assert script.resolve_adb_executable({"ANDROID_HOME": str(sdk_dir)}, platform="win32") == str(
        adb_file
    )
    assert script.gradle_command("assembleDebug", gradle_flags="", env=env, platform="win32") == [
        "cmd.exe",
        "/c",
        "gradlew.bat",
        "assembleDebug",
    ]


def test_build_android_env_dev_uses_explicit_debug_keystore_and_fails_fast_when_broken(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    script = _load_android_run(monkeypatch)
    (tmp_path / "data").mkdir()
    repo_debug_ks = tmp_path / "data" / "conflua-debug.jks"
    repo_debug_ks.write_bytes(b"repo-debug")
    (tmp_path / ".env.dev").write_text(
        "\n".join(
            [
                "CONFLUA_ANDROID_KEYSTORE_PATH=data/conflua-debug.jks",
                "CONFLUA_ANDROID_KEYSTORE_PASSWORD=debug-pw",
                "CONFLUA_ANDROID_KEY_ALIAS=conflua-debug",
                "CONFLUA_ANDROID_KEY_PASSWORD=debug-pw",
            ]
        )
        + "\n",
        encoding="utf-8",
    )

    env = script.build_android_env(tmp_path, "dev", base_env={}, platform="linux")

    assert env["CONFLUA_ANDROID_DEBUG_KEYSTORE_PATH"] == str(repo_debug_ks.resolve())
    assert env["CONFLUA_ANDROID_DEBUG_KEYSTORE_PASSWORD"] == "debug-pw"
    assert env["CONFLUA_ANDROID_DEBUG_KEY_ALIAS"] == "conflua-debug"
    assert env["CONFLUA_ANDROID_DEBUG_KEY_PASSWORD"] == "debug-pw"
    assert "CONFLUA_ANDROID_KEYSTORE_PATH" not in env

    # Missing configured debug keystore fails fast (never falls back to ~/.conflua/data).
    repo_debug_ks.unlink()
    with pytest.raises(FileNotFoundError, match="Debug keystore not found"):
        script.build_android_env(tmp_path, "dev", base_env={}, platform="linux")

    # Partial debug keystore configuration fails fast.
    (tmp_path / ".env.dev").write_text(
        "CONFLUA_ANDROID_DEBUG_KEYSTORE_PATH=data/conflua-debug.jks\n",
        encoding="utf-8",
    )
    with pytest.raises(ValueError, match="Incomplete Android debug keystore configuration"):
        script.build_android_env(tmp_path, "dev", base_env={}, platform="linux")


def test_build_android_env_dev_falls_back_to_agp_default_only_when_unconfigured(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    script = _load_android_run(monkeypatch)
    # Even if data/conflua-debug.jks exists, it is NOT picked up implicitly without config.
    (tmp_path / "data").mkdir()
    (tmp_path / "data" / "conflua-debug.jks").write_bytes(b"unused-without-config")

    env_default = script.build_android_env(tmp_path, "dev", base_env={}, platform="linux")
    assert "CONFLUA_ANDROID_DEBUG_KEYSTORE_PATH" not in env_default
    assert "CONFLUA_ANDROID_KEYSTORE_PATH" not in env_default


def test_build_android_env_prod_requires_explicit_path_and_never_leaks_release_to_debug(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    script = _load_android_run(monkeypatch)
    (tmp_path / "data").mkdir()
    release_ks = tmp_path / "data" / "conflua-release.jks"
    release_ks.write_bytes(b"release")

    # Unconfigured release falls back to unsigned locally unless CONFLUA_ANDROID_REQUIRE_SIGNED=1.
    env_unsigned = script.build_android_env(tmp_path, "prod", base_env={}, platform="linux")
    assert "CONFLUA_ANDROID_KEYSTORE_PATH" not in env_unsigned
    with pytest.raises(RuntimeError, match="CONFLUA_ANDROID_REQUIRE_SIGNED"):
        script.build_android_env(
            tmp_path,
            "prod",
            base_env={"CONFLUA_ANDROID_REQUIRE_SIGNED": "1"},
            platform="linux",
        )

    # Partial release config (passwords without explicit path) fails fast instead of scanning data/.
    (tmp_path / ".env.prod").write_text(
        "\n".join(
            [
                "CONFLUA_ANDROID_KEYSTORE_PASSWORD=rel-pw",
                "CONFLUA_ANDROID_KEY_ALIAS=conflua-release",
                "CONFLUA_ANDROID_KEY_PASSWORD=rel-pw",
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    with pytest.raises(ValueError, match="CONFLUA_ANDROID_KEYSTORE_PATH"):
        script.build_android_env(tmp_path, "prod", base_env={}, platform="linux")

    # Invalid CONFLUA_ANDROID_REQUIRE_SIGNED fails fast regardless of variant or keystore state.
    with pytest.raises(ValueError, match="CONFLUA_ANDROID_REQUIRE_SIGNED"):
        script.build_android_env(
            tmp_path,
            "dev",
            base_env={"CONFLUA_ANDROID_REQUIRE_SIGNED": "maybe"},
            platform="linux",
        )

    # keystore.properties containing only debug properties does NOT satisfy REQUIRE_SIGNED=1.
    (tmp_path / ".env.prod").unlink()
    props_file = tmp_path / "mobile" / "android" / "keystore.properties"
    props_file.parent.mkdir(parents=True)
    props_file.write_text("debugStoreFile=../../../data/conflua-debug.jks\n", encoding="utf-8")
    with pytest.raises(RuntimeError, match="CONFLUA_ANDROID_REQUIRE_SIGNED"):
        script.build_android_env(
            tmp_path,
            "prod",
            base_env={"CONFLUA_ANDROID_REQUIRE_SIGNED": "1"},
            platform="linux",
        )
    props_file.unlink()

    # Complete explicit release config resolves cleanly and never leaks into debug builds.
    (tmp_path / ".env.prod").write_text(
        "\n".join(
            [
                "CONFLUA_ANDROID_KEYSTORE_PATH=data/conflua-release.jks",
                "CONFLUA_ANDROID_KEYSTORE_PASSWORD=rel-pw",
                "CONFLUA_ANDROID_KEY_ALIAS=conflua-release",
                "CONFLUA_ANDROID_KEY_PASSWORD=rel-pw",
            ]
        )
        + "\n",
        encoding="utf-8",
    )

    assert script.default_variant_for_profile("dev") == "debug"
    assert script.default_variant_for_profile("prod") == "release"

    env_release = script.build_android_env(tmp_path, "prod", base_env={}, platform="linux")
    assert env_release["CONFLUA_ANDROID_KEYSTORE_PATH"] == str(release_ks.resolve())
    assert "CONFLUA_ANDROID_DEBUG_KEYSTORE_PATH" not in env_release

    env_debug_on_prod = script.build_android_env(
        tmp_path, "prod", variant="debug", base_env={}, platform="linux"
    )
    assert "CONFLUA_ANDROID_DEBUG_KEYSTORE_PATH" not in env_debug_on_prod
    assert "CONFLUA_ANDROID_KEYSTORE_PATH" not in env_debug_on_prod


def test_main_prod_build_fails_fast_when_configured_release_keystore_missing(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    script = _load_android_run(monkeypatch)
    (tmp_path / ".env.prod").write_text(
        "\n".join(
            [
                "CONFLUA_ANDROID_KEYSTORE_PATH=data/conflua-release.jks",
                "CONFLUA_ANDROID_KEYSTORE_PASSWORD=rel-pw",
                "CONFLUA_ANDROID_KEY_ALIAS=conflua-release",
                "CONFLUA_ANDROID_KEY_PASSWORD=rel-pw",
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    monkeypatch.delenv("CONFLUA_ANDROID_KEYSTORE_PATH", raising=False)
    monkeypatch.delenv("CONFLUA_ANDROID_KEYSTORE_PASSWORD", raising=False)
    monkeypatch.delenv("CONFLUA_ANDROID_KEY_ALIAS", raising=False)
    monkeypatch.delenv("CONFLUA_ANDROID_KEY_PASSWORD", raising=False)

    rc = script.main(["build", "--profile", "prod"], repo_root=tmp_path)

    assert rc == 1
    assert "Release keystore not found" in capsys.readouterr().err


def test_main_prod_build_rejects_unsigned_apk_when_require_signed_enabled(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    script = _load_android_run(monkeypatch)
    (tmp_path / "data").mkdir()
    ks = tmp_path / "data" / "conflua-release.jks"
    ks.write_bytes(b"fake-ks")
    (tmp_path / ".env.prod").write_text(
        "\n".join(
            [
                "CONFLUA_ANDROID_KEYSTORE_PATH=data/conflua-release.jks",
                "CONFLUA_ANDROID_KEYSTORE_PASSWORD=rel-pw",
                "CONFLUA_ANDROID_KEY_ALIAS=conflua-release",
                "CONFLUA_ANDROID_KEY_PASSWORD=rel-pw",
                "CONFLUA_ANDROID_REQUIRE_SIGNED=1",
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    (tmp_path / "mobile" / "android").mkdir(parents=True)
    unsigned_apk = (
        tmp_path / "mobile/android/app/build/outputs/apk/release/app-release-unsigned.apk"
    )
    unsigned_apk.parent.mkdir(parents=True)
    unsigned_apk.write_bytes(b"unsigned")

    class _FakeResult:
        returncode = 0

    monkeypatch.setattr(script.subprocess, "run", lambda *a, **kw: _FakeResult())
    for key in (
        "CONFLUA_ANDROID_KEYSTORE_PATH",
        "CONFLUA_ANDROID_KEYSTORE_PASSWORD",
        "CONFLUA_ANDROID_KEY_ALIAS",
        "CONFLUA_ANDROID_KEY_PASSWORD",
        "CONFLUA_ANDROID_REQUIRE_SIGNED",
    ):
        monkeypatch.delenv(key, raising=False)

    rc = script.main(["build", "--profile", "prod"], repo_root=tmp_path)

    assert rc == 1
    assert "CONFLUA_ANDROID_REQUIRE_SIGNED" in capsys.readouterr().err
