from __future__ import annotations

import logging
from collections.abc import Callable
from datetime import UTC, datetime, timedelta

from conflua.application.delivery.ports import DeliveryCoordinator, DeliveryDriver
from conflua.application.desktop.service import (
    DESKTOP_OFFLINE_PUBLICATION_PREFIX,
    discard_pending_exit_deliveries,
)
from conflua.application.dto.delivery import (
    ActivationWork,
    ClaimedDelivery,
    DeliveryOutcome,
    DirectReceipt,
    QueueHead,
    QueueRequest,
    SteerReceipt,
)
from conflua.application.errors.delivery import (
    ActivationRejectedError,
    InputHistoryUnavailableError,
    SubmissionDeferredError,
    SubmissionRejectedError,
    SubmissionUnknownError,
)
from conflua.application.images.message_text import ImageMessageText
from conflua.application.images.ports import ImageStore
from conflua.application.persistence import Repositories, enrich_messages, record_delivery_events
from conflua.application.transactions import RepositoryScope
from conflua.domain.rooms.delivery import (
    QUEUED_NOTE,
    REJECTED_SUBMISSION,
    UNCERTAIN_SUBMISSION,
    can_dispatch_delivery,
    prompt_accepted,
    queue_accepted,
    steer_accepted,
    submission_failed,
)
from conflua.domain.rooms.inline_skills import inline_skills, message_text
from conflua.domain.rooms.models import Channel, Delivery, Member, Room, SubmissionFailure
from conflua.domain.rooms.names import DEFAULT_NAME_MAX_LENGTH, format_member_reference

RETRY_BASE_SECONDS = 1
RETRY_MAX_SECONDS = 30


