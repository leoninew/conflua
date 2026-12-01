from dataclasses import dataclass
from pathlib import Path
from tempfile import TemporaryFile

from conflua.bootstrap.config import load_settings
from conflua.bootstrap.settings import Settings
from conflua.resources import resource_root as resource_root


def user_data_root() -> Path:
    return (Path.home() / ".conflua").resolve()


def resolve_path(path: Path, *, root: Path) -> Path:
    expanded = path.expanduser()
    return (expanded if expanded.is_absolute() else root / expanded).resolve()


@dataclass(frozen=True)
class LocalStoragePaths:
    directory: Path
    rooms: Path
    worktrees: Path
    locks: Path
    dispatch_target: Path

    @classmethod
    def resolve(cls, *, sqlite_path: Path | None, directory: Path | None) -> "LocalStoragePaths":
        if sqlite_path is not None:
            sqlite_path = sqlite_path.expanduser().resolve()
        if directory is None:
            directory = sqlite_path.parent if sqlite_path is not None else Path("data")
        root = directory.expanduser().resolve()
        return cls(
            root,
            root / "rooms",
            root / "worktrees",
            root / "locks",
            root / (sqlite_path.name if sqlite_path is not None else "conflua"),
        )

    def prepare(self) -> None:
        for path in (self.directory, self.rooms, self.worktrees, self.locks):
            try:
                path.mkdir(parents=True, exist_ok=True)
                with TemporaryFile(dir=path):
                    pass
            except OSError as exc:
                raise RuntimeError(f"Local data directory is not writable: {path}") from exc


def load_app_settings(*, user_root: Path | None = None, resources: Path | None = None) -> Settings:
    active_user_root = (user_root or user_data_root()).resolve()
    active_resources = (resources or resource_root()).resolve()
    settings = load_settings(
        active_user_root,
        default_config=active_resources / "config" / "conflua.yaml",
        profile="app",
        override_file=active_user_root / ".env",
    )
    return settings.model_copy(
        update={
            "static": settings.static.model_copy(
                update={"directory": resolve_path(settings.static.directory, root=active_resources)}
            ),
            "database": settings.database.model_copy(
                update={"path": resolve_path(settings.database.path, root=active_user_root)}
            ),
            "data": settings.data.model_copy(
                update={
                    "directory": resolve_path(settings.data.directory, root=active_user_root)
                    if settings.data.directory is not None
                    else None
                }
            ),
        }
    )
