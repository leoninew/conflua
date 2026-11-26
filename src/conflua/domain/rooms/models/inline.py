from dataclasses import dataclass


@dataclass(frozen=True)
class InlineImage:
    start: int
    end: int
    id: str


@dataclass(frozen=True)
class InlineSkill:
    start: int
    end: int
    id: str
