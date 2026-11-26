from typing import Protocol

from conflua.application.dto.images import StoredImage

MAX_IMAGE_BYTES = 10 * 1024 * 1024


class ImageStore(Protocol):
    def for_channel(self, channel_id: str) -> "ImageStore": ...
    def save(self, room_id: str, content: bytes) -> StoredImage: ...
    def read(self, room_id: str, image_id: str) -> StoredImage: ...
