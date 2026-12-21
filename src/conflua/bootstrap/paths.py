import os
import sys
from dataclasses import dataclass
from pathlib import Path
from tempfile import TemporaryFile

from pydantic import SecretStr

from conflua.bootstrap.config import load_settings
from conflua.bootstrap.settings import DatabaseSettings, Settings
from conflua.resources import resource_root as resource_root


def user_data_root() -> Path:
    return (Path.home() / ".conflua").resolve()


def resolve_path(path: Path, *, root: Path) -> Path:
    expanded = path.expanduser()
    return (expanded if expanded.is_absolute() else root / expanded).resolve()


def ensure_writable_directory(path: Path, *, label: str = "Local data directory") -> None:
    try:
        path.mkdir(parents=True, exist_ok=True)
        with TemporaryFile(dir=path):
            pass
    except OSError as exc:
        raise RuntimeError(f"{label} is not writable: {path}") from exc


@dataclass(frozen=True)
class LocalStoragePaths:
    directory: Path
    rooms: Path
    worktrees: Path
    locks: Path
    dispatch_target: Path

    @classmethod
    def resolve(cls, directory: Path) -> "LocalStoragePaths":
        root = directory.expanduser().resolve()
        return cls(
            root,
            root / "rooms",
            root / "worktrees",
            root / "locks",
            root / "conflua",
        )

    def prepare(self) -> None:
        for path in (self.directory, self.rooms, self.worktrees, self.locks):
            ensure_writable_directory(path)


def _resolve_database_url(database: DatabaseSettings, *, root: Path) -> DatabaseSettings:
    url = database.sqlalchemy_url()
    if url.get_backend_name() != "sqlite" or not url.database or url.database == ":memory:":
        return database
    resolved_path = resolve_path(Path(url.database), root=root)
    resolved_url = url.set(database=resolved_path.as_posix())
    return database.model_copy(
        update={"url": SecretStr(resolved_url.render_as_string(hide_password=False))}
    )


def load_app_settings(*, user_root: Path | None = None, resources: Path | None = None) -> Settings:
    active_user_root = (user_root or user_data_root()).resolve()
    active_resources = (resources or resource_root()).resolve()
    env_profile = (
        "" if getattr(sys, "frozen", False) else os.environ.get("CONFLUA_PROFILE", "").strip()
    )
    if env_profile:
        settings = load_settings(
            active_resources,
            default_config=active_resources / "config" / "conflua.yaml",
            profile=env_profile,
        )
        path_root = active_resources
    else:
        settings = load_settings(
            active_user_root,
            default_config=active_resources / "config" / "conflua.yaml",
            profile="app",
            override_file=active_user_root / ".env",
        )
        path_root = active_user_root
    images_local_directory = (
        resolve_path(settings.images.local.directory, root=path_root)
        if settings.images.local.directory is not None
        else None
    )
    return settings.model_copy(
        update={
            "static": settings.static.model_copy(
                update={"directory": resolve_path(settings.static.directory, root=active_resources)}
            ),
            "database": _resolve_database_url(settings.database, root=path_root),
            "data": settings.data.model_copy(
                update={"directory": resolve_path(settings.data.directory, root=path_root)}
            ),
            "images": settings.images.model_copy(
                update={
                    "local": settings.images.local.model_copy(
                        update={"directory": images_local_directory}
                    )
                }
            ),
        }
    )
