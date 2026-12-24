from __future__ import annotations

import ast
from pathlib import Path

HOST_ROOT = (
    Path(__file__).resolve().parents[4] / "src" / "conflua" / "bootstrap" / "desktop" / "host"
)
FORBIDDEN_PREFIXES: tuple[str, ...] = (
    "webview",
    "clr",
    "pythonnet",
    "System",
    "AppKit",
    "conflua.bootstrap.desktop.pywebview",
)


def _is_forbidden_module(module_name: str) -> bool:
    return any(
        module_name == prefix or module_name.startswith(f"{prefix}.")
        for prefix in FORBIDDEN_PREFIXES
    )


def _find_import_module_target(call: ast.Call) -> str | None:
    func = call.func
    is_import_module = (isinstance(func, ast.Name) and func.id == "import_module") or (
        isinstance(func, ast.Attribute) and func.attr == "import_module"
    )
    if not is_import_module:
        return None
    if call.args and isinstance(call.args[0], ast.Constant) and isinstance(call.args[0].value, str):
        return call.args[0].value
    for keyword in call.keywords:
        if (
            keyword.arg == "name"
            and isinstance(keyword.value, ast.Constant)
            and isinstance(keyword.value.value, str)
        ):
            return keyword.value.value
    return None


def _collect_violations(path: Path) -> list[str]:
    tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
    violations: list[str] = []
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            for alias in node.names:
                if _is_forbidden_module(alias.name):
                    violations.append(f"{path}:{node.lineno}: import {alias.name}")
        elif isinstance(node, ast.ImportFrom):
            module = node.module or ""
            if _is_forbidden_module(module):
                violations.append(f"{path}:{node.lineno}: from {module} import ...")
            elif node.level >= 2 and (module == "pywebview" or module.startswith("pywebview.")):
                violations.append(
                    f"{path}:{node.lineno}: from {'.' * node.level}{module} import ..."
                )
            elif node.level >= 2 and not module:
                for alias in node.names:
                    if alias.name == "pywebview":
                        violations.append(
                            f"{path}:{node.lineno}: from {'.' * node.level} import pywebview"
                        )
        elif isinstance(node, ast.Call):
            target = _find_import_module_target(node)
            if target is not None and _is_forbidden_module(target):
                violations.append(f"{path}:{node.lineno}: import_module({target!r})")
    return violations


def test_desktop_host_does_not_import_shell_dependencies_or_pywebview_adapter() -> None:
    python_files = sorted(HOST_ROOT.rglob("*.py"))
    assert python_files, f"Expected desktop host sources under {HOST_ROOT}"

    violations: list[str] = []
    for source_file in python_files:
        violations.extend(_collect_violations(source_file))

    assert violations == []
