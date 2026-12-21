import re
import threading

from tsidpy import TSIDGenerator

TSID_BODY = r"[0-7][0-9A-HJKMNP-TV-Z]{12}"
TSID_PATTERN = re.compile(TSID_BODY)


def is_tsid(value: str) -> bool:
    return TSID_PATTERN.fullmatch(value) is not None


def require_tsid(value: str) -> str:
    if not is_tsid(value):
        raise ValueError("Expected a canonical 13-character TSID")
    return value


def _build_tsid_generator(node: int) -> TSIDGenerator:
    if isinstance(node, bool) or not 0 <= node <= 1023:
        raise ValueError("TSID node must be between 0 and 1023")
    return TSIDGenerator(node=node, node_bits=10)


class TsidSource:
    def __init__(self, node: int = 0) -> None:
        self._lock = threading.Lock()
        self._node = node
        self._generator = _build_tsid_generator(node)

    @property
    def node(self) -> int:
        with self._lock:
            return self._node

    def configure(self, node: int) -> None:
        generator = _build_tsid_generator(node)
        with self._lock:
            self._node = node
            self._generator = generator

    def next(self) -> str:
        with self._lock:
            generator = self._generator
        return require_tsid(str(generator.create()))


_DEFAULT_TSID_SOURCE = TsidSource()
new_tsid = _DEFAULT_TSID_SOURCE.next


def configure_tsid_node(node: int) -> None:
    _DEFAULT_TSID_SOURCE.configure(node)


def current_tsid_node() -> int:
    return _DEFAULT_TSID_SOURCE.node
