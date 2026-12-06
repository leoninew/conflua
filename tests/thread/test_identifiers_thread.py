from concurrent.futures import ThreadPoolExecutor

import pytest
from tsidpy import TSID

from conflua.domain.identifiers import TsidSource, is_tsid

pytestmark = pytest.mark.thread


def test_tsid_source_shares_counter_across_threads_and_separates_nodes() -> None:
    primary = TsidSource()
    secondary = TsidSource(node=1023)
    with ThreadPoolExecutor(max_workers=4) as workers:
        generated = set(workers.map(lambda _: primary.next(), range(512)))
    assert len(generated) == 512
    assert all(
        is_tsid(item) and (TSID.from_string(item).number >> 12) & 1023 == 0 for item in generated
    )
    other = secondary.next()
    assert is_tsid(other) and (TSID.from_string(other).number >> 12) & 1023 == 1023
