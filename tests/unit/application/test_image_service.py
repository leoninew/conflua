from io import BytesIO
from pathlib import Path
from unittest.mock import Mock

from PIL import Image

from conflua.application.images.service import ImageService
from conflua.application.rooms.ports import RoomQueries
from conflua.domain.rooms.inline_images import inline_images
from conflua.infrastructure.images.files import FileImageStore


def test_image_round_trip_uses_the_explicit_tsid_scope(tmp_path: Path) -> None:
    room_id = "0000000000123"
    channel_id = "0000000000124"
    image_bytes = BytesIO()
    Image.new("RGB", (2, 2)).save(image_bytes, format="PNG")
    queries = Mock(spec=RoomQueries)
    images = FileImageStore(tmp_path / "rooms").for_channel(channel_id)
    service = ImageService(queries, images, channel_id)

    uploaded = service.upload(room_id, image_bytes.getvalue())
    result = service.read(room_id, uploaded.id)
    (reference,) = inline_images(uploaded.markdown, room_id, channel_id)

    queries.require_active_channel.assert_called_once_with(room_id)
    queries.metadata.assert_called_once_with(room_id)
    assert uploaded.url == f"/api/channel/{channel_id}/image/{uploaded.id}"
    assert (
        result.path
        == tmp_path / "rooms" / room_id / "channels" / channel_id / "images" / f"{uploaded.id}.png"
    )
    assert result.path.read_bytes() == image_bytes.getvalue()
    assert reference.id == uploaded.id
    assert uploaded.markdown[reference.start : reference.end] == uploaded.url
