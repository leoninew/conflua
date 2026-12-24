from hashlib import sha256
from pathlib import Path
from shutil import copyfile
from types import SimpleNamespace

import pytest
from pytest import MonkeyPatch

from conflua.bootstrap import paths
from conflua.bootstrap.config import load_settings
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
        "CONFLUA_DATABASE__URL=sqlite+pysqlite:///./store/custom.sqlite3\n"
        "CONFLUA_STATIC__DIRECTORY=./web-assets\n",
        encoding="utf-8",
    )
    monkeypatch.delenv("CONFLUA_PROFILE", raising=False)
    monkeypatch.setenv("CONFLUA_SERVER__HOST", "localhost")
    monkeypatch.delenv("CONFLUA_DATABASE__URL", raising=False)
    monkeypatch.delenv("CONFLUA_DATA__DIRECTORY", raising=False)
    monkeypatch.setenv("CONFLUA_URL", "http://configured-conflua")
    monkeypatch.setenv("CONFLUA_HTTP_TIMEOUT", "3.5")
    monkeypatch.setenv("CONFLUA_SESSION_ID", "session-from-cli")
    monkeypatch.setenv("CONFLUA_CHANNEL_ID", "channel-from-cli")
    settings = paths.load_app_settings(user_root=user_root, resources=resources)

    assert settings.profile == "app"
    assert settings.server.host == "localhost"
    assert settings.server.port == 19080
    resolved_db_url = settings.database.sqlalchemy_url()
    assert resolved_db_url.drivername == "sqlite+pysqlite"
    assert resolved_db_url.database == (user_root / "store/custom.sqlite3").resolve().as_posix()
    assert settings.data.directory == (user_root / "data").resolve()
    assert settings.static.directory == (resources / "web-assets").resolve()


