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
