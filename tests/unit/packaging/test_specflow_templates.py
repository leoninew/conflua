import subprocess
import sys
from datetime import datetime
from pathlib import Path
from shutil import copytree

import pytest

FEATURE_ID = "20261201-report-export"


@pytest.fixture
def installed_skill(tmp_path: Path) -> Path:
    source = Path(__file__).resolve().parents[3] / "plugins/conflua/skills/specflow"
    installed = tmp_path / "installed plugin/skills/specflow"
    copytree(source, installed)
    return installed


def run_generator(skill: Path, cwd: Path, *args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(skill / "scripts/create_document.py"), *args],
        cwd=cwd,
        capture_output=True,
        text=True,
        check=False,
    )


@pytest.mark.parametrize(
    ("stage", "task_args", "expected_path", "expected_title"),
    [
        ("intent", [], f"docs/intent/{FEATURE_ID}.md", "# Intent / 意图：report-export"),
        ("plan", [], f"docs/plan/{FEATURE_ID}.md", "# Plan / 计划：report-export"),
        (
            "verification",
            [],
            f"docs/verification/{FEATURE_ID}.md",
            "# Verification / 验证：report-export",
        ),
        (
            "task",
            ["--task-id", "T01", "--topic", "export-worker"],
            f"docs/task/{FEATURE_ID}/T01-export-worker.md",
            "# Task / 子任务 T01：export-worker",
        ),
    ],
)
def test_installed_skill_creates_only_requested_document(
    installed_skill: Path,
    tmp_path: Path,
    stage: str,
    task_args: list[str],
    expected_path: str,
    expected_title: str,
) -> None:
    project = tmp_path / "project with spaces"
    project.mkdir()

    result = run_generator(
        installed_skill, tmp_path, stage, FEATURE_ID, "--project", str(project), *task_args
    )

    assert result.returncode == 0, result.stderr
    document = project / expected_path
    assert list(project.iterdir()) == [project / "docs"]
    assert [path for path in project.rglob("*") if path.is_file()] == [document]
    title, blank, timestamp, body = document.read_text(encoding="utf-8").split("\n", 3)
    assert title == expected_title
    assert blank == ""
    time_prefix = "最后修改时间: "
    assert timestamp.startswith(time_prefix)
    datetime.strptime(timestamp.removeprefix(time_prefix), "%Y-%m-%d %H:%M:%S")
    template = (installed_skill / "template" / f"{stage}.md").read_text(encoding="utf-8")
    template_body = template.split("\n", 3)[3]
    assert body == template_body


def test_rerun_in_project_preserves_edited_document(installed_skill: Path, tmp_path: Path) -> None:
    project = tmp_path / "project"
    project.mkdir()
    result = run_generator(installed_skill, project, "plan", FEATURE_ID)
    assert result.returncode == 0, result.stderr
    document = project / "docs/plan" / f"{FEATURE_ID}.md"
    document.write_bytes(b"# Edited plan\r\n\r\nAccepted\r\n")

    result = run_generator(installed_skill, project, "plan", FEATURE_ID)

    assert result.returncode == 0, result.stderr
    assert "Kept existing document" in result.stdout
    assert document.read_bytes() == b"# Edited plan\r\n\r\nAccepted\r\n"


def test_renders_explicit_custom_template(installed_skill: Path, tmp_path: Path) -> None:
    template = tmp_path / "custom intent.md"
    template.write_text(
        "# Custom intent: <feature>\n\n最后修改时间: <yyyy-MM-dd HH:mm:ss>\n\nDraft\n\n<正文>\n",
        encoding="utf-8",
    )

    result = run_generator(
        installed_skill, tmp_path, "intent", FEATURE_ID, "--template", template.name
    )

    assert result.returncode == 0, result.stderr
    output = (tmp_path / "docs/intent" / f"{FEATURE_ID}.md").read_text(encoding="utf-8")
    assert output.startswith("# Custom intent: report-export\n")
    assert output.endswith("\nDraft\n\n<正文>\n")


def test_missing_stage_template_fails_without_creating_document(
    installed_skill: Path, tmp_path: Path
) -> None:
    (installed_skill / "template/verification.md").unlink()
    project = tmp_path / "project"
    project.mkdir()

    result = run_generator(installed_skill, project, "verification", FEATURE_ID)

    assert result.returncode != 0
    assert "verification.md" in result.stderr
    assert not list(project.iterdir())
    assert run_generator(installed_skill, project, "intent", FEATURE_ID).returncode == 0


@pytest.mark.parametrize(
    ("args", "error"),
    [
        (["handoff", FEATURE_ID], "invalid choice"),
        (["intent", "20261201-../export"], "expected YYYYMMDD-feature-slug"),
        (["plan", "20260230-report-export"], "valid date"),
        (["plan", FEATURE_ID, "--task-id", "T01"], "only available for task"),
        (["task", FEATURE_ID], "requires an alphanumeric --task-id"),
        (["task", FEATURE_ID, "--task-id", "T01"], "requires a lowercase --topic slug"),
        (
            ["task", FEATURE_ID, "--task-id", "T01", "--topic", "..\\export"],
            "requires a lowercase --topic slug",
        ),
    ],
)
def test_invalid_input_creates_no_files(
    installed_skill: Path, tmp_path: Path, args: list[str], error: str
) -> None:
    project = tmp_path / "project"
    project.mkdir()

    result = run_generator(installed_skill, project, *args)

    assert result.returncode != 0
    assert error in result.stderr
    assert not list(project.iterdir())
