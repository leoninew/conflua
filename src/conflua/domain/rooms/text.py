from typing import Annotated

from pydantic import AfterValidator


def validate_nul_free_text(value: str) -> str:
    if "\x00" in value:
        raise ValueError("Text cannot contain NUL characters")
    return value


NulFreeText = Annotated[str, AfterValidator(validate_nul_free_text)]
