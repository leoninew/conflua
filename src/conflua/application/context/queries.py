from conflua.application.context.ports import ContextReadRepository
from conflua.application.dto.context import MemberCatalog
from conflua.application.transactions import RepositoryScope


class ContextReader:
    def __init__(self, repositories: RepositoryScope[ContextReadRepository]) -> None:
        self.repositories = repositories

    def catalog(self, room_id: str, member_id: str) -> MemberCatalog:
        with self.repositories.read() as repository:
            return repository.catalog(room_id, member_id)
