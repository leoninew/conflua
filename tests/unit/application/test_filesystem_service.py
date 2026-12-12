import os
import stat
from collections.abc import Sequence
from pathlib import Path, PureWindowsPath
from types import SimpleNamespace

import pytest

from conflua.application.dto.filesystem import DirectoryRoot
from conflua.application.errors.filesystem import DirectoryAccessError
from conflua.application.filesystem.service import DirectoryBrowseService
from conflua.domain.rooms.errors import RoomInputError
from conflua.domain.rooms.rules import normalize_workspace_path


class _FakeScanContext:
    def __init__(self, items: Sequence[object]) -> None:
        self._items = items

    def __enter__(self) -> Sequence[object]:
        return self._items

    def __exit__(self, exc_type: object, exc: object, tb: object) -> None:
        return None


class _FakeDirEntry:
    def __init__(
        self,
        name: str,
        *,
        is_dir: bool | OSError = True,
        file_attributes: int = 0,
    ) -> None:
        self.name = name
        self._is_dir = is_dir
        self._file_attributes = file_attributes

    def is_dir(self, *, follow_symlinks: bool = True) -> bool:
        if isinstance(self._is_dir, OSError):
            raise self._is_dir
        return self._is_dir

    def stat(self, *, follow_symlinks: bool = False) -> SimpleNamespace:
        return SimpleNamespace(st_file_attributes=self._file_attributes)


def test_browse_lists_sorted_subdirectories_only_and_filters_hidden(tmp_path: Path) -> None:
    (tmp_path / "zebra").mkdir()
    (tmp_path / "Alpha").mkdir()
    (tmp_path / "beta").mkdir()
    (tmp_path / ".hidden-dir").mkdir()
    (tmp_path / "notes.txt").write_text("hello", encoding="utf-8")

    service = DirectoryBrowseService(
        home_provider=lambda: tmp_path,
        drives_provider=lambda: ["C:\\", "D:\\"],
        is_windows=True,
    )
    listing = service.browse(str(tmp_path))

    normalized_tmp = normalize_workspace_path(str(tmp_path))
    assert listing.current_path == normalized_tmp
    assert listing.raw_current_path == str(PureWindowsPath(normalized_tmp))
    assert listing.parent_path == normalize_workspace_path(str(tmp_path.parent))
    assert listing.home_path == normalized_tmp
    assert listing.fallback_from is None
    assert listing.truncated is False
    assert listing.roots == [
        DirectoryRoot(name="C:", path="C:/"),
        DirectoryRoot(name="D:", path="D:/"),
    ]
    assert [entry.name for entry in listing.entries] == ["Alpha", "beta", "zebra"]
    assert all(entry.hidden is False for entry in listing.entries)
    assert listing.entries[0].path == f"{normalized_tmp}/Alpha"

    with_hidden = service.browse(str(tmp_path), include_hidden=True)
    assert [entry.name for entry in with_hidden.entries] == [
        ".hidden-dir",
        "Alpha",
        "beta",
        "zebra",
    ]
    assert with_hidden.entries[0].hidden is True
    assert with_hidden.entries[1].hidden is False


