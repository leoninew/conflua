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
    assert script.resolve_adb_executable(env, platform="win32") == str(adb_file)
    assert script.gradle_command("assembleDebug", gradle_flags="", env=env, platform="win32") == [
        "cmd.exe",
        "/c",
        "gradlew.bat",
        "assembleDebug",
    ]
