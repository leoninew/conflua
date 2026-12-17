import pytest

from conflua.domain.rooms.repository import normalize_repository_url


@pytest.mark.parametrize(
    ("raw", "expected"),
    [
        ("git@github.com:Preflite/Conflua.git", "github.com/preflite/conflua"),
        ("git@github.com:preflite/conflua", "github.com/preflite/conflua"),
        ("github.com:Preflite/Conflua.GIT", "github.com/preflite/conflua"),
        ("deploy:secret@github.com:Preflite/Conflua.git", "github.com/preflite/conflua"),
        ("ssh://git@github.com/preflite/conflua.git", "github.com/preflite/conflua"),
        ("ssh://git@github.com:22/Preflite/Conflua.git/", "github.com/preflite/conflua"),
        ("http://github.com:80/preflite/conflua.git", "github.com/preflite/conflua"),
        ("https://github.com/preflite/conflua.git", "github.com/preflite/conflua"),
        ("https://GitHub.COM:443/Preflite/Conflua.GIT/", "github.com/preflite/conflua"),
        ("HTTPS://GITHUB.COM./Preflite//Conflua.git/", "github.com/preflite/conflua"),
        ("git://github.com:9418/preflite/conflua.git", "github.com/preflite/conflua"),
        (
            "https://user:ghp_secretToken123@github.com/Preflite/Conflua.git?ref=main#readme",
            "github.com/preflite/conflua",
        ),
        (
            "https://oauth2:glpat-xyz@gitlab.example.com:8443/Group/SubGroup/App.git/",
            "gitlab.example.com:8443/group/subgroup/app",
        ),
        (
            "ssh://git@gitlab.company.com:2222/team/sub/repo.git",
            "gitlab.company.com:2222/team/sub/repo",
        ),
        (
            "http://git.local:8080/org//repo.git",
            "git.local:8080/org/repo",
        ),
        (
            "https://[::1]:8443/Owner/Repo.git",
            "[::1]:8443/owner/repo",
        ),
        (
            "ssh://git@[2001:DB8::1]:22/Owner/Repo.git",
            "[2001:db8::1]/owner/repo",
        ),
        (
            "git@[2001:DB8::1]:Owner/Repo.git",
            "[2001:db8::1]/owner/repo",
        ),
        (
            "  https://github.com/preflite/conflua.git  \n",
            "github.com/preflite/conflua",
        ),
    ],
)
def test_normalize_repository_url_valid_inputs(raw: str, expected: str) -> None:
    result = normalize_repository_url(raw)
    assert result == expected
    assert "secret" not in (result or "")
    assert "glpat" not in (result or "")


@pytest.mark.parametrize(
    "raw",
    [
        "",
        "   ",
        "\t\n",
        "https://github.com/preflite/conflua\x00.git",
        "https://github.com/preflite/my repo.git",
        "file:///Users/me/conflua.git",
        "FILE:///C:/Work/conflua",
        r"C:\Users\me\conflua",
        "C:/Users/me/conflua",
        "C:conflua",
        r"\\server\share\conflua",
        "/var/git/conflua.git",
        "./conflua",
        "../conflua",
        "~/conflua",
        ".",
        "..",
        "~",
        "ftp://github.com/preflite/conflua.git",
        "rsync://github.com/preflite/conflua.git",
        "https://github.com/",
        "https://github.com/.git",
        "https://github.com/preflite/../other.git",
        "git@github.com:preflite/../other.git",
        "https://github.com:0/preflite/conflua.git",
        "https://github.com:99999/preflite/conflua.git",
        "https://github.com:abc/preflite/conflua.git",
        "https://github.com:/preflite/conflua.git",
        "github.com:443/preflite/conflua.git",
        "github.com:8080/preflite/conflua.git",
        "git@github.com:2222/preflite/conflua.git",
        "http:github.com/preflite/conflua.git",
        "https://[fe80::1%eth0]/preflite/conflua.git",
        "https://..github.com/preflite/conflua.git",
    ],
)
def test_normalize_repository_url_rejects_invalid_and_local_inputs(raw: str) -> None:
    assert normalize_repository_url(raw) is None
