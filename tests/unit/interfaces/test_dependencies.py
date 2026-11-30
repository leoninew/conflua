from types import SimpleNamespace
from unittest.mock import MagicMock, Mock

from starlette.requests import Request

from conflua.application.context.queries import ContextReader
from conflua.application.context.service import ContextService
from conflua.application.persistence import Repositories
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.interfaces.http.channels.dependencies import (
    get_channel_archive_service,
    get_channel_service,
)
from conflua.interfaces.http.dto import HttpDependencies, HttpLogging
from conflua.interfaces.http.persistence import (
    get_context_queries,
    get_context_service,
    get_global_scope,
    get_independent_scope,
    get_operation_guard,
    get_request_scope,
)
from conflua.interfaces.http.transactions import RequestTransaction


def test_providers_separate_request_transactions_from_rpc_scopes() -> None:
    transaction = Mock(spec=RequestTransaction)
    repos = Mock(spec=Repositories)
    request_scope = MagicMock(spec=RepositoryScope)
    request_scope.read.return_value.__enter__.return_value = repos
    independent_scope = MagicMock(spec=RepositoryScope)
    independent_scope.read.return_value.__enter__.return_value = repos
    guard = Mock(spec=OperationGuard)
    factory = Mock(return_value=request_scope)
    channel_factory = Mock()
    independent_channel_factory = Mock()
    dependencies = HttpDependencies(
        request_scope=factory,
        request_channel_service=channel_factory,
        independent_channel_service=independent_channel_factory,
        scope=independent_scope,
        guard=guard,
        session_driver=Mock(),
        queue_driver=Mock(),
        capability_driver=Mock(),
        logging=HttpLogging(0, "begin", "body", "end", "failed", "response"),
    )
    request = Request(
        {
            "type": "http",
            "headers": [],
            "app": SimpleNamespace(state=SimpleNamespace(http_dependencies=dependencies)),
            "state": {"database_transaction": transaction},
        }
    )

    assert get_request_scope(request) is request_scope
    assert get_channel_service(request) is channel_factory.return_value
    independent_request = Request({"type": "http", "app": request.app})
    assert (
        get_channel_archive_service(independent_request) is independent_channel_factory.return_value
    )
    channel_factory.assert_called_once_with(transaction)
    independent_channel_factory.assert_called_once_with()
    factory.assert_called_once_with(transaction)
    assert get_operation_guard(request) is guard
    assert get_global_scope(request) is independent_scope
    request.scope["path_params"] = {"channel_id": "channel-api"}
    assert get_independent_scope(request) is independent_scope
    context_service = get_context_service(request, request_scope)
    context_queries = get_context_queries(request, request_scope)
    assert (
        isinstance(context_service, ContextService) and context_service.channel_id == "channel-api"
    )
    assert (
        isinstance(context_queries, ContextReader) and context_queries.channel_id == "channel-api"
    )
    transaction.finish.assert_not_called()
