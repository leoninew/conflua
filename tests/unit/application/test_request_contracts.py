import pytest
from pydantic import ValidationError

from conflua.application.dto.messages import CreateMessage


@pytest.mark.parametrize(
    ("payload", "error"),
    [
        ({"content": "   ", "mentionedMemberIds": ["frontend-worker"]}, "content cannot be blank"),
        (
            {"content": "必须选择投递目标", "mentionedMemberIds": []},
            "requires a directly mentioned member",
        ),
    ],
)
def test_message_requires_content_and_targets(payload: dict[str, object], error: str) -> None:
    with pytest.raises(ValidationError, match=error):
        CreateMessage.model_validate({"publicationId": "invalid", **payload})


@pytest.mark.parametrize(
    "capability",
    [
        {"type": "unknown", "id": "example", "name": "Example"},
        {"type": "skill", "id": "C:/private/SKILL.md", "name": "Example"},
        {"type": "mcp_server", "id": "example", "name": "Example", "token": "secret"},
        {"type": "skill", "id": "example", "name": "Example", "path": "C:/private"},
        {"type": "skill", "id": "example", "name": "   "},
    ],
)
def test_capability_references_reject_unknown_types_native_paths_and_unowned_fields(
    capability: dict[str, object],
) -> None:
    with pytest.raises(ValidationError):
        CreateMessage.model_validate(
            {
                "publicationId": "invalid-capability",
                "content": "Message",
                "mentionedMemberIds": ["user"],
                "capabilities": [capability],
            }
        )


def test_inline_skill_requires_a_selected_identity_and_nonempty_body() -> None:
    payload = {
        "publicationId": "inline-skills",
        "content": "请用 [check](skill:skill-check) 检查",
        "mentionedMemberIds": ["user"],
        "capabilities": [{"type": "skill", "id": "skill-check", "name": "dev-check"}],
    }
    assert CreateMessage.model_validate(payload).content == payload["content"]
    with pytest.raises(ValidationError, match="matching capability"):
        CreateMessage.model_validate({**payload, "capabilities": []})
    skill_only = CreateMessage.model_validate({**payload, "content": "[check](skill:skill-check)"})
    assert skill_only.capabilities[0].id == "skill-check"
    with pytest.raises(ValidationError, match="content cannot be blank"):
        CreateMessage.model_validate({**payload, "content": "   "})
