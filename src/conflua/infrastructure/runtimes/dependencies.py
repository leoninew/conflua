from collections.abc import Callable, Mapping, Sequence

from conflua.application.runtimes.ports import AgentRuntimeAdapter
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.runtimes.router import RuntimeRouter as RuntimeRouter

__all__ = ["RuntimeRouter", "create_runtime_router"]


def create_runtime_router(
    adapters: Mapping[AgentRuntime, AgentRuntimeAdapter],
    *,
    default_runtime: AgentRuntime = "codex",
    runtime_lookup: Callable[[str], AgentRuntime | None] | None = None,
    batch_runtime_lookup: Callable[[Sequence[str]], dict[str, AgentRuntime]] | None = None,
) -> RuntimeRouter:
    return RuntimeRouter(
        adapters,
        default_runtime=default_runtime,
        runtime_lookup=runtime_lookup,
        batch_runtime_lookup=batch_runtime_lookup,
    )