def test_app_settings_follow_profile_in_debug_and_use_user_env_when_frozen(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    resources = tmp_path / "repo"
    config = resources / "config" / "conflua.yaml"
    config.parent.mkdir(parents=True)
    copyfile(APP_CONFIG, config)
    (resources / ".env.debug").write_text(
        "CONFLUA_SERVER__PORT=19181\n"
        "CONFLUA_DATA__DIRECTORY=./debug-data\n"
        "CONFLUA_REMOTE_ACCESS__VISIBLE=true\n",
        encoding="utf-8",
    )
    user_root = tmp_path / "user"
    user_root.mkdir()
    (user_root / ".env").write_text(
        "CONFLUA_SERVER__PORT=19282\nCONFLUA_DATABASE__AUTO_MIGRATE=false\n",
        encoding="utf-8",
    )
    monkeypatch.setenv("CONFLUA_PROFILE", "debug")
    monkeypatch.delenv("CONFLUA_DATABASE__URL", raising=False)
    monkeypatch.delenv("CONFLUA_DATABASE__AUTO_MIGRATE", raising=False)
    monkeypatch.delenv("CONFLUA_DATA__DIRECTORY", raising=False)
    monkeypatch.delenv("CONFLUA_REMOTE_ACCESS__VISIBLE", raising=False)

    debug_settings = paths.load_app_settings(user_root=user_root, resources=resources)
    assert debug_settings.profile == "debug"
    assert debug_settings.server.port == 19181
    assert debug_settings.database.auto_migrate is True
    assert debug_settings.remote_access.visible is True
    assert debug_settings.data.directory == (resources / "debug-data").resolve()

    monkeypatch.setattr("conflua.bootstrap.paths.sys", SimpleNamespace(frozen=True))
    frozen_settings = paths.load_app_settings(user_root=user_root, resources=resources)
    assert frozen_settings.profile == "app"
    assert frozen_settings.server.port == 19282
    assert frozen_settings.database.auto_migrate is False
    assert frozen_settings.remote_access.visible is False
    assert frozen_settings.data.directory == (user_root / "data").resolve()


def test_app_settings_keep_non_sqlite_database_url(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    resources = tmp_path / "resources"
    config = resources / "config" / "conflua.yaml"
    config.parent.mkdir(parents=True)
    copyfile(APP_CONFIG, config)
    pg_url = "postgresql+psycopg://role:secret@localhost:5432/conflua"
    monkeypatch.setenv("CONFLUA_DATABASE__URL", pg_url)

    settings = paths.load_app_settings(user_root=tmp_path / "user", resources=resources)

    assert settings.database.url.get_secret_value() == pg_url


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
def test_storage_layout_ignores_database_name_for_lock_files(
    tmp_path: Path, database_name: str
) -> None:
    layout = paths.LocalStoragePaths.resolve(tmp_path)
    layout.prepare()
    assert layout.rooms == tmp_path / "rooms"
    assert layout.worktrees == tmp_path / "worktrees"
    dispatch = SubmitterLock(layout.dispatch_target)
    assert dispatch.path == tmp_path / "conflua.dispatch.lock"
    assert not (tmp_path / f"{database_name}.dispatch.lock").exists()
    guard = FileOperationGuard(directory=layout.locks)
    digest = sha256(b"identifier").hexdigest()
    with guard.room("identifier"), guard.session("identifier"):
        assert (tmp_path / "locks" / f"{digest}.dispatch.lock").is_file()
        assert (tmp_path / "locks" / f"session-{digest}.dispatch.lock").is_file()


def test_storage_layout_resolves_relative_directory_and_rejects_unwritable(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.chdir(tmp_path)
    layout = paths.LocalStoragePaths.resolve(Path("custom"))
    assert layout.directory == tmp_path / "custom"
    assert SubmitterLock(layout.dispatch_target).path == layout.directory / "conflua.dispatch.lock"
    layout.prepare()
    assert layout.rooms == tmp_path / "custom" / "rooms"
    layout.rooms.rmdir()
    layout.rooms.touch()
    with pytest.raises(RuntimeError, match="not writable"):
        layout.prepare()


def test_app_settings_resolves_images_local_directory_and_preserves_none(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    resources = tmp_path / "resources"
    config = resources / "config" / "conflua.yaml"
    config.parent.mkdir(parents=True)
    copyfile(APP_CONFIG, config)
    user_root = tmp_path / "user"
    user_root.mkdir()
    monkeypatch.delenv("CONFLUA_PROFILE", raising=False)
    monkeypatch.delenv("CONFLUA_IMAGES__LOCAL__DIRECTORY", raising=False)

    default_settings = paths.load_app_settings(user_root=user_root, resources=resources)
    assert default_settings.images.backend == "local"
    assert default_settings.images.local.directory is None

    (user_root / ".env").write_text(
        "CONFLUA_IMAGES__LOCAL__DIRECTORY=./uploads/images\n",
        encoding="utf-8",
    )
    load_settings.cache_clear()
    app_settings = paths.load_app_settings(user_root=user_root, resources=resources)
    assert app_settings.images.local.directory == (user_root / "uploads/images").resolve()

    (resources / ".env.debug").write_text(
        "CONFLUA_IMAGES__LOCAL__DIRECTORY=./debug-images\n",
        encoding="utf-8",
    )
    monkeypatch.setenv("CONFLUA_PROFILE", "debug")
    load_settings.cache_clear()
    debug_settings = paths.load_app_settings(user_root=user_root, resources=resources)
    assert debug_settings.images.local.directory == (resources / "debug-images").resolve()

    monkeypatch.setenv("CONFLUA_IMAGES__LOCAL__DIRECTORY", "   ")
    load_settings.cache_clear()
    blank_settings = paths.load_app_settings(user_root=user_root, resources=resources)
    assert blank_settings.images.local.directory is None

    abs_dir = (tmp_path / "abs-images").resolve()
    monkeypatch.setenv("CONFLUA_IMAGES__LOCAL__DIRECTORY", str(abs_dir))
    load_settings.cache_clear()
    abs_settings = paths.load_app_settings(user_root=user_root, resources=resources)
    assert abs_settings.images.local.directory == abs_dir
