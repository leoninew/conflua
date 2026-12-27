import os
import re
import stat
from typing import cast
from urllib.parse import unquote

from conflua.application.dto.context import ContextMessage, ContextResult
from conflua.application.dto.delivery import DeliveryImage
from conflua.application.dto.messages import MessagePage, MessageQueuePage
from conflua.application.dto.rooms import RoomSnapshot
from conflua.application.images.ports import ImageStore
from conflua.application.workspace_files.errors import WorkspaceFilesError
from conflua.application.workspace_files.path_policy import (
    DEFAULT_RAW_IMAGE_MAX_BYTES,
    delivery_raster_image_media_type,
    resolve_sandboxed_path,
)
from conflua.domain.rooms.errors import RoomNotFoundError
from conflua.domain.rooms.inline_images import inline_images
from conflua.domain.rooms.markdown import inline_matches
from conflua.domain.rooms.models import Message

_MARKDOWN_IMAGE = re.compile(r"!\[(?:\\[^\r\n]|[^\]\\\r\n])*\]\(([^)\r\n]+)\)")
_URI_SCHEME_OR_DRIVE = re.compile(r"^[A-Za-z][A-Za-z0-9+.-]*:")


def _extract_relative_image_destination(raw_inner: str) -> str | None:
    inner = raw_inner.strip()
    if not inner:
        return None
    if inner.startswith("<"):
        close = inner.find(">", 1)
        if close < 0:
            return None
        dest = inner[1:close].strip()
    else:
        dest = inner.split(maxsplit=1)[0]
    if not dest:
        return None
    if dest.startswith(("/", "\\")) or _URI_SCHEME_OR_DRIVE.match(dest):
        return None
    cleaned = dest.split("#", 1)[0].split("?", 1)[0]
    if not cleaned:
        return None
    decoded = unquote(cleaned)
    if not decoded or decoded.startswith(("/", "\\")) or _URI_SCHEME_OR_DRIVE.match(decoded):
        return None
    return decoded


class ImageMessageText:
    """Project image URLs to existing local files for messages read by agents."""

    def __init__(self, images: ImageStore | None, channel_id: str) -> None:
        self.images = images
        self.channel_id = channel_id

    def text(self, room_id: str, content: str) -> str:
        if self.images is None:
            return content
        start = 0
        parts: list[str] = []
        for reference in inline_images(content, room_id, self.channel_id):
            parts.append(content[start : reference.start])
            try:
                image = self.images.read(room_id, reference.id)
                parts.append(image.path.as_posix())
            except RoomNotFoundError:
                parts.append(content[reference.start : reference.end])
            start = reference.end
        parts.append(content[start:])
        return "".join(parts)

    def delivery_images(
        self,
        room_id: str,
        content: str,
        *,
        workspace_path: str | None = None,
        max_bytes: int = DEFAULT_RAW_IMAGE_MAX_BYTES,
    ) -> tuple[DeliveryImage, ...]:
        resolved: list[DeliveryImage] = []
        seen_ids: set[str] = set()
        seen_paths: set[str] = set()
        if self.images is not None:
            for reference in inline_images(content, room_id, self.channel_id):
                if reference.id in seen_ids:
                    continue
                try:
                    image = self.images.read(room_id, reference.id)
                except RoomNotFoundError:
                    continue
                seen_ids.add(reference.id)
                path_posix = image.path.as_posix()
                seen_paths.add(os.path.normcase(path_posix))
                resolved.append(DeliveryImage(path=path_posix, media_type=image.media_type))

        if workspace_path and workspace_path.strip():
            for match in inline_matches(content, _MARKDOWN_IMAGE):
                relative = _extract_relative_image_destination(match.group(1))
                if relative is None:
                    continue
                media_type = delivery_raster_image_media_type(relative)
                if media_type is None:
                    continue
                try:
                    _root_resolved, target, _rel = resolve_sandboxed_path(
                        workspace_path,
                        relative,
                        allow_empty=False,
                        allow_missing=False,
                    )
                    resolved_media_type = delivery_raster_image_media_type(target.name)
                    if resolved_media_type is None:
                        continue
                    file_stat = target.stat()
                except (WorkspaceFilesError, OSError, ValueError):
                    continue
                if not stat.S_ISREG(file_stat.st_mode) or file_stat.st_size > max_bytes:
                    continue
                path_posix = target.as_posix()
                norm_key = os.path.normcase(path_posix)
                if norm_key in seen_paths:
                    continue
                seen_paths.add(norm_key)
                resolved.append(DeliveryImage(path=path_posix, media_type=resolved_media_type))

        return tuple(resolved)

    def message[T: Message | ContextMessage](self, room_id: str, message: T) -> T:
        content = self.text(room_id, message.content)
        if content == message.content:
            return message
        return cast(T, message.model_copy(update={"content": content}))

    def page[T: MessagePage | MessageQueuePage | RoomSnapshot | ContextResult](
        self, room_id: str, page: T
    ) -> T:
        return cast(
            T,
            page.model_copy(
                update={"messages": [self.message(room_id, message) for message in page.messages]}
            ),
        )
