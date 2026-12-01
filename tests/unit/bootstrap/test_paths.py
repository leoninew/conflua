from hashlib import sha256
from pathlib import Path
from shutil import copyfile
from types import SimpleNamespace

import pytest
from pytest import MonkeyPatch

from conflua.bootstrap import paths
from conflua.infrastructure.dispatch.lock import SubmitterLock
from conflua.infrastructure.persistence.guards import FileOperationGuard

APP_CONFIG = Path(__file__).parents[3] / "config" / "conflua.yaml"


def test_app_settings_use_user_override_and_separate_path_roots(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    resources = tmp_path / "resources"
    config = resources / "config" / "conflua.yaml"
    config.parent.mkdir(parents=True)
    copyfile(APP_CONFIG, config)
    user_root = tmp_path / "user data"
    user_root.mkdir()
    (user_root / ".env").write_text(
        "CONFLUA_SERVER__PORT=19080\n"
        "CONFLUA_DATABASE__PATH=./store/custom.sqlite3\n"
        "CONFLUA_STATIC__DIRECTORY=./web-assets\n",
        encoding="utf-8",
    )
    monkeypatch.setenv("CONFLUA_PROFILE", "dev")
    monkeypatch.setenv("CONFLUA_SERVER__HOST", "localhost")
    monkeypatch.delenv("CONFLUA_DATABASE__PATH", raising=False)
    monkeypatch.setenv("CONFLUA_URL", "http://configured-conflua")
    monkeypatch.setenv("CONFLUA_HTTP_TIMEOUT", "3.5")
    monkeypatch.setenv("CONFLUA_SESSION_ID", "session-from-cli")
    monkeypatch.setenv("CONFLUA_CHANNEL_ID", "channel-from-cli")
    settings = paths.load_app_settings(user_root=user_root, resources=resources)

    assert settings.profile == "app"
    assert settings.server.host == "localhost"
    assert settings.server.port == 19080
    assert settings.database.path == (user_root / "store/custom.sqlite3").resolve()
    assert settings.static.directory == (resources / "web-assets").resolve()


def test_app_settings_reject_unknown_service_environment_variables(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    resources = tmp_path / "resources"
    config = resources / "config" / "conflua.yaml"
    config.parent.mkdir(parents=True)
    copyfile(APP_CONFIG, config)
    monkeypatch.setenv("CONFLUA_SERVER__PORRT", "9081")

    with pytest.raises(ValueError, match="Extra inputs are not permitted"):
        paths.load_app_settings(user_root=tmp_path / "user", resources=resources)


def test_frozen_resources_are_resolved_from_extraction_root(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.setattr(
        "conflua.resources.sys",
        SimpleNamespace(frozen=True, _MEIPASS=str(tmp_path)),
    )

    assert paths.resource_root() == (tmp_path / "resources").resolve()


@pytest.mark.parametrize("database_name", ["conflua.db", "custom.sqlite3"])
def test_sqlite_layout_keeps_existing_resources_and_lock_names(
    tmp_path: Path, database_name: str
) -> None:
    layout = paths.LocalStoragePaths.resolve(sqlite_path=tmp_path / database_name, directory=None)
    layout.prepare()
    assert layout.rooms == tmp_path / "rooms"
    assert layout.worktrees == tmp_path / "worktrees"
    dispatch = SubmitterLock(layout.dispatch_target)
    assert dispatch.path == tmp_path / f"{database_name}.dispatch.lock"
    guard = FileOperationGuard(directory=layout.locks)
    digest = sha256(b"identifier").hexdigest()
    with guard.room("identifier"), guard.session("identifier"):
        assert (tmp_path / "locks" / f"{digest}.dispatch.lock").is_file()
        assert (tmp_path / "locks" / f"session-{digest}.dispatch.lock").is_file()


def test_remote_storage_defaults_override_and_unwritable_directory(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.chdir(tmp_path)
    default = paths.LocalStoragePaths.resolve(sqlite_path=None, directory=None)
    assert default.directory == tmp_path / "data"
    lock = SubmitterLock(default.dispatch_target)
    assert lock.path == default.directory / "conflua.dispatch.lock"
    layout = paths.LocalStoragePaths.resolve(sqlite_path=None, directory=Path("custom"))
    layout.prepare()
    assert layout.rooms == tmp_path / "custom" / "rooms"
    layout.rooms.rmdir()
    layout.rooms.touch()
    with pytest.raises(RuntimeError, match="not writable"):
        layout.prepare()
