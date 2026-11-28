import re

from conflua.domain.identifiers import TSID_BODY
from conflua.domain.rooms.markdown import inline_matches
from conflua.domain.rooms.models import InlineImage

_IMAGE_LINK = re.compile(
    r"!\[(?:\\[^\r\n]|[^\]\\\r\n])*\]"
    rf"\((/api/channel/({TSID_BODY})/image/(img-[a-f0-9]{{32}}))\)"
)


def inline_images(content: str, room_id: str, channel_id: str) -> list[InlineImage]:
    """Locate destinations in the managed Markdown format used by the editor."""
    del room_id
    return [
        InlineImage(match.start(1), match.end(1), match[3])
        for match in inline_matches(content, _IMAGE_LINK)
        if match[2] == channel_id
    ]
