"""Create one Conflua Flow Markdown document from a stage template."""

from __future__ import annotations

import argparse
import re
from datetime import datetime
from pathlib import Path

STAGES = ("intent", "plan", "verification", "task")
SLUG_PATTERN = r"[a-z0-9]+(?:-[a-z0-9]+)*"
TEMPLATE_DIR = Path(__file__).resolve().parent.parent / "template"


def feature_id(value: str) -> str:
    match = re.fullmatch(rf"([0-9]{{8}})-({SLUG_PATTERN})", value)
    if match:
        try:
            datetime.strptime(match[1], "%Y%m%d")
        except ValueError as error:
            raise argparse.ArgumentTypeError("feature ID must start with a valid date") from error
        return value
    raise argparse.ArgumentTypeError("expected YYYYMMDD-feature-slug")


def create_document(
    project: Path,
    relative_path: Path,
    template: Path,
    fields: dict[str, str],
) -> None:
    project = project.resolve(strict=True)
    if not project.is_dir():
        raise NotADirectoryError(project)
    target = project / relative_path
    if not target.parent.resolve().is_relative_to(project):
        raise ValueError(f"document directory is outside the project: {target.parent}")

    if target.is_file():
        print(f"Kept existing document: {target}")
        return

    content = template.read_text(encoding="utf-8")
    for placeholder, value in fields.items():
        content = content.replace(f"<{placeholder}>", value)
    content = content.replace("<yyyy-MM-dd HH:mm:ss>", datetime.now().strftime("%Y-%m-%d %H:%M:%S"))

    target.parent.mkdir(parents=True, exist_ok=True)
    try:
        output = target.open("x", encoding="utf-8", newline="\n")
    except FileExistsError:
        if not target.is_file():
            raise
        print(f"Kept existing document: {target}")
        return

    try:
        with output:
            output.write(content)
    except OSError:
        target.unlink(missing_ok=True)
        raise
    print(f"Created document: {target}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", choices=STAGES)
    parser.add_argument("feature", type=feature_id, help="YYYYMMDD-feature-slug")
    parser.add_argument(
        "--project", type=Path, default=Path.cwd(), help="project root (default: cwd)"
    )
    parser.add_argument("--template", type=Path, help="path to a custom stage template")
    parser.add_argument("--task-id", help="alphanumeric task ID, such as T01")
    parser.add_argument("--topic", help="task topic slug, such as export-worker")
    args = parser.parse_args()

    folder = Path("docs", args.stage)
    fields = {"feature": args.feature.split("-", 1)[1]}
    if args.stage == "task":
        if not re.fullmatch(r"[a-zA-Z0-9]+", args.task_id or ""):
            parser.error("task requires an alphanumeric --task-id")
        if not re.fullmatch(SLUG_PATTERN, args.topic or ""):
            parser.error("task requires a lowercase --topic slug")
        relative_path = folder / args.feature / f"{args.task_id}-{args.topic}.md"
        fields.update({"task-id": args.task_id, "topic": args.topic})
    else:
        if args.task_id is not None or args.topic is not None:
            parser.error("--task-id and --topic are only available for task")
        relative_path = folder / f"{args.feature}.md"

    try:
        template = args.template or TEMPLATE_DIR / f"{args.stage}.md"
        create_document(args.project, relative_path, template, fields)
    except (OSError, ValueError) as error:
        parser.exit(1, f"{parser.prog}: {error}\n")


if __name__ == "__main__":
    main()
