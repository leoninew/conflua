from pathlib import Path

from fastapi import FastAPI
from fastapi.testclient import TestClient

from conflua.interfaces.http.static_files import mount_static_files


def _build_static_app(static_dir: Path) -> FastAPI:
    app = FastAPI()
    mount_static_files(app, directory=static_dir)
    return app


def test_static_files_cache_control_headers_and_spa_fallback(tmp_path: Path) -> None:
    (tmp_path / "index.html").write_text("<html>v1</html>", encoding="utf-8")
    (tmp_path / "sw.js").write_text("self.skipWaiting();", encoding="utf-8")
    (tmp_path / "manifest.webmanifest").write_text('{"name":"Conflua"}', encoding="utf-8")
    (tmp_path / "favicon.ico").write_bytes(b"ico")
    (tmp_path / "assets").mkdir()
    (tmp_path / "assets" / "index-abc123.js").write_text("console.log('v1');", encoding="utf-8")
    (tmp_path / "assets" / "nested").mkdir()
    (tmp_path / "assets" / "nested" / "chunk.css").write_text("body{}", encoding="utf-8")

    with TestClient(_build_static_app(tmp_path)) as client:
        redirect = client.get("/", follow_redirects=False)
        assert redirect.status_code == 307
        assert redirect.headers["location"] == "/static/"

        root_html = client.get("/static/")
        assert root_html.status_code == 200
        assert root_html.text == "<html>v1</html>"
        assert root_html.headers["cache-control"] == "no-cache"

        direct_html = client.get("/static/index.html")
        assert direct_html.status_code == 200
        assert direct_html.headers["cache-control"] == "no-cache"

        spa_route = client.get("/static/channel/0SHVXA79C009Y")
        assert spa_route.status_code == 200
        assert spa_route.text == "<html>v1</html>"
        assert spa_route.headers["cache-control"] == "no-cache"

        service_worker = client.get("/static/sw.js")
        assert service_worker.status_code == 200
        assert service_worker.headers["cache-control"] == "no-cache"
        assert "javascript" in service_worker.headers["content-type"]

        root_service_worker = client.get("/sw.js")
        assert root_service_worker.status_code == 200
        assert root_service_worker.text == "self.skipWaiting();"
        assert root_service_worker.headers["cache-control"] == "no-cache"
        assert "javascript" in root_service_worker.headers["content-type"]

        root_service_worker_head = client.head("/sw.js")
        assert root_service_worker_head.status_code == 200
        assert root_service_worker_head.content == b""
        assert root_service_worker_head.headers["cache-control"] == "no-cache"
        assert "javascript" in root_service_worker_head.headers["content-type"]

        manifest = client.get("/static/manifest.webmanifest")
        assert manifest.status_code == 200
        assert manifest.headers["cache-control"] == "no-cache"

        bundle = client.get("/static/assets/index-abc123.js")
        assert bundle.status_code == 200
        assert bundle.headers["cache-control"] == "public, max-age=31536000, immutable"

        nested_bundle = client.get("/static/assets/nested/chunk.css")
        assert nested_bundle.status_code == 200
        assert nested_bundle.headers["cache-control"] == "public, max-age=31536000, immutable"

        favicon = client.get("/static/favicon.ico")
        assert favicon.status_code == 200
        assert favicon.headers["cache-control"] == "public, max-age=3600"

        assert client.get("/static/missing.js").status_code == 404
        assert client.get("/static/assets/missing.js").status_code == 404


def test_static_files_preserve_cache_control_on_304_and_refresh_on_rebuild(tmp_path: Path) -> None:
    index_file = tmp_path / "index.html"
    index_file.write_text("<html>v1</html>", encoding="utf-8")
    sw_file = tmp_path / "sw.js"
    sw_file.write_text("self.skipWaiting();", encoding="utf-8")
    (tmp_path / "assets").mkdir()
    asset_file = tmp_path / "assets" / "index-abc123.js"
    asset_file.write_text("console.log('v1');", encoding="utf-8")

    with TestClient(_build_static_app(tmp_path)) as client:
        first_html = client.get("/static/")
        assert first_html.status_code == 200
        html_etag = first_html.headers["etag"]

        not_modified_html = client.get("/static/", headers={"If-None-Match": html_etag})
        assert not_modified_html.status_code == 304
        assert not_modified_html.headers["cache-control"] == "no-cache"

        first_sw = client.get("/sw.js")
        assert first_sw.status_code == 200
        sw_etag = first_sw.headers["etag"]
        not_modified_sw = client.get("/sw.js", headers={"If-None-Match": sw_etag})
        assert not_modified_sw.status_code == 304
        assert not_modified_sw.headers["cache-control"] == "no-cache"

        not_modified_spa = client.get(
            "/static/channel/0SHVXA79C009Y",
            headers={"If-None-Match": html_etag},
        )
        assert not_modified_spa.status_code == 304
        assert not_modified_spa.headers["cache-control"] == "no-cache"

        first_asset = client.get("/static/assets/index-abc123.js")
        asset_etag = first_asset.headers["etag"]
        not_modified_asset = client.get(
            "/static/assets/index-abc123.js",
            headers={"If-None-Match": asset_etag},
        )
        assert not_modified_asset.status_code == 304
        assert not_modified_asset.headers["cache-control"] == "public, max-age=31536000, immutable"

        index_file.write_text("<html>v2-new-bundle</html>", encoding="utf-8")
        rebuilt_html = client.get("/static/", headers={"If-None-Match": html_etag})
        assert rebuilt_html.status_code == 200
        assert rebuilt_html.text == "<html>v2-new-bundle</html>"
        assert rebuilt_html.headers["cache-control"] == "no-cache"
        assert rebuilt_html.headers["etag"] != html_etag


def test_root_service_worker_returns_404_when_missing(tmp_path: Path) -> None:
    (tmp_path / "index.html").write_text("<html>v1</html>", encoding="utf-8")

    with TestClient(_build_static_app(tmp_path)) as client:
        assert client.get("/sw.js").status_code == 404
        assert client.head("/sw.js").status_code == 404
