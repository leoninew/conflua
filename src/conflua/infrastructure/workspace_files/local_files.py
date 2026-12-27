from __future__ import annotations

import os
import stat
import time
from collections import deque
from collections.abc import Callable, Sequence
from pathlib import Path, PurePosixPath

from conflua.application.workspace_files.dto import (
    WorkspaceFileResponse,
    WorkspaceSearchMatch,
    WorkspaceSearchResponse,
    WorkspaceTreeEntry,
    WorkspaceTreeResponse,
)
from conflua.application.workspace_files.errors import WorkspaceFilesError
from conflua.application.workspace_files.models import (
    WorkspaceEntryKind,
    WorkspaceRawImage,
    WorkspaceRoot,
)
from conflua.application.workspace_files.path_policy import (
    BINARY_SNIFF_BYTES,
    DEFAULT_SEARCH_MAX_NODES,
    detect_binary,
    detect_line_ending,
    infer_language_hint,
    is_ignored_dir_name,
    is_within_root,
    raw_image_media_type,
    resolve_sandboxed_path,
)


def _is_hidden_entry(name: str, entry_stat: os.stat_result | None, *, is_windows: bool) -> bool:
    if name.startswith("."):
        return True
    if not is_windows or entry_stat is None:
        return False
    attrs = getattr(entry_stat, "st_file_attributes", 0)
    hidden_mask = getattr(stat, "FILE_ATTRIBUTE_HIDDEN", 0x2) | getattr(
        stat, "FILE_ATTRIBUTE_SYSTEM", 0x4
    )
    return bool(attrs & hidden_mask)


def _is_windows_reparse_or_symlink(item: os.DirEntry[str]) -> bool:
    try:
        if item.is_symlink():
            return True
        if os.name == "nt":
            entry_stat = item.stat(follow_symlinks=False)
            attrs = getattr(entry_stat, "st_file_attributes", 0)
            reparse_flag = getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0x400)
            if attrs & reparse_flag:
                return True
    except OSError:
        return True
    return False


