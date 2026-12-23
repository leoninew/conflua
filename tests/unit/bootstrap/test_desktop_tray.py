import io
import sys
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import MagicMock, Mock

from PIL import Image
from pytest import MonkeyPatch

from conflua.application.dto.preferences import ResolvedLanguage
from conflua.bootstrap.desktop.host.tray import (
    TRAY_TOOLTIP_MAX_LENGTH,
    NullTrayController,
    format_tray_tooltip,
    render_tray_icon_bytes,
)
from conflua.bootstrap.desktop.pywebview.tray import (
    WinFormsTrayController,
    _WinFormsBindings,
    create_desktop_tray,
)


class _FakeEvent:
    def __init__(self) -> None:
        self.handlers: list[object] = []

    def __iadd__(self, handler: object) -> "_FakeEvent":
        self.handlers.append(handler)
        return self

    def fire(self, *args: object) -> None:
        for handler in self.handlers:
            assert callable(handler)
            handler(*args)


def test_render_tray_icon_bytes_handles_png_fallback_and_unread_dot(tmp_path: Path) -> None:
    source = tmp_path / "base.png"
    Image.new("RGBA", (32, 32), (10, 40, 120, 255)).save(source, format="PNG")

    normal_ico = render_tray_icon_bytes(source, unread=False, image_format="ICO")
    unread_ico = render_tray_icon_bytes(source, unread=True, image_format="ICO")
    assert len(normal_ico) > 0
    assert normal_ico != unread_ico

    normal_png = render_tray_icon_bytes(None, unread=False, image_format="PNG")
    unread_png = render_tray_icon_bytes(tmp_path / "missing.png", unread=True, image_format="PNG")
    with (
        Image.open(io.BytesIO(normal_png)) as img_normal,
        Image.open(io.BytesIO(unread_png)) as img_unread,
    ):
        assert img_normal.size == (64, 64)
        assert img_unread.size == (64, 64)
        # Bottom-right dot center at (50, 50) should be orange in unread icon.
        unread_pixel = img_unread.getpixel((50, 50))
        assert isinstance(unread_pixel, tuple)
        assert unread_pixel[:3] == (249, 115, 22)
        assert img_normal.getpixel((50, 50)) != unread_pixel


def test_format_tray_tooltip_truncates_safely() -> None:
    assert format_tray_tooltip("zh-CN", has_unread=False) == "Conflua"
    assert format_tray_tooltip("en", has_unread=True, unread_channel_count=0) == (
        "Conflua - Unread messages"
    )
    assert format_tray_tooltip("zh-CN", has_unread=True, unread_channel_count=3) == (
        "Conflua - 3 个频道有未读消息"
    )
    long_tooltip = format_tray_tooltip("en", has_unread=True, unread_channel_count=10**60)
    assert len(long_tooltip) == TRAY_TOOLTIP_MAX_LENGTH
    assert long_tooltip.endswith("...")


def test_null_tray_controller_is_safe_noop() -> None:
    controller = NullTrayController()
    assert controller.available is False
    controller.start(Mock())
    controller.set_unread(True, 4)
    controller.stop()


