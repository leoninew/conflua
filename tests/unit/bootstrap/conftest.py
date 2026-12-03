from collections.abc import Iterator
from pathlib import Path

import pytest
from sqlalchemy.engine import URL

from conflua.bootstrap.config import load_settings


@pytest.fixture(autouse=True)
def isolate_settings_cache(monkeypatch: pytest.MonkeyPatch, tmp_path: Path) -> Iterator[None]:
    db_url = URL.create("sqlite+pysqlite", database=(tmp_path / "application.sqlite3").as_posix())
    monkeypatch.setenv("CONFLUA_DATABASE__URL", db_url.render_as_string(hide_password=False))
    monkeypatch.setenv("CONFLUA_DATA__DIRECTORY", str(tmp_path / "data"))
    load_settings.cache_clear()
    yield
    load_settings.cache_clear()
