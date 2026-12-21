import threading
from types import SimpleNamespace

import pytest
from tsidpy import TSID, tsid

from conflua.domain.identifiers import (
    TsidSource,
    configure_tsid_node,
    current_tsid_node,
    is_tsid,
    new_tsid,
    require_tsid,
)


def test_canonical_tsid_vectors_cover_the_sqlite_schema_range() -> None:
    vectors = {"0000000000000": 0, "0C04Q2BR40003": 432511671823499267, "7ZZZZZZZZZZZZ": 2**63 - 1}
    for encoded, number in vectors.items():
        assert require_tsid(encoded) == encoded
        assert str(TSID(number)) == encoded


def test_tsid_sources_issue_ordered_unique_ids_at_a_fixed_time(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(tsid, "time", SimpleNamespace(time=lambda: 1_800_000_000.0))
    sources = (TsidSource(node=0), TsidSource(node=1))
    first, second = ([source.next() for _ in range(4096)] for source in sources)

    assert first == sorted(set(first))
    assert second == sorted(set(second))
    assert len(set(first + second)) == len(first) + len(second)


@pytest.mark.parametrize(
    "value",
    ["8000000000000", "FZZZZZZZZZZZZ", "000000000000O", "000000000000a", "000000000000\n"],
)
def test_tsid_rejects_overflow_and_noncanonical_encodings(value: str) -> None:
    assert not is_tsid(value)
    with pytest.raises(ValueError):
        require_tsid(value)


def _extract_tsid_node(encoded: str) -> int:
    return (TSID.from_string(encoded).number >> 12) & 0x3FF


@pytest.mark.parametrize("node", [0, 17, 512, 1023])
def test_configure_tsid_node_updates_default_new_tsid_and_restores_default(node: int) -> None:
    assert current_tsid_node() == 0
    try:
        configure_tsid_node(node)
        assert current_tsid_node() == node
        generated = new_tsid()
        assert is_tsid(generated)
        assert _extract_tsid_node(generated) == node
    finally:
        configure_tsid_node(0)
    assert current_tsid_node() == 0


@pytest.mark.parametrize("invalid_node", [-1, 1024, True])
def test_configure_tsid_node_rejects_invalid_values_without_mutating_state(
    invalid_node: int,
) -> None:
    try:
        configure_tsid_node(12)
        with pytest.raises(ValueError, match="TSID node must be between 0 and 1023"):
            configure_tsid_node(invalid_node)
        assert current_tsid_node() == 12
    finally:
        configure_tsid_node(0)


def test_configure_tsid_node_is_thread_safe_under_concurrent_reconfiguration() -> None:
    stop = threading.Event()
    errors: list[BaseException] = []
    observed_nodes: set[int] = set()
    lock = threading.Lock()

    def reconfigure() -> None:
        try:
            for index in range(200):
                configure_tsid_node(1 if index % 2 == 0 else 2)
        except BaseException as exc:  # pragma: no cover - surfaced by assertion below
            errors.append(exc)
        finally:
            stop.set()

    def produce() -> None:
        try:
            while not stop.is_set():
                node = _extract_tsid_node(new_tsid())
                with lock:
                    observed_nodes.add(node)
        except BaseException as exc:  # pragma: no cover - surfaced by assertion below
            errors.append(exc)

    try:
        configure_tsid_node(1)
        threads = [threading.Thread(target=reconfigure), threading.Thread(target=produce)]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()
        assert not errors
        assert observed_nodes <= {1, 2}
    finally:
        configure_tsid_node(0)