def test_browse_filters_windows_hidden_attributes_and_skips_broken_entries(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    hidden_attr = getattr(stat, "FILE_ATTRIBUTE_HIDDEN", 0x2)
    system_attr = getattr(stat, "FILE_ATTRIBUTE_SYSTEM", 0x4)
    fake_entries = [
        _FakeDirEntry("Normal"),
        _FakeDirEntry("HiddenWin", file_attributes=hidden_attr),
        _FakeDirEntry("SystemWin", file_attributes=system_attr),
        _FakeDirEntry(".dotdir"),
        _FakeDirEntry("BrokenLink", is_dir=OSError("broken symlink")),
        _FakeDirEntry("plain.txt", is_dir=False),
    ]
    monkeypatch.setattr(
        "conflua.application.filesystem.service.os.scandir",
        lambda _target: _FakeScanContext(fake_entries),
    )

    service = DirectoryBrowseService(
        home_provider=lambda: tmp_path,
        drives_provider=lambda: [],
        is_windows=True,
    )

    visible_only = service.browse(str(tmp_path))
    assert [entry.name for entry in visible_only.entries] == ["Normal"]

    all_entries = service.browse(str(tmp_path), include_hidden=True)
    assert [(entry.name, entry.hidden) for entry in all_entries.entries] == [
        (".dotdir", True),
        ("HiddenWin", True),
        ("Normal", False),
        ("SystemWin", True),
    ]


def test_browse_truncates_at_limit(tmp_path: Path) -> None:
    for name in ("dir-c", "dir-a", "dir-b"):
        (tmp_path / name).mkdir()

    service = DirectoryBrowseService(home_provider=lambda: tmp_path, is_windows=False)

    truncated = service.browse(str(tmp_path), limit=2)
    assert truncated.raw_current_path == truncated.current_path
    assert [entry.name for entry in truncated.entries] == ["dir-a", "dir-b"]
    assert truncated.truncated is True
    assert truncated.roots == [DirectoryRoot(name="/", path="/")]

    exact = service.browse(str(tmp_path), limit=3)
    assert [entry.name for entry in exact.entries] == ["dir-a", "dir-b", "dir-c"]
    assert exact.truncated is False


def test_browse_falls_back_for_missing_file_blank_and_relative_paths(tmp_path: Path) -> None:
    home = tmp_path / "home"
    home.mkdir()
    existing = tmp_path / "existing"
    existing.mkdir()
    regular_file = existing / "file.txt"
    regular_file.write_text("data", encoding="utf-8")

    service = DirectoryBrowseService(home_provider=lambda: home, is_windows=False)

    blank = service.browse("   ")
    assert blank.current_path == normalize_workspace_path(str(home))
    assert blank.fallback_from is None

    missing = service.browse(str(existing / "missing" / "nested"))
    assert missing.current_path == normalize_workspace_path(str(existing))
    assert missing.fallback_from == normalize_workspace_path(str(existing / "missing" / "nested"))

    missing_win = DirectoryBrowseService(home_provider=lambda: home, is_windows=True).browse(
        str(existing / "missing" / "nested")
    )
    assert missing_win.current_path == normalize_workspace_path(str(existing))
    assert missing_win.raw_current_path == str(PureWindowsPath(missing_win.current_path))
    assert missing_win.fallback_from == str(
        PureWindowsPath(normalize_workspace_path(str(existing / "missing" / "nested")))
    )

    from_file = service.browse(str(regular_file))
    assert from_file.current_path == normalize_workspace_path(str(existing))
    assert from_file.fallback_from == normalize_workspace_path(str(regular_file))

    relative = service.browse("relative/sub")
    assert relative.current_path == normalize_workspace_path(str(home))
    assert relative.fallback_from == "relative/sub"

    quoted = service.browse(f'"{existing}"')
    assert quoted.current_path == normalize_workspace_path(str(existing))
    assert quoted.fallback_from is None

    tilde_home = service.browse("~")
    assert tilde_home.current_path == normalize_workspace_path(str(home))
    assert tilde_home.fallback_from is None

    sub_in_home = home / "workspace"
    sub_in_home.mkdir()
    tilde_sub = service.browse("~/workspace")
    assert tilde_sub.current_path == normalize_workspace_path(str(sub_in_home))
    assert tilde_sub.fallback_from is None


def test_browse_rejects_unc_nul_permission_denied_and_unreadable_errors(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    service = DirectoryBrowseService(home_provider=lambda: tmp_path, is_windows=True)

    for unc in (r"\\server\share", "//server/share"):
        with pytest.raises(DirectoryAccessError) as exc_info:
            service.browse(unc)
        assert exc_info.value.code == "directory_path_unsupported"
        assert exc_info.value.status_code == 422

    with pytest.raises(RoomInputError) as nul_exc:
        service.browse(f"{tmp_path}\x00bad")
    assert nul_exc.value.code == "validation_error"

    def raise_permission(_target: object) -> object:
        raise PermissionError("access denied")

    monkeypatch.setattr("conflua.application.filesystem.service.os.scandir", raise_permission)
    with pytest.raises(DirectoryAccessError) as perm_exc:
        service.browse(str(tmp_path))
    assert perm_exc.value.code == "directory_permission_denied"
    assert perm_exc.value.status_code == 403

    def raise_unreadable(_target: object) -> object:
        raise OSError("disk read failed")

    monkeypatch.setattr("conflua.application.filesystem.service.os.scandir", raise_unreadable)
    with pytest.raises(DirectoryAccessError) as os_exc:
        service.browse(str(tmp_path))
    assert os_exc.value.code == "directory_unreadable"
    assert os_exc.value.status_code == 422


def test_browse_returns_null_parent_path_at_filesystem_root(tmp_path: Path) -> None:
    root_path = Path(tmp_path.anchor)
    service = DirectoryBrowseService(
        home_provider=lambda: tmp_path,
        drives_provider=lambda: [str(root_path)] if os.name == "nt" else [],
    )
    listing = service.browse(str(root_path), limit=5)
    assert listing.current_path == normalize_workspace_path(str(root_path))
    expected_raw_root = (
        str(PureWindowsPath(listing.current_path)) if os.name == "nt" else listing.current_path
    )
    assert listing.raw_current_path == expected_raw_root
    assert listing.parent_path is None