class LocalWorkspaceFileReader:
    """Read-only local filesystem adapter enforcing sandbox and bounded scan limits."""

    def __init__(
        self,
        *,
        is_windows: bool | None = None,
        max_search_nodes: int = DEFAULT_SEARCH_MAX_NODES,
        monotonic_fn: Callable[[], float] = time.monotonic,
    ) -> None:
        self._is_windows_override = is_windows
        self._max_search_nodes = max(1, max_search_nodes)
        self._monotonic = monotonic_fn

    def _is_windows(self) -> bool:
        if self._is_windows_override is not None:
            return self._is_windows_override
        return os.name == "nt"

    def list_tree(
        self,
        root: WorkspaceRoot,
        path: str,
        *,
        include_hidden: bool,
        limit: int,
    ) -> WorkspaceTreeResponse:
        root_resolved, target, current_path = resolve_sandboxed_path(
            root.path,
            path,
            allow_empty=True,
            allow_missing=False,
        )
        try:
            target_stat = target.stat()
        except PermissionError as exc:
            raise WorkspaceFilesError(
                "Directory permission denied",
                code="workspace_permission_denied",
                status_code=403,
            ) from exc
        except OSError as exc:
            raise WorkspaceFilesError(
                "Directory cannot be accessed",
                code="workspace_io_error",
                status_code=422,
            ) from exc

        if not stat.S_ISDIR(target_stat.st_mode):
            raise WorkspaceFilesError(
                "Target path is not a directory",
                code="workspace_not_a_directory",
                status_code=422,
            )

        is_windows = self._is_windows()
        entries: list[WorkspaceTreeEntry] = []
        try:
            with os.scandir(target) as iterator:
                for item in iterator:
                    if item.name.casefold() == ".git":
                        continue
                    try:
                        lstat = item.stat(follow_symlinks=False)
                        is_dir = item.is_dir(follow_symlinks=False)
                        effective_stat = lstat
                        if not is_dir and item.is_symlink():
                            try:
                                resolved_item = Path(item.path).resolve(strict=True)
                            except OSError:
                                resolved_item = None
                            if resolved_item is not None and is_within_root(
                                resolved_item, root_resolved
                            ):
                                effective_stat = resolved_item.stat()
                                is_dir = stat.S_ISDIR(effective_stat.st_mode)
                    except OSError:
                        continue

                    hidden = _is_hidden_entry(item.name, lstat, is_windows=is_windows)
                    if not include_hidden and hidden:
                        continue
                    kind: WorkspaceEntryKind = "dir" if is_dir else "file"
                    ignored = is_dir and is_ignored_dir_name(item.name)
                    entry_path = f"{current_path}/{item.name}" if current_path else item.name
                    entries.append(
                        WorkspaceTreeEntry(
                            name=item.name,
                            path=entry_path,
                            kind=kind,
                            size=0 if is_dir else int(effective_stat.st_size),
                            mtime_ms=int(effective_stat.st_mtime * 1000),
                            hidden=hidden,
                            ignored=ignored,
                        )
                    )
        except PermissionError as exc:
            raise WorkspaceFilesError(
                "Directory permission denied",
                code="workspace_permission_denied",
                status_code=403,
            ) from exc
        except OSError as exc:
            raise WorkspaceFilesError(
                "Directory cannot be read",
                code="workspace_io_error",
                status_code=422,
            ) from exc

        entries.sort(
            key=lambda item: (0 if item.kind == "dir" else 1, item.name.casefold(), item.name)
        )
        truncated = len(entries) > limit
        return WorkspaceTreeResponse(
            root_id=root.root_id,
            root_path=root.path,
            current_path=current_path,
            entries=entries[:limit],
            truncated=truncated,
        )

    def search_paths(
        self,
        roots: Sequence[WorkspaceRoot],
        query: str,
        *,
        limit: int,
        timeout_seconds: float,
    ) -> WorkspaceSearchResponse:
        needle = query.strip().casefold()
        deadline = self._monotonic() + max(0.05, timeout_seconds)
        visited_nodes = 0
        truncated = False
        scored: list[tuple[tuple[int, int, str, str], WorkspaceSearchMatch]] = []

        for root in roots:
            if truncated:
                break
            root_dir = Path(root.path)
            try:
                if not root_dir.exists() or not root_dir.is_dir():
                    continue
                root_resolved = root_dir.resolve(strict=True)
            except OSError:
                continue

            queue: deque[tuple[Path, str]] = deque([(root_resolved, "")])
            while queue:
                if self._monotonic() >= deadline or visited_nodes >= self._max_search_nodes:
                    truncated = True
                    break

                current_dir, rel_dir = queue.popleft()
                try:
                    with os.scandir(current_dir) as iterator:
                        children = list(iterator)
                except OSError:
                    continue

                children.sort(key=lambda item: (item.name.casefold(), item.name))
                for item in children:
                    visited_nodes += 1
                    if visited_nodes > self._max_search_nodes or self._monotonic() >= deadline:
                        truncated = True
                        break

                    if item.name.casefold() == ".git":
                        continue

                    if _is_windows_reparse_or_symlink(item):
                        continue

                    try:
                        is_dir = item.is_dir(follow_symlinks=False)
                    except OSError:
                        continue

                    rel_path = f"{rel_dir}/{item.name}" if rel_dir else item.name
                    if is_dir:
                        if is_ignored_dir_name(item.name):
                            continue
                        queue.append((Path(item.path), rel_path))
                        continue

                    rel_folded = rel_path.casefold()
                    name_folded = item.name.casefold()
                    if needle and needle not in rel_folded:
                        continue

                    if not needle or name_folded == needle:
                        rank = 0
                    elif name_folded.startswith(needle):
                        rank = 1
                    elif needle in name_folded:
                        rank = 2
                    else:
                        rank = 3

                    parent = PurePosixPath(rel_path).parent.as_posix()
                    directory = "" if parent == "." else parent
                    scored.append(
                        (
                            (rank, len(rel_path), root.root_id, rel_folded),
                            WorkspaceSearchMatch(
                                root_id=root.root_id,
                                root_label=root.label,
                                path=rel_path,
                                name=item.name,
                                directory=directory,
                            ),
                        )
                    )
                    if not needle and len(scored) >= limit:
                        truncated = True
                        break

                if truncated:
                    break

        scored.sort(key=lambda item: item[0])
        if len(scored) > limit:
            truncated = True
        matches = [match for _, match in scored[:limit]]
        return WorkspaceSearchResponse(
            query=query,
            matches=matches,
            truncated=truncated,
        )

    def read_file(
        self,
        root: WorkspaceRoot,
        path: str,
        *,
        max_bytes: int,
    ) -> WorkspaceFileResponse:
        _root_resolved, target, rel_path = resolve_sandboxed_path(
            root.path,
            path,
            allow_empty=False,
            allow_missing=False,
        )
        try:
            file_stat = target.stat()
        except PermissionError as exc:
            raise WorkspaceFilesError(
                "File permission denied",
                code="workspace_permission_denied",
                status_code=403,
            ) from exc
        except OSError as exc:
            raise WorkspaceFilesError(
                "File cannot be accessed",
                code="workspace_io_error",
                status_code=422,
            ) from exc

        if not stat.S_ISREG(file_stat.st_mode):
            raise WorkspaceFilesError(
                "Target path is not a regular file",
                code="workspace_not_a_file",
                status_code=422,
            )

        size = int(file_stat.st_size)
        mtime_ms = int(file_stat.st_mtime * 1000)
        language_hint = infer_language_hint(rel_path)

        try:
            with target.open("rb") as handle:
                if size > max_bytes:
                    prefix = handle.read(BINARY_SNIFF_BYTES)
                    is_binary = detect_binary(prefix, is_prefix=True)
                    return WorkspaceFileResponse(
                        root_id=root.root_id,
                        path=rel_path,
                        content="",
                        size=size,
                        mtime_ms=mtime_ms,
                        is_binary=is_binary,
                        truncated=True,
                        encoding="binary" if is_binary else "utf-8",
                        line_ending="none",
                        language_hint=language_hint,
                    )
                raw = handle.read(max_bytes + 1)
        except PermissionError as exc:
            raise WorkspaceFilesError(
                "File permission denied",
                code="workspace_permission_denied",
                status_code=403,
            ) from exc
        except OSError as exc:
            raise WorkspaceFilesError(
                "File cannot be read",
                code="workspace_io_error",
                status_code=422,
            ) from exc

        if len(raw) > max_bytes:
            is_binary = detect_binary(raw[:BINARY_SNIFF_BYTES], is_prefix=True)
            return WorkspaceFileResponse(
                root_id=root.root_id,
                path=rel_path,
                content="",
                size=max(size, len(raw)),
                mtime_ms=mtime_ms,
                is_binary=is_binary,
                truncated=True,
                encoding="binary" if is_binary else "utf-8",
                line_ending="none",
                language_hint=language_hint,
            )

        if detect_binary(raw, is_prefix=False):
            return WorkspaceFileResponse(
                root_id=root.root_id,
                path=rel_path,
                content="",
                size=len(raw),
                mtime_ms=mtime_ms,
                is_binary=True,
                truncated=False,
                encoding="binary",
                line_ending="none",
                language_hint=language_hint,
            )

        content = raw.decode("utf-8")
        return WorkspaceFileResponse(
            root_id=root.root_id,
            path=rel_path,
            content=content,
            size=len(raw),
            mtime_ms=mtime_ms,
            is_binary=False,
            truncated=False,
            encoding="utf-8",
            line_ending=detect_line_ending(content),
            language_hint=language_hint,
        )

    def read_raw_image(
        self,
        root: WorkspaceRoot,
        path: str,
        *,
        max_bytes: int,
    ) -> WorkspaceRawImage:
        _root_resolved, target, rel_path = resolve_sandboxed_path(
            root.path,
            path,
            allow_empty=False,
            allow_missing=False,
        )
        try:
            file_stat = target.stat()
        except PermissionError as exc:
            raise WorkspaceFilesError(
                "File permission denied",
                code="workspace_permission_denied",
                status_code=403,
            ) from exc
        except OSError as exc:
            raise WorkspaceFilesError(
                "File cannot be accessed",
                code="workspace_io_error",
                status_code=422,
            ) from exc

        if not stat.S_ISREG(file_stat.st_mode):
            raise WorkspaceFilesError(
                "Target path is not a regular file",
                code="workspace_not_a_file",
                status_code=422,
            )

        media_type = raw_image_media_type(rel_path)
        resolved_media_type = raw_image_media_type(target.name)
        if media_type is None or resolved_media_type is None:
            raise WorkspaceFilesError(
                "Unsupported image media type",
                code="workspace_unsupported_media_type",
                status_code=415,
            )

        size = int(file_stat.st_size)
        if size > max_bytes:
            raise WorkspaceFilesError(
                "Workspace image exceeds size limit",
                code="workspace_file_too_large",
                status_code=413,
            )

        return WorkspaceRawImage(path=target, media_type=resolved_media_type, size=size)
