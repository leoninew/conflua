import re

from conflua.domain.identifiers import TSID_BODY
from conflua.domain.rooms.markdown import inline_matches
from conflua.domain.rooms.models import InlineImage

_IMAGE_LINK = re.compile(
    r"!\[(?:\\[^\r\n]|[^\]\\\r\n])*\]"
    rf"\((/api/room/({TSID_BODY})/channel/({TSID_BODY})/image/(img-[a-f0-9]{{32}}))\)"
)


def inline_images(content: str, room_id: str, channel_id: str) -> list[InlineImage]:
    """Locate destinations in the same managed Markdown format used by the editor."""
    return [
        InlineImage(match.start(1), match.end(1), match[4])
        for match in inline_matches(content, _IMAGE_LINK)
        if match[2] == room_id and match[3] == channel_id
    ]
