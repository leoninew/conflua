from datetime import UTC, datetime

from conflua.domain.rooms.models.tasks import Task
from conflua.domain.rooms.tasks import validate_task_graph


def test_task_tree_accepts_a_diamond_with_ordered_shared_prerequisites() -> None:
    now = datetime(2026, 12, 2, tzinfo=UTC)
    root = Task(
        id="root",
        room_id="room",
        channel_id="main",
        seq=1,
        title="  Plan  ",
        created_at=now,
        updated_at=now,
    )
    left = root.model_copy(
        update={"id": "left", "seq": 2, "parent_task_id": root.id, "depends_on_task_ids": [root.id]}
    )
    right = left.model_copy(update={"id": "right", "seq": 3})
    leaf = Task.model_validate(
        {
            **root.model_dump(),
            "id": "leaf",
            "seq": 4,
            "parent_task_id": left.id,
            "depends_on_task_ids": [right.id, left.id, right.id],
        }
    )

    validate_task_graph([root, left, right], leaf)
    assert root.title == "Plan" and root.status == "todo"
    assert leaf.depends_on_task_ids == [right.id, left.id]
    moved = leaf.model_copy(update={"parent_task_id": right.id, "depends_on_task_ids": [left.id]})
    validate_task_graph([root, left, right, leaf], moved)
    assert leaf.parent_task_id == left.id


def test_task_description_and_note_normalize_blank_text_while_preserving_multiline() -> None:
    now = datetime(2026, 12, 2, tzinfo=UTC)
    blank = Task(
        id="blank",
        room_id="room",
        channel_id="main",
        seq=1,
        title="Blank fields",
        description="",
        note="   \n\t  ",
        created_at=now,
        updated_at=now,
    )
    assert blank.description is None and blank.note is None

    multiline_description = "  第一行\n\t第二行保留缩进  "
    multiline_note = "  说明一\n说明二  "
    formatted = blank.model_validate(
        {
            **blank.model_dump(),
            "description": multiline_description,
            "note": multiline_note,
        }
    )
    assert formatted.description == multiline_description
    assert formatted.note == multiline_note
