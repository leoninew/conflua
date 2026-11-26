from dataclasses import dataclass

from conflua.application.dto.capabilities import CatalogIssue, SkillCatalog, SkillOption


@dataclass(frozen=True)
class SkillBinding:
    option: SkillOption
    native_name: str
    native_path: str


@dataclass(frozen=True)
class SkillDiscovery:
    bindings: tuple[SkillBinding, ...]
    errors: tuple[CatalogIssue, ...]

    def public_catalog(self) -> SkillCatalog:
        return SkillCatalog(
            skills=[item.option for item in self.bindings], errors=list(self.errors)
        )
