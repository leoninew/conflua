from sqlalchemy.orm import Session

from conflua.infrastructure.persistence.repositories.channels import SQLAlchemyChannelRepository
from conflua.infrastructure.persistence.repositories.context import SQLAlchemyContextRepository
from conflua.infrastructure.persistence.repositories.deliveries import SQLAlchemyDeliveryRepository
from conflua.infrastructure.persistence.repositories.events import SQLAlchemyEventRepository
from conflua.infrastructure.persistence.repositories.groups import SQLAlchemyGroupRepository
from conflua.infrastructure.persistence.repositories.members import SQLAlchemyMemberRepository
from conflua.infrastructure.persistence.repositories.messages import SQLAlchemyMessageRepository
from conflua.infrastructure.persistence.repositories.rooms import SQLAlchemyRoomRepository
from conflua.infrastructure.persistence.repositories.tasks import SQLAlchemyTaskRepository


class SQLAlchemyRepositories:
    """Session-scoped registry of single-responsibility SQLAlchemy repositories."""

    def __init__(self, session: Session) -> None:
        self.rooms = SQLAlchemyRoomRepository(session)
        self.channels = SQLAlchemyChannelRepository(session)
        self.groups = SQLAlchemyGroupRepository(session)
        self.members = SQLAlchemyMemberRepository(session)
        self.messages = SQLAlchemyMessageRepository(session)
        self.deliveries = SQLAlchemyDeliveryRepository(session)
        self.events = SQLAlchemyEventRepository(session)
        self.context = SQLAlchemyContextRepository(session)
        self.tasks = SQLAlchemyTaskRepository(session)


__all__ = [
    "SQLAlchemyChannelRepository",
    "SQLAlchemyContextRepository",
    "SQLAlchemyDeliveryRepository",
    "SQLAlchemyEventRepository",
    "SQLAlchemyGroupRepository",
    "SQLAlchemyMemberRepository",
    "SQLAlchemyMessageRepository",
    "SQLAlchemyRepositories",
    "SQLAlchemyRoomRepository",
    "SQLAlchemyTaskRepository",
]