class DeliveryService(DeliveryCoordinator):
    def __init__(
        self,
        scope: RepositoryScope[Repositories],
        driver: DeliveryDriver,
        logger: logging.Logger,
        images: ImageStore | None = None,
        *,
        request_presence: Callable[[str], None] | None = None,
        name_max_length: int = DEFAULT_NAME_MAX_LENGTH,
        retry_base_seconds: int = RETRY_BASE_SECONDS,
        retry_max_seconds: int = RETRY_MAX_SECONDS,
    ) -> None:
        self.scope = scope
        self.driver = driver
        self.logger = logger
        self.images = images
        self.request_presence = request_presence
        self.name_max_length = name_max_length
        self._retry_base_seconds = retry_base_seconds
        self._retry_max_seconds = retry_max_seconds
        self.history_cursors: dict[str, str | None] = {}
        self.unavailable_history_sessions: set[str] = set()
        self.queue_cursors: dict[str, str | None] = {}
        self.unavailable_queue_sessions: set[str] = set()

    def recover(self) -> None:
        now = datetime.now(UTC)
        with self.scope.read() as repos:
            targets = repos.deliveries.recovery_channels(DESKTOP_OFFLINE_PUBLICATION_PREFIX)
        if not targets:
            return
        with self.scope.write() as repos:
            repos.channels.lock_many(targets)
            changed = repos.deliveries.interrupt_submitting(now)
            record_delivery_events(repos, changed)
            discarded = repos.deliveries.soft_delete_pending_by_publication_prefix(
                DESKTOP_OFFLINE_PUBLICATION_PREFIX, now
            )
            discard_pending_exit_deliveries(repos, discarded, now)

    def unconfirmed_inputs(self) -> dict[str, set[str]]:
        with self.scope.read() as repos:
            return repos.deliveries.unconfirmed_inputs()

    @staticmethod
    def _lookup_target(
        repos: Repositories,
        room_cache: dict[str, Room | None],
        channel_cache: dict[tuple[str, str], Channel | None],
        member_cache: dict[tuple[str, str, str], Member | None],
        room_id: str,
        channel_id: str,
        member_id: str,
    ) -> tuple[Room | None, Channel | None, Member | None]:
        if room_id not in room_cache:
            room_cache[room_id] = repos.rooms.find_room(room_id)
        room = room_cache[room_id]
        key = (room_id, channel_id)
        if key not in channel_cache:
            channel_cache[key] = (
                repos.channels.find_channel(room_id, channel_id, workspace_path=room.workspace_path)
                if room is not None
                else None
            )
        channel = channel_cache[key]
        mkey = (room_id, channel_id, member_id)
        if mkey not in member_cache:
            member_cache[mkey] = repos.members.get_member(room_id, channel_id, member_id)
        return room, channel, member_cache[mkey]

    def claim_delivery(
        self, excluded_sessions: frozenset[str] = frozenset()
    ) -> ClaimedDelivery | None:
        now = datetime.now(UTC)
        with self.scope.read() as repos:
            candidates = repos.deliveries.pending_candidates(excluded_sessions, now)
            room_cache: dict[str, Room | None] = {}
            channel_cache: dict[tuple[str, str], Channel | None] = {}
            member_cache: dict[tuple[str, str, str], Member | None] = {}
            blocked_sessions: set[str] = set()
            dispatchable: list[tuple[str, str, Delivery]] = []
            for room_id, channel_id, delivery, is_due in candidates:
                if delivery.target_session_id in blocked_sessions:
                    continue
                room, channel, member = self._lookup_target(
                    repos,
                    room_cache,
                    channel_cache,
                    member_cache,
                    room_id,
                    channel_id,
                    delivery.target_member_id,
                )
                if not can_dispatch_delivery(delivery, room=room, channel=channel, member=member):
                    continue
                if not is_due:
                    blocked_sessions.add(delivery.target_session_id)
                    continue
                dispatchable.append((room_id, channel_id, delivery))
        if not dispatchable:
            return None
        busy_sessions: set[str] = set()
        for room_id, channel_id, delivery in dispatchable:
            if delivery.target_session_id in busy_sessions:
                continue
            with self.scope.write() as repos:
                repos.channels.lock(room_id, channel_id)
                room, channel, member = self._lookup_target(
                    repos, {}, {}, {}, room_id, channel_id, delivery.target_member_id
                )
                if not can_dispatch_delivery(delivery, room=room, channel=channel, member=member):
                    continue
                if repos.deliveries.has_submitting_for_session(delivery.target_session_id):
                    busy_sessions.add(delivery.target_session_id)
                    continue
                assert room is not None and channel is not None and member is not None
                claimed = repos.deliveries.claim_pending(room_id, channel_id, delivery.id, now)
                if claimed is None:
                    continue
                claimed_delivery, attempt_count, message_id = claimed
                repos.events.append(
                    room_id, channel_id, "delivery", claimed_delivery.id, message_id=message_id
                )
                raw_message = repos.messages.message(room_id, channel_id, message_id)
                if raw_message is None:
                    continue
                enriched_message = enrich_messages(
                    repos, room_id, channel_id, [raw_message], include_deliveries=True
                )[0]
                working_path = repos.channels.working_path(
                    room_id, channel_id, workspace_path=room.workspace_path
                )
                reply_to_message_seq = (
                    repos.messages.message_seq(
                        room_id, channel_id, enriched_message.reply_to_message_id
                    )
                    if enriched_message.reply_to_message_id is not None
                    else None
                )
                return ClaimedDelivery(
                    room_id,
                    room,
                    enriched_message,
                    claimed_delivery,
                    channel_id,
                    working_path,
                    member.name,
                    attempt_count=attempt_count,
                    reply_to_message_seq=reply_to_message_seq,
                )
        return None

    def claim_activation_work(self, excluded_sessions: frozenset[str]) -> ActivationWork | None:
        now = datetime.now(UTC)
        with self.scope.read() as repos:
            candidates = repos.deliveries.queued_activation_candidates(excluded_sessions, now)
            room_cache: dict[str, Room | None] = {}
            channel_cache: dict[tuple[str, str], Channel | None] = {}
            member_cache: dict[tuple[str, str, str], Member | None] = {}
            dispatchable: list[tuple[str, str, Delivery]] = []
            for room_id, channel_id, delivery in candidates:
                room, channel, member = self._lookup_target(
                    repos,
                    room_cache,
                    channel_cache,
                    member_cache,
                    room_id,
                    channel_id,
                    delivery.target_member_id,
                )
                if not can_dispatch_delivery(delivery, room=room, channel=channel, member=member):
                    continue
                dispatchable.append((room_id, channel_id, delivery))
        if not dispatchable:
            return None
        busy_sessions: set[str] = set()
        for room_id, channel_id, delivery in dispatchable:
            if delivery.target_session_id in busy_sessions:
                continue
            with self.scope.write() as repos:
                repos.channels.lock(room_id, channel_id)
                room, channel, member = self._lookup_target(
                    repos, {}, {}, {}, room_id, channel_id, delivery.target_member_id
                )
                if not can_dispatch_delivery(delivery, room=room, channel=channel, member=member):
                    continue
                if repos.deliveries.has_submitting_for_session(delivery.target_session_id):
                    busy_sessions.add(delivery.target_session_id)
                    continue
                work = repos.deliveries.bump_activation_attempt(
                    room_id, channel_id, delivery.id, now + timedelta(seconds=2)
                )
                if work is not None:
                    return work
        return None

    def submit(self, work: ClaimedDelivery) -> DeliveryOutcome | None:
        try:
            with self.scope.read() as repos:
                room = repos.rooms.find_room(work.room_id)
                channel = (
                    repos.channels.find_channel(
                        work.room_id, work.channel_id, workspace_path=room.workspace_path
                    )
                    if room is not None
                    else None
                )
                available = room is not None and channel is not None
        except Exception:
            self.logger.exception("Unable to check delivery target delivery=%s", work.delivery.id)
            return self.complete(
                DeliveryOutcome(work, retry_reason="暂时无法读取投递目标，稍后重试")
            )
        if not available:
            delivery = submission_failed(
                work.delivery,
                SubmissionFailure("rejected", "投递目标频道当前不可用"),
                datetime.now(UTC),
            )
            return self.complete(DeliveryOutcome(work, delivery))
        try:
            request = self._request(work)
        except Exception:
            self.logger.exception("Unable to prepare delivery delivery=%s", work.delivery.id)
            delivery = submission_failed(
                work.delivery,
                SubmissionFailure("rejected", "无法准备消息内容，未提交外部输入"),
                datetime.now(UTC),
            )
            return self.complete(DeliveryOutcome(work, delivery))
        return self.complete(self._submit(work, request))

    def _request(self, work: ClaimedDelivery) -> QueueRequest:
        sender = format_member_reference(
            work.message.sender_name,
            work.message.sender_id,
            max_length=self.name_max_length,
        )
        recipient = format_member_reference(
            work.target_member_name,
            work.delivery.target_member_id,
            max_length=self.name_max_length,
        )
        text_output = ImageMessageText(
            self.images.for_channel(work.channel_id) if self.images else None, work.channel_id
        )
        body_template = text_output.text(work.room_id, work.message.content)
        content = message_text(body_template, work.message.capabilities)
        images = text_output.delivery_images(
            work.room_id,
            work.message.content,
            workspace_path=work.working_path,
        )
        metadata_line = (
            f"channelId:{work.channel_id} messageSeq:{work.message.seq} "
            f"sender:{sender} recipient:{recipient}"
        )
        if work.reply_to_message_seq is not None:
            metadata_line += f" referMessageSeq:{work.reply_to_message_seq}"
        text = f"{content}\n\n{metadata_line}" if content else metadata_line
        capability_skill_ids = {
            reference.id for reference in work.message.capabilities if reference.type == "skill"
        }
        inline_skill_ids = frozenset(
            reference.id
            for reference in inline_skills(body_template)
            if reference.id in capability_skill_ids
        )
        return QueueRequest(
            text,
            work.working_path,
            work.message.capabilities,
            images,
            body_template=body_template,
            metadata_line=metadata_line,
            inline_skill_ids=inline_skill_ids,
        )

    def _submit(self, work: ClaimedDelivery, request: QueueRequest) -> DeliveryOutcome:
        delivery = work.delivery
        try:
            receipt = self.driver.submit(
                delivery.target_session_id,
                delivery.client_message_id,
                request,
            )
            if isinstance(receipt, SteerReceipt):
                delivery = steer_accepted(delivery, receipt.turn_id, datetime.now(UTC))
            elif isinstance(receipt, DirectReceipt):
                delivery = prompt_accepted(
                    delivery,
                    receipt.item_id,
                    receipt.turn_id,
                    datetime.now(UTC),
                    note=receipt.note,
                )
            else:
                delivery = queue_accepted(delivery, receipt.id, receipt.metadata, datetime.now(UTC))
                if receipt.note:
                    delivery.note = receipt.note
        except SubmissionDeferredError as exc:
            self.logger.info("Submission deferred delivery=%s reason=%s", delivery.id, exc)
            return DeliveryOutcome(work, retry_reason=str(exc))
        except SubmissionRejectedError as exc:
            delivery = submission_failed(
                delivery,
                SubmissionFailure("rejected", str(exc) or REJECTED_SUBMISSION.error),
                datetime.now(UTC),
                exc.method,
            )
            self.logger.exception("Submission rejected delivery=%s", delivery.id)
        except SubmissionUnknownError as exc:
            delivery = submission_failed(
                delivery, UNCERTAIN_SUBMISSION, datetime.now(UTC), exc.method
            )
            self.logger.exception("Submission result unknown delivery=%s", delivery.id)
        except Exception:
            delivery = submission_failed(delivery, UNCERTAIN_SUBMISSION, datetime.now(UTC))
            self.logger.exception("Submission result unknown delivery=%s", delivery.id)
        return DeliveryOutcome(work, delivery)

    def complete(self, outcome: DeliveryOutcome) -> DeliveryOutcome | None:
        work = outcome.work
        delivery = outcome.delivery
        try:
            with self.scope.write() as repos:
                repos.channels.lock(work.room_id, work.channel_id)
                if delivery is None:
                    delay = min(
                        self._retry_max_seconds,
                        self._retry_base_seconds * 2 ** min(max(0, work.attempt_count - 1), 6),
                    )
                    changed = repos.deliveries.defer_delivery(
                        work,
                        outcome.retry_reason or "投递暂时不可用，稍后重试",
                        datetime.now(UTC) + timedelta(seconds=delay),
                    )
                    record_delivery_events(repos, changed)
                    return None
                changed = repos.deliveries.finish_delivery(work.room_id, work.channel_id, delivery)
                record_delivery_events(repos, changed)
                saved = len(changed) == 1
        except Exception:
            self.logger.exception("Unable to save delivery outcome delivery=%s", work.delivery.id)
            return outcome
        if saved and delivery.status == "queued" and delivery.submission_method == "queue":
            self.activate_after_submission(
                delivery.target_session_id,
                delivery.client_message_id,
                delivery.note,
                room_id=work.room_id,
                channel_id=work.channel_id,
            )
        elif (
            saved
            and delivery.status == "received"
            and delivery.submission_method == "prompt"
            and self.request_presence is not None
        ):
            try:
                self.request_presence(delivery.target_session_id)
            except Exception:
                self.logger.exception(
                    "Unable to request member presence session=%s", delivery.target_session_id
                )
        return None

    def _claim_activation_if_dispatchable(
        self,
        session_id: str,
        head: QueueHead,
        *,
        room_id: str | None = None,
        channel_id: str | None = None,
    ) -> bool:
        if room_id is not None and channel_id is not None:
            with self.scope.write() as repos:
                repos.channels.lock(room_id, channel_id)
                room = repos.rooms.find_room(room_id)
                channel = (
                    repos.channels.find_channel(
                        room_id, channel_id, workspace_path=room.workspace_path
                    )
                    if room is not None
                    else None
                )
                if room is None or channel is None or channel.status != "active":
                    return False
                changed = repos.deliveries.claim_activation(room_id, channel_id, session_id, head)
                record_delivery_events(repos, changed)
                return len(changed) == 1
        matched: tuple[str, str, Delivery] | None = None
        with self.scope.read() as repos:
            candidates = repos.deliveries.queued_activation_candidates(
                frozenset(), datetime.max.replace(tzinfo=UTC)
            )
            for cand_room_id, cand_channel_id, cand_delivery in candidates:
                if (
                    cand_delivery.target_session_id == session_id
                    and cand_delivery.queued_submission_id == head.id
                    and cand_delivery.client_message_id == head.client_message_id
                ):
                    matched = (cand_room_id, cand_channel_id, cand_delivery)
                    break
        if matched is None:
            return False
        cand_room_id, cand_channel_id, cand_delivery = matched
        with self.scope.write() as repos:
            repos.channels.lock(cand_room_id, cand_channel_id)
            room = repos.rooms.find_room(cand_room_id)
            channel = (
                repos.channels.find_channel(
                    cand_room_id, cand_channel_id, workspace_path=room.workspace_path
                )
                if room is not None
                else None
            )
            member = repos.members.get_member(
                cand_room_id, cand_channel_id, cand_delivery.target_member_id
            )
            if not can_dispatch_delivery(cand_delivery, room=room, channel=channel, member=member):
                return False
            changed = repos.deliveries.claim_activation(
                cand_room_id, cand_channel_id, session_id, head
            )
            record_delivery_events(repos, changed)
            return len(changed) == 1

    def _write_note(self, session_id: str, client_message_id: str, note: str) -> None:
        with self.scope.read() as repos:
            targets = repos.deliveries.channels_by_client_messages(session_id, (client_message_id,))
        if not targets:
            return
        with self.scope.write() as repos:
            repos.channels.lock_many(targets)
            changed = repos.deliveries.delivery_note(session_id, client_message_id, note)
            record_delivery_events(repos, changed)

    def activate_after_submission(
        self,
        session_id: str,
        client_message_id: str,
        submission_note: str | None = None,
        expected_head: QueueHead | None = None,
        *,
        room_id: str | None = None,
        channel_id: str | None = None,
    ) -> None:
        """Start a saved FIFO head only after its one-time activation claim."""
        if self.driver.external_queue(session_id) is None:
            return
        prefix = f"{submission_note}；" if submission_note else ""
        try:
            head = self.driver.activation_candidate(session_id)
            if head is None or (expected_head is not None and head != expected_head):
                self._write_note(session_id, client_message_id, submission_note or QUEUED_NOTE)
                return
            if not self._claim_activation_if_dispatchable(
                session_id, head, room_id=room_id, channel_id=channel_id
            ):
                self._write_note(session_id, client_message_id, submission_note or QUEUED_NOTE)
                return
            self.driver.activate(session_id, head.id)
            self._write_note(
                session_id,
                head.client_message_id or client_message_id,
                prefix + "已请求启动原队列首项，等待接收确认",
            )
        except ActivationRejectedError:
            self._write_note(
                session_id,
                client_message_id,
                prefix + "已入队；启动请求未被接受，继续核验原会话输入",
            )
            self.logger.info("Queue activation rejected session=%s", session_id)
        except Exception:
            self._write_note(
                session_id,
                client_message_id,
                prefix + "已入队；无法确认队列启动结果，不重复启动或提交",
            )
            self.logger.exception("Queue activation outcome unknown session=%s", session_id)

    def check_activation(self, work: ActivationWork) -> None:
        self.activate_after_submission(
            work.session_id,
            work.client_message_id,
            expected_head=QueueHead(work.queued_submission_id, work.client_message_id),
        )

    def observe(self, session_id: str, client_message_ids: set[str]) -> None:
        if self.driver.external_queue(session_id) is None:
            return
        self._observe_queue(session_id, client_message_ids)
        confirmed = False
        try:
            latest = self.driver.read_input_page(session_id)
            inputs = list(latest.inputs)
            cursor = self.history_cursors.get(session_id)
            if cursor is not None:
                older = self.driver.read_input_page(session_id, cursor)
                inputs.extend(older.inputs)
                self.history_cursors[session_id] = older.next_cursor
            else:
                self.history_cursors[session_id] = latest.next_cursor
            self.unavailable_history_sessions.discard(session_id)
            matching = [
                received for received in inputs if received.client_message_id in client_message_ids
            ]
            if matching:
                with self.scope.read() as repos:
                    targets = repos.deliveries.channels_by_client_messages(
                        session_id, [item.client_message_id for item in matching]
                    )
                if targets:
                    with self.scope.write() as repos:
                        repos.channels.lock_many(targets)
                        for received in matching:
                            changed = repos.deliveries.confirm_input(session_id, received)
                            record_delivery_events(repos, changed)
                            if changed:
                                confirmed = True
        except InputHistoryUnavailableError as exc:
            if session_id not in self.unavailable_history_sessions:
                self.logger.info(
                    "Input receipt observation unavailable session=%s reason=%s", session_id, exc
                )
                self.unavailable_history_sessions.add(session_id)
        except Exception as exc:
            if session_id not in self.unavailable_history_sessions:
                self.logger.warning(
                    "Input receipt observation unavailable session=%s reason=%s",
                    session_id,
                    exc,
                )
                self.unavailable_history_sessions.add(session_id)

        if confirmed and self.request_presence is not None:
            try:
                self.request_presence(session_id)
            except Exception:
                self.logger.exception("Unable to request member presence session=%s", session_id)

    def _observe_queue(self, session_id: str, client_message_ids: set[str]) -> None:
        try:
            latest = self.driver.read_queue_page(session_id)
            inputs = list(latest.inputs)
            cursor = self.queue_cursors.get(session_id)
            if cursor is not None:
                older = self.driver.read_queue_page(session_id, cursor)
                inputs.extend(older.inputs)
                self.queue_cursors[session_id] = older.next_cursor
            else:
                self.queue_cursors[session_id] = latest.next_cursor
            self.unavailable_queue_sessions.discard(session_id)
            matching = [
                queued for queued in inputs if queued.client_message_id in client_message_ids
            ]
            if matching:
                with self.scope.read() as repos:
                    targets = repos.deliveries.channels_by_client_messages(
                        session_id, [item.client_message_id for item in matching]
                    )
                if targets:
                    with self.scope.write() as repos:
                        repos.channels.lock_many(targets)
                        for queued in matching:
                            changed = repos.deliveries.confirm_queue(
                                session_id, queued.client_message_id, queued.receipt
                            )
                            record_delivery_events(repos, changed)
        except Exception as exc:
            if session_id not in self.unavailable_queue_sessions:
                self.logger.warning(
                    "Queue receipt observation unavailable session=%s reason=%s", session_id, exc
                )
                self.unavailable_queue_sessions.add(session_id)
