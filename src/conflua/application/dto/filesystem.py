from conflua.domain.rooms.models import RoomModel


class DirectoryRoot(RoomModel):
    name: str
    path: str


class DirectoryEntry(RoomModel):
    name: str
    path: str
    hidden: bool


class DirectoryListing(RoomModel):
    current_path: str
    raw_current_path: str
    parent_path: str | None
    home_path: str
    roots: list[DirectoryRoot]
    entries: list[DirectoryEntry]
    truncated: bool
    fallback_from: str | None = None
