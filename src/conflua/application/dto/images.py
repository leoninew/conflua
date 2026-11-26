from dataclasses import dataclass
from pathlib import Path

from conflua.domain.rooms.models import RoomModel


@dataclass(frozen=True)
class StoredImage:
    id: str
    path: Path
    media_type: str
    size: int


class UploadedImage(RoomModel):
    id: str
    url: str
    markdown: str
    media_type: str
    size: int
