from __future__ import annotations

import hashlib
import json
import subprocess
import sys
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
from types import ModuleType
from typing import Any
from unittest.mock import Mock

import pytest
from click.testing import CliRunner


@pytest.fixture
def release_mod() -> ModuleType:
    script = Path(__file__).resolve().parents[3] / "scripts" / "release.py"
    spec = spec_from_file_location("conflua_release_script", script)
    assert spec is not None and spec.loader is not None
    module = module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def _make_gh_release(
    release_mod: ModuleType,
    tag: str,
    *,
    name: str | None = None,
    body: str = "Release notes",
    assets: tuple[tuple[str, int], ...] = (),
) -> Any:
    return release_mod.GitHubRelease(
        tag_name=tag,
        name=name or f"Conflua {tag}",
        body=body,
        prerelease=False,
        target_commitish="develop",
        html_url=f"https://github.com/org/repo/releases/tag/{tag}",
        published_at="2026-12-22T00:00:00Z",
        assets=tuple(release_mod.GitHubAsset(name=n, size=s) for n, s in assets),
    )


def _ok_proc(stdout: str = "") -> subprocess.CompletedProcess[str]:
    return subprocess.CompletedProcess(args=[], returncode=0, stdout=stdout, stderr="")


class FakeGiteeClient:
    def __init__(
        self,
        releases: dict[str, dict[str, Any]] | None = None,
        attach_files: dict[int, list[dict[str, Any]]] | None = None,
    ) -> None:
        self.releases = dict(releases or {})
        self.attach_files = {k: list(v) for k, v in (attach_files or {}).items()}
        self.next_id = 100
        self.created: list[dict[str, Any]] = []
        self.updated: list[tuple[int, dict[str, Any]]] = []
        self.deleted_files: list[tuple[int, int]] = []
        self.uploaded_files: list[tuple[int, str]] = []
        self.list_attach_calls: list[int] = []

    def list_releases(self) -> dict[str, dict[str, Any]]:
        return dict(self.releases)

    def create_release(self, **kwargs: Any) -> dict[str, Any]:
        self.next_id += 1
        item = {"id": self.next_id, "assets": [], **kwargs}
        self.created.append(item)
        self.releases[kwargs["tag_name"]] = item
        return item

    def update_release(self, release_id: int, **kwargs: Any) -> dict[str, Any]:
        self.updated.append((release_id, kwargs))
        return {"id": release_id, **kwargs}

    def list_attach_files(self, release_id: int) -> list[dict[str, Any]]:
        self.list_attach_calls.append(release_id)
        return list(self.attach_files.get(release_id, []))

    def delete_attach_file(self, release_id: int, attach_file_id: int) -> None:
        self.deleted_files.append((release_id, attach_file_id))

    def upload_attach_file(self, release_id: int, file_path: Path) -> dict[str, Any]:
        self.uploaded_files.append((release_id, file_path.name))
        return {"id": 999, "name": file_path.name, "size": file_path.stat().st_size}


@pytest.mark.parametrize(
    ("url", "expected"),
    [
        ("git@github.com:leoninew/conflua.git", "leoninew/conflua"),
        ("git@gitee.com:leoninew/conflua.git", "leoninew/conflua"),
        ("https://github.com/leoninew/conflua.git", "leoninew/conflua"),
        ("https://gitee.com/leoninew/conflua/", "leoninew/conflua"),
        ("ssh://git@gitee.com/leoninew/conflua.git", "leoninew/conflua"),
    ],
)
def test_parse_remote_slug(release_mod: ModuleType, url: str, expected: str) -> None:
    assert release_mod.parse_remote_slug(url) == expected


def test_resolve_token_prefers_env_over_dotenv(release_mod: ModuleType, tmp_path: Path) -> None:
    assert release_mod.DEFAULT_ENV_FILE == release_mod.REPO_ROOT / ".env.release"
    env_file = tmp_path / ".env.release"
    env_file.write_text('# comment\nexport GITEE_TOKEN="from-dotenv"\n', encoding="utf-8")

    assert (
        release_mod.resolve_token(token_env="GITEE_TOKEN", env_file=env_file, environ={})
        == "from-dotenv"
    )
    assert (
        release_mod.resolve_token(
            token_env="GITEE_TOKEN",
            env_file=env_file,
            environ={"GITEE_TOKEN": "from-env"},
        )
        == "from-env"
    )