def test_winforms_tray_controller_lifecycle_menu_and_unread_updates() -> None:
    created_icons: list[Mock] = []
    created_notify_icons: list[SimpleNamespace] = []
    created_menus: list[SimpleNamespace] = []

    class FakeMenuItem:
        def __init__(self, text: str) -> None:
            self.Text = text
            self.Click = _FakeEvent()

    class FakeItemCollection(list[FakeMenuItem]):
        def Add(self, item: FakeMenuItem) -> None:
            self.append(item)

    class FakeMenu:
        def __init__(self) -> None:
            self.Items = FakeItemCollection()
            self.Opening = _FakeEvent()
            self.disposed = False
            created_menus.append(self)  # type: ignore[arg-type]

        def Dispose(self) -> None:
            self.disposed = True

    class FakeNotifyIcon:
        def __init__(self) -> None:
            self.Icon: object = None
            self.Text = ""
            self.ContextMenuStrip: object = None
            self.Visible = False
            self.MouseClick = _FakeEvent()
            self.DoubleClick = _FakeEvent()
            self.disposed = False
            created_notify_icons.append(self)  # type: ignore[arg-type]

        def Dispose(self) -> None:
            self.disposed = True

    def make_icon(raw: bytes) -> Mock:
        icon = Mock(raw=raw)
        created_icons.append(icon)
        return icon

    bindings = _WinFormsBindings(
        make_action=lambda fn: fn,
        notify_icon_cls=FakeNotifyIcon,
        context_menu_cls=FakeMenu,
        menu_item_cls=FakeMenuItem,
        left_mouse_button="LEFT",
        icon_from_bytes=make_icon,
    )
    current_lang: list[ResolvedLanguage] = ["zh-CN"]
    on_show = Mock()
    on_quit = Mock()
    controller = WinFormsTrayController(
        base_icon_path=None,
        language=lambda: current_lang[0],
        on_show=on_show,
        on_quit=on_quit,
        bindings_loader=lambda: bindings,
    )

    invoke_calls: list[str] = []

    class FakeNative:
        InvokeRequired = True
        IsDisposed = False
        Disposing = False

        def BeginInvoke(self, action: object) -> None:
            invoke_calls.append("begin")
            assert callable(action)
            action()

        def Invoke(self, action: object) -> None:
            invoke_calls.append("invoke")
            assert callable(action)
            action()

    window = SimpleNamespace(
        native=None,
        events=SimpleNamespace(before_show=_FakeEvent()),
    )
    controller.start(window)
    assert controller.available is True
    assert created_notify_icons == []

    # Simulate PyWebView creating BrowserForm on the STA UI thread and firing before_show.
    window.native = FakeNative()
    window.events.before_show.fire()

    assert len(created_notify_icons) == 1
    notify = created_notify_icons[0]
    menu = created_menus[0]
    assert notify.Visible is True
    assert notify.Text == "Conflua"
    assert [item.Text for item in menu.Items] == ["打开 Conflua", "退出 Conflua"]

    # Right click should not trigger show; left click and double click should.
    notify.MouseClick.fire(notify, SimpleNamespace(Button="RIGHT"))
    on_show.assert_not_called()
    notify.MouseClick.fire(notify, SimpleNamespace(Button="LEFT"))
    notify.DoubleClick.fire(notify, SimpleNamespace())
    assert on_show.call_count == 2

    # Language switch updates menu labels on Opening and tooltip on unread update.
    current_lang[0] = "en"
    menu.Opening.fire(menu, SimpleNamespace())
    assert [item.Text for item in menu.Items] == ["Open Conflua", "Quit Conflua"]

    controller.set_unread(True, 2)
    assert "begin" in invoke_calls
    assert notify.Text == "Conflua - 2 channels with unread messages"
    assert len(created_icons) == 2
    created_icons[0].Dispose.assert_called_once_with()

    menu.Items[0].Click.fire(menu.Items[0], SimpleNamespace())
    assert on_show.call_count == 3
    menu.Items[1].Click.fire(menu.Items[1], SimpleNamespace())
    on_quit.assert_called_once_with()

    controller.stop()
    assert controller.available is False
    assert "invoke" in invoke_calls
    assert notify.Visible is False
    assert notify.disposed is True
    assert menu.disposed is True
    created_icons[1].Dispose.assert_called_once_with()


def test_create_desktop_tray_degrades_to_null_when_unavailable(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    assert (
        create_desktop_tray(
            resources=tmp_path,
            language=lambda: "en",
            on_show=Mock(),
            on_quit=Mock(),
            enable_tray=False,
        ).available
        is False
    )
    assert (
        create_desktop_tray(
            resources=tmp_path,
            language=lambda: "en",
            on_show=Mock(),
            on_quit=Mock(),
            webview_api=MagicMock(),
        ).available
        is False
    )

    monkeypatch.setattr(sys, "platform", "darwin")
    assert (
        create_desktop_tray(
            resources=tmp_path,
            language=lambda: "en",
            on_show=Mock(),
            on_quit=Mock(),
        ).available
        is False
    )

    monkeypatch.setattr(sys, "platform", "win32")
    monkeypatch.setattr(
        "conflua.bootstrap.desktop.pywebview.tray._load_winforms_bindings",
        Mock(side_effect=RuntimeError("no gui")),
    )
    fallback = create_desktop_tray(
        resources=tmp_path,
        language=lambda: "en",
        on_show=Mock(),
        on_quit=Mock(),
    )
    assert isinstance(fallback, NullTrayController)
    assert fallback.available is False
