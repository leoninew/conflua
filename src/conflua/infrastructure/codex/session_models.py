from typing import Any, Protocol

from conflua.application.dto.members import SessionInfo
from conflua.application.dto.session_models import SessionModelCatalog, SessionModelOption
from conflua.infrastructure.codex.models import CodexModel, ModelPage


class ModelRpc(Protocol):
    def call(self, method: str, params: dict[str, Any]) -> dict[str, Any]: ...


def read_models(rpc: ModelRpc, provider: str | None = None) -> list[CodexModel]:
    models: list[CodexModel] = []
    cursor: str | None = None
    seen_cursors: set[str] = set()
    identifiers: set[str] = set()
    model_names: set[str] = set()
    while True:
        params: dict[str, Any] = {"includeHidden": False, "limit": 100, "cursor": cursor}
        if provider is not None:
            params["modelProvider"] = provider
        page = ModelPage.model_validate(rpc.call("model/list", params))
        for model in page.data:
            if model.hidden:
                continue
            efforts = {option.reasoning_effort for option in model.supported_reasoning_efforts}
            if (
                model.id in identifiers
                or model.model in model_names
                or (efforts and model.default_reasoning_effort not in efforts)
            ):
                raise ValueError("Invalid Codex model catalog")
            identifiers.add(model.id)
            model_names.add(model.model)
            models.append(model)
        cursor = page.next_cursor
        if cursor is None:
            return models
        if not cursor or cursor in seen_cursors:
            raise ValueError("Invalid Codex model pagination cursor")
        seen_cursors.add(cursor)


def public_catalog(session: SessionInfo, models: list[CodexModel]) -> SessionModelCatalog:
    return SessionModelCatalog(
        session_id=session.id,
        provider=session.provider,
        current_model=session.model,
        current_reasoning_effort=session.reasoning_effort,
        models=public_options(models),
    )


def public_options(models: list[CodexModel]) -> list[SessionModelOption]:
    return [
        SessionModelOption(
            id=model.id,
            model=model.model,
            display_name=model.display_name,
            description=model.description,
            default_reasoning_effort=model.default_reasoning_effort,
            supported_reasoning_efforts=[
                option.reasoning_effort for option in model.supported_reasoning_efforts
            ],
        )
        for model in models
    ]