def test_build_gitee_body_idempotent_for_older_and_verbatim_for_latest(
    release_mod: ModuleType,
) -> None:
    rel = _make_gh_release(release_mod, "v0.225.0", body="## Notes\n\n- Fixed bug")
    assert release_mod.build_gitee_body(rel, is_latest=True) == "## Notes\n\n- Fixed bug"

    older_body = release_mod.build_gitee_body(rel, is_latest=False)
    assert "https://github.com/org/repo/releases/tag/v0.225.0" in older_body
    assert "## Notes\n\n- Fixed bug" in older_body

    rel_already_prefixed = _make_gh_release(release_mod, "v0.225.0", body=older_body)
    assert release_mod.build_gitee_body(rel_already_prefixed, is_latest=False) == older_body


def test_github_draft_rejects_unrelated_dirty_files(
    release_mod: ModuleType, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    monkeypatch.setattr(
        release_mod,
        "run_cmd",
        lambda args, **kw: _ok_proc(" M src/conflua/server.py\n"),
    )
    code = release_mod.run_github_draft(
        repo_root=tmp_path,
        explicit_version=None,
        dry_run=True,
        create_tag=True,
        github_remote="github",
        gitee_remote="gitee",
    )
    assert code == 2


def test_github_draft_no_dry_run_commits_and_tags_without_pushing(
    release_mod: ModuleType, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    for rel_path in (*release_mod.VERSION_BUMP_FILES, "RELEASE.md"):
        full = tmp_path / rel_path
        full.parent.mkdir(parents=True, exist_ok=True)
        full.write_text("x", encoding="utf-8")

    commands: list[list[str]] = []

    def fake_run_cmd(args: Any, **kw: Any) -> subprocess.CompletedProcess[str]:
        cmd = list(args)
        commands.append(cmd)
        if cmd[:2] == ["git", "status"]:
            return _ok_proc(" M RELEASE.md\n")
        if cmd[:2] == ["git", "rev-parse"]:
            return _ok_proc("develop\n")
        if cmd[:2] == ["git", "tag"] and cmd[2:3] == ["-l"]:
            return _ok_proc("v0.228.0\n")
        if cmd[:3] == ["git", "diff", "--cached"]:
            return _ok_proc("src/conflua/__init__.py\nRELEASE.md\n")
        if len(cmd) >= 2 and str(cmd[1]).endswith("version_calc.py"):
            return _ok_proc("version: 0.229.0\nandroid_version_code: 229000\n")
        return _ok_proc()

    monkeypatch.setattr(release_mod, "run_cmd", fake_run_cmd)

    code = release_mod.run_github_draft(
        repo_root=tmp_path,
        explicit_version=None,
        dry_run=False,
        create_tag=True,
        github_remote="github",
        gitee_remote="gitee",
    )
    assert code == 0
    assert ["git", "commit", "-m", "chore(release): bump version to v0.229.0"] in commands
    assert ["git", "tag", "-a", "v0.229.0", "-m", "Release v0.229.0"] in commands
    assert not any(cmd[:2] == ["git", "push"] for cmd in commands)


def test_github_release_blocks_when_assets_missing_and_publishes_when_complete(
    release_mod: ModuleType, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    expected = release_mod.expected_release_asset_names("0.229.0")
    incomplete_meta = {
        "tagName": "v0.229.0",
        "name": "Conflua v0.229.0",
        "body": "## Notes",
        "isDraft": True,
        "isPrerelease": False,
        "url": "https://github.com/org/repo/releases/tag/v0.229.0",
        "assets": [{"name": expected[0], "size": 100}],
    }
    monkeypatch.setattr(
        release_mod,
        "run_cmd",
        lambda args, **kw: _ok_proc(json.dumps(incomplete_meta)),
    )
    assert (
        release_mod.run_github_release(
            gh_repo="org/repo",
            tag="v0.229.0",
            notes=None,
            notes_file=None,
            title=None,
            dry_run=False,
            skip_asset_check=False,
            repo_root=tmp_path,
        )
        == 2
    )

    complete_meta = {
        **incomplete_meta,
        "assets": [{"name": name, "size": 100} for name in expected],
    }
    called: list[list[str]] = []

    def fake_run(args: Any, **kw: Any) -> subprocess.CompletedProcess[str]:
        cmd = list(args)
        called.append(cmd)
        if cmd[:3] == ["gh", "release", "view"]:
            return _ok_proc(json.dumps(complete_meta))
        return _ok_proc()

    notes_file = tmp_path / "notes.md"
    notes_file.write_text("## 中文\n\n- 发布\n", encoding="utf-8")
    monkeypatch.setattr(release_mod, "run_cmd", fake_run)

    assert (
        release_mod.run_github_release(
            gh_repo="org/repo",
            tag="v0.229.0",
            notes=None,
            notes_file=notes_file,
            title=None,
            dry_run=False,
            skip_asset_check=False,
            repo_root=tmp_path,
        )
        == 0
    )
    assert [
        "gh",
        "release",
        "edit",
        "v0.229.0",
        "--repo",
        "org/repo",
        "--draft=false",
        "--notes-file",
        str(notes_file),
    ] in called


def test_dry_run_is_default_and_never_mutates(
    release_mod: ModuleType, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    rel = _make_gh_release(release_mod, "v0.228.0", assets=(("app.zip", 10),))
    fake = FakeGiteeClient()
    monkeypatch.setattr(release_mod, "fetch_github_releases", lambda _: [rel])
    monkeypatch.setattr(release_mod, "ensure_gitee_tags", lambda *a, **kw: ["v0.228.0"])

    code = release_mod.sync_gitee_releases(
        gh_repo="org/repo",
        gitee_repo="org/repo",
        gitee_remote="gitee",
        github_remote="github",
        cache_root=tmp_path / "cache",
        token=None,
        dry_run=True,
        clobber=False,
        keep_cache=False,
        verbose=False,
        create_delay=0.0,
        client=fake,
    )
    assert code == 0
    assert fake.created == []
    assert fake.updated == []
    assert fake.uploaded_files == []


def test_no_dry_run_requires_token(
    release_mod: ModuleType, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    rel = _make_gh_release(release_mod, "v0.228.0")
    fake = FakeGiteeClient()
    monkeypatch.setattr(release_mod, "fetch_github_releases", lambda _: [rel])
    monkeypatch.setattr(release_mod, "ensure_gitee_tags", lambda *a, **kw: [])

    code = release_mod.sync_gitee_releases(
        gh_repo="org/repo",
        gitee_repo="org/repo",
        gitee_remote="gitee",
        github_remote="github",
        cache_root=tmp_path / "cache",
        token=None,
        dry_run=False,
        clobber=False,
        keep_cache=False,
        verbose=False,
        create_delay=0.0,
        client=fake,
    )
    assert code == 2
    assert fake.created == []


def test_incremental_sync_demotes_previous_latest_skips_unchanged_and_uploads_new_latest(
    release_mod: ModuleType, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    cache_root = tmp_path / "cache"
    asset_dir = cache_root / "v0.229.0"
    asset_dir.mkdir(parents=True)
    app_zip = asset_dir / "app.zip"
    app_zip.write_bytes(b"hello")
    sha = hashlib.sha256(b"hello").hexdigest()
    sha_file = asset_dir / "app.zip.sha256"
    sha_file.write_bytes(f"{sha}  app.zip\n".encode())

    r_old = _make_gh_release(release_mod, "v0.225.0", body="Old notes")
    r_prev = _make_gh_release(release_mod, "v0.228.0", body="Prev latest notes")
    r_new = _make_gh_release(
        release_mod,
        "v0.229.0",
        body="Brand new notes",
        assets=(("app.zip", app_zip.stat().st_size), ("app.zip.sha256", sha_file.stat().st_size)),
    )

    old_expected_body = release_mod.build_gitee_body(r_old, is_latest=False)
    fake = FakeGiteeClient(
        releases={
            "v0.225.0": {
                "id": 10,
                "tag_name": "v0.225.0",
                "name": "Conflua v0.225.0",
                "body": old_expected_body,
                "prerelease": False,
                "assets": [
                    {
                        "name": "v0.225.0.zip",
                        "browser_download_url": "https://gitee.com/org/repo/archive/refs/tags/v0.225.0.zip",
                    }
                ],
            },
            "v0.228.0": {
                "id": 20,
                "tag_name": "v0.228.0",
                "name": "Conflua v0.228.0",
                "body": "Prev latest notes",
                "prerelease": False,
                "assets": [
                    {
                        "name": "old-app.zip",
                        "browser_download_url": "https://gitee.com/org/repo/releases/download/v0.228.0/old-app.zip",
                    }
                ],
            },
        },
        attach_files={
            20: [{"id": 201, "name": "old-app.zip", "size": 99}],
        },
    )

    monkeypatch.setattr(release_mod, "fetch_github_releases", lambda _: [r_old, r_prev, r_new])
    monkeypatch.setattr(release_mod, "ensure_gitee_tags", lambda *a, **kw: [])

    code = release_mod.sync_gitee_releases(
        gh_repo="org/repo",
        gitee_repo="org/repo",
        gitee_remote="gitee",
        github_remote="github",
        cache_root=cache_root,
        token="secret-token",
        dry_run=False,
        clobber=False,
        keep_cache=False,
        verbose=False,
        create_delay=0.0,
        client=fake,
    )
    assert code == 0
    assert 10 not in fake.list_attach_calls
    assert len(fake.updated) == 1
    assert fake.updated[0][0] == 20
    assert "https://github.com/org/repo/releases/tag/v0.228.0" in fake.updated[0][1]["body"]
    assert fake.deleted_files == [(20, 201)]
    assert [c["tag_name"] for c in fake.created] == ["v0.229.0"]
    assert fake.uploaded_files == [(101, "app.zip"), (101, "app.zip.sha256")]
    assert not cache_root.exists()


def test_repeat_run_clobber_overwrites_latest_body_and_assets(
    release_mod: ModuleType, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    rel = _make_gh_release(
        release_mod,
        "v0.228.0",
        body="Edited release notes",
        assets=(("app.zip", 5),),
    )
    fake = FakeGiteeClient(
        releases={
            "v0.228.0": {
                "id": 50,
                "tag_name": "v0.228.0",
                "name": "Conflua v0.228.0",
                "body": "Original notes",
                "prerelease": False,
                "assets": [
                    {
                        "name": "app.zip",
                        "browser_download_url": "https://gitee.com/org/repo/releases/download/v0.228.0/app.zip",
                    },
                    {
                        "name": "stale.zip",
                        "browser_download_url": "https://gitee.com/org/repo/releases/download/v0.228.0/stale.zip",
                    },
                ],
            }
        },
        attach_files={
            50: [
                {"id": 501, "name": "app.zip", "size": 5},
                {"id": 502, "name": "stale.zip", "size": 12},
            ]
        },
    )

    cache_root = tmp_path / "cache"
    asset_dir = cache_root / "v0.228.0"
    asset_dir.mkdir(parents=True)
    (asset_dir / "app.zip").write_bytes(b"hello")

    monkeypatch.setattr(release_mod, "fetch_github_releases", lambda _: [rel])
    monkeypatch.setattr(release_mod, "ensure_gitee_tags", lambda *a, **kw: [])

    code = release_mod.sync_gitee_releases(
        gh_repo="org/repo",
        gitee_repo="org/repo",
        gitee_remote="gitee",
        github_remote="github",
        cache_root=cache_root,
        token="secret-token",
        dry_run=False,
        clobber=True,
        keep_cache=True,
        verbose=False,
        create_delay=0.0,
        client=fake,
    )
    assert code == 0
    assert fake.updated == [
        (
            50,
            {
                "tag_name": "v0.228.0",
                "name": "Conflua v0.228.0",
                "body": "Edited release notes",
                "prerelease": False,
            },
        )
    ]
    assert fake.deleted_files == [(50, 502), (50, 501)]
    assert fake.uploaded_files == [(50, "app.zip")]
    assert cache_root.exists()


def test_click_subcommands_wire_flags_cleanly(
    release_mod: ModuleType, monkeypatch: pytest.MonkeyPatch
) -> None:
    draft_mock = Mock(return_value=0)
    release_mock = Mock(return_value=0)
    sync_mock = Mock(return_value=0)
    monkeypatch.setattr(release_mod, "run_github_draft", draft_mock)
    monkeypatch.setattr(release_mod, "run_github_release", release_mock)
    monkeypatch.setattr(release_mod, "resolve_repo_slug", lambda explicit, remote: f"org/{remote}")
    monkeypatch.setattr(release_mod, "resolve_token", lambda **kw: "tok")
    monkeypatch.setattr(release_mod, "sync_gitee_releases", sync_mock)

    runner = CliRunner()
    assert (
        runner.invoke(release_mod.cli, ["github", "draft", "--version", "0.229.0"]).exit_code == 0
    )
    assert draft_mock.call_args.kwargs["dry_run"] is True
    assert draft_mock.call_args.kwargs["explicit_version"] == "0.229.0"

    assert (
        runner.invoke(release_mod.cli, ["github", "draft", "--no-dry-run", "--no-tag"]).exit_code
        == 0
    )
    assert draft_mock.call_args.kwargs["dry_run"] is False
    assert draft_mock.call_args.kwargs["create_tag"] is False

    assert (
        runner.invoke(
            release_mod.cli, ["github", "release", "--tag", "v0.229.0", "--no-dry-run"]
        ).exit_code
        == 0
    )
    assert release_mock.call_args.kwargs["tag"] == "v0.229.0"
    assert release_mock.call_args.kwargs["dry_run"] is False

    assert runner.invoke(release_mod.cli, ["gitee", "--no-dry-run", "--clobber"]).exit_code == 0
    assert sync_mock.call_args.kwargs["dry_run"] is False
    assert sync_mock.call_args.kwargs["clobber"] is True


def test_click_gitee_subcommand_propagates_nonzero_exit_code(
    release_mod: ModuleType, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(release_mod, "resolve_repo_slug", lambda explicit, remote: f"org/{remote}")
    monkeypatch.setattr(release_mod, "resolve_token", lambda **kw: None)
    monkeypatch.setattr(release_mod, "sync_gitee_releases", lambda **kw: 2)

    runner = CliRunner()
    res = runner.invoke(release_mod.cli, ["gitee", "--no-dry-run"])
    assert res.exit_code == 2


def test_client_sanitizes_token(release_mod: ModuleType) -> None:
    client = release_mod.GiteeClient("org/repo", "super-secret-token")
    assert client.sanitize("failed with super-secret-token here") == "failed with *** here"


def test_version_bump_files_and_expected_assets_include_desktop_and_android(
    release_mod: ModuleType,
) -> None:
    assert "desktop/tauri.conf.json" in release_mod.VERSION_BUMP_FILES
    assert "desktop/Cargo.toml" in release_mod.VERSION_BUMP_FILES
    assert "Cargo.toml" in release_mod.VERSION_BUMP_FILES
    assert "Cargo.lock" in release_mod.VERSION_BUMP_FILES
    assert release_mod.expected_release_asset_names("v0.240.0") == (
        "conflua-0.240.0-windows-x64-setup.exe",
        "conflua-0.240.0-windows-x64-setup.exe.sha256",
        "conflua-0.240.0-windows-x64-setup.exe.sig",
        "latest.json",
        "latest.json.sha256",
        "conflua-0.240.0-windows-x64.zip",
        "conflua-0.240.0-windows-x64.zip.sha256",
        "conflua-0.240.0-macos-amd64.zip",
        "conflua-0.240.0-macos-amd64.zip.sha256",
        "conflua-0.240.0-macos-arm64.zip",
        "conflua-0.240.0-macos-arm64.zip.sha256",
        "conflua-0.240.0-android.apk",
        "conflua-0.240.0-android.apk.sha256",
    )


def test_read_package_version_uses_root_cargo_toml_without_python_package(
    release_mod: ModuleType, tmp_path: Path
) -> None:
    (tmp_path / "Cargo.toml").write_text(
        '[workspace]\nmembers = ["desktop"]\n\n[workspace.package]\nversion = "0.251.0"\n',
        encoding="utf-8",
    )
    assert not (tmp_path / "src/conflua/__init__.py").exists()
    assert release_mod.read_package_version(tmp_path) == "0.251.0"


def test_github_draft_stages_without_python_package_init(
    release_mod: ModuleType, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    for rel_path in release_mod.VERSION_BUMP_FILES:
        if rel_path == "src/conflua/__init__.py":
            continue
        full = tmp_path / rel_path
        full.parent.mkdir(parents=True, exist_ok=True)
        full.write_text("x", encoding="utf-8")

    commands: list[list[str]] = []

    def fake_run_cmd(args: Any, **kw: Any) -> subprocess.CompletedProcess[str]:
        cmd = list(args)
        commands.append(cmd)
        if cmd[:2] == ["git", "status"]:
            return _ok_proc("")
        if cmd[:2] == ["git", "rev-parse"]:
            return _ok_proc("develop\n")
        if cmd[:2] == ["git", "tag"] and cmd[2:3] == ["-l"]:
            return _ok_proc("")
        if cmd[:3] == ["git", "diff", "--cached"]:
            return _ok_proc("Cargo.toml\nCargo.lock\n")
        if len(cmd) >= 2 and str(cmd[1]).endswith("version_calc.py"):
            return _ok_proc("version: 0.252.0\nandroid_version_code: 252000\n")
        return _ok_proc()

    monkeypatch.setattr(release_mod, "run_cmd", fake_run_cmd)
    code = release_mod.run_github_draft(
        repo_root=tmp_path,
        explicit_version=None,
        dry_run=False,
        create_tag=False,
        github_remote="github",
        gitee_remote="gitee",
    )
    assert code == 0
    add_cmd = next(cmd for cmd in commands if cmd[:3] == ["git", "add", "--"])
    assert "Cargo.toml" in add_cmd
    assert "src/conflua/__init__.py" not in add_cmd
