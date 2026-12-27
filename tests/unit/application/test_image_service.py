from io import BytesIO
from pathlib import Path
from unittest.mock import Mock

from PIL import Image

from conflua.application.dto.delivery import DeliveryImage
from conflua.application.images.message_text import ImageMessageText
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


def test_delivery_images_resolves_workspace_relative_rasters_safely(tmp_path: Path) -> None:
    room_id = "0000000000123"
    channel_id = "0000000000124"
    workspace = tmp_path / "workspace"
    outside = tmp_path / "outside"
    (workspace / "docs" / "shots").mkdir(parents=True)
    (workspace / ".git").mkdir()
    outside.mkdir()

    png_bytes = BytesIO()
    Image.new("RGB", (2, 2)).save(png_bytes, format="PNG")
    managed_store = FileImageStore(tmp_path / "rooms").for_channel(channel_id)
    service = ImageService(Mock(spec=RoomQueries), managed_store, channel_id)
    uploaded = service.upload(room_id, png_bytes.getvalue())
    uploaded_path = service.read(room_id, uploaded.id).path

    shot_png = workspace / "docs" / "shots" / "my diagram.png"
    shot_png.write_bytes(png_bytes.getvalue())
    shot_webp = workspace / "docs" / "preview.WEBP"
    shot_webp.write_bytes(b"RIFFxxxxWEBP")
    oversized = workspace / "docs" / "huge.jpg"
    oversized.write_bytes(b"x" * 2048)
    (workspace / "docs" / "logo.svg").write_text("<svg/>", encoding="utf-8")
    (workspace / ".git" / "hidden.png").write_bytes(png_bytes.getvalue())
    (outside / "secret.png").write_bytes(png_bytes.getvalue())

    content = "\n".join(
        [
            f"Uploaded: {uploaded.markdown}",
            "Relative encoded: ![diagram](docs/shots/my%20diagram.png?v=2#top)",
            'Duplicate angle: ![dup](<./docs/shots/my diagram.png> "Title")',
            "Webp: ![w](docs/preview.WEBP)",
            "Excluded svg: ![svg](docs/logo.svg)",
            "Excluded external: ![ext](https://example.com/a.png)",
            "Excluded traversal: ![bad](../outside/secret.png)",
            "Excluded git: ![git](.git/hidden.png)",
            "Excluded missing: ![gone](docs/missing.png)",
            "Excluded huge: ![huge](docs/huge.jpg)",
            "Inline code ignored: `![inline](docs/preview.WEBP)`",
            "```md",
            "![fenced](docs/shots/my%20diagram.png)",
            "```",
        ]
    )

    projector = ImageMessageText(managed_store, channel_id)
    projected_text = projector.text(room_id, content)
    # Managed upload URL is projected to local path, while relative paths remain verbatim
    assert uploaded_path.as_posix() in projected_text
    assert "![diagram](docs/shots/my%20diagram.png?v=2#top)" in projected_text
    assert "![w](docs/preview.WEBP)" in projected_text

    # Without workspace_path, legacy behavior returns only managed uploaded images
    legacy = projector.delivery_images(room_id, content)
    assert legacy == (DeliveryImage(path=uploaded_path.as_posix(), media_type="image/png"),)

    # With workspace_path, managed + valid workspace raster images are combined & deduplicated
    combined = projector.delivery_images(
        room_id,
        content,
        workspace_path=workspace.as_posix(),
        max_bytes=1024,
    )
    assert combined == (
        DeliveryImage(path=uploaded_path.as_posix(), media_type="image/png"),
        DeliveryImage(path=shot_png.resolve().as_posix(), media_type="image/png"),
        DeliveryImage(path=shot_webp.resolve().as_posix(), media_type="image/webp"),
    )

    # Works even when no managed ImageStore is configured
    no_store_projector = ImageMessageText(None, channel_id)
    assert no_store_projector.delivery_images(
        room_id,
        "![w](docs/preview.WEBP) `![code](docs/shots/my%20diagram.png)`",
        workspace_path=workspace.as_posix(),
    ) == (DeliveryImage(path=shot_webp.resolve().as_posix(), media_type="image/webp"),)
