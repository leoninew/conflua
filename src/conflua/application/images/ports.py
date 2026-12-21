from typing import Protocol

from conflua.application.dto.images import StoredImage

MAX_IMAGE_BYTES = 10 * 1024 * 1024


class ImageStore(Protocol):
    """Persist and retrieve room/channel images for HTTP serving and agent delivery.

    Contract boundary: ``StoredImage.path`` must point to a readable local file so
    local agent CLI runtimes can attach or read it directly. Future object-storage
    backends (such as S3 or MinIO) must bridge this contract by materializing
    fetched objects into a local cache directory before returning ``StoredImage``.
    """

    def for_channel(self, channel_id: str) -> "ImageStore": ...
    def save(self, room_id: str, content: bytes) -> StoredImage: ...
    def read(self, room_id: str, image_id: str) -> StoredImage: ...
