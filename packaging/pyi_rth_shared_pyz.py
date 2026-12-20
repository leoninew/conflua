"""Mount the shared Windows PYZ archive before other runtime hooks execute."""

import os
import sys

SHARED_PYZ_FILENAME = "conflua.pyz"


def install_shared_pyz() -> None:
    import pyimod01_archive  # type: ignore[import-not-found]
    import pyimod02_importers  # type: ignore[import-not-found]
    import pyimod03_ctypes  # type: ignore[import-not-found]

    meipass = getattr(sys, "_MEIPASS", None)
    if not meipass:
        raise RuntimeError("PyInstaller sys._MEIPASS is not set")

    shared_pyz_path = os.path.join(meipass, SHARED_PYZ_FILENAME)
    archive = pyimod01_archive.ZlibArchiveReader(
        shared_pyz_path,
        start_offset=0,
        check_pymagic=True,
    )
    pyimod02_importers.pyz_archive = archive
    with pyimod02_importers._pyz_tree_lock:
        pyimod02_importers._pyz_tree = None
    for finder in sys.path_importer_cache.values():
        if isinstance(finder, pyimod02_importers.PyiFrozenFinder):
            finder._pyz_archive = archive
    sys.path_importer_cache.pop(meipass, None)
    pyimod03_ctypes.install()


if getattr(sys, "frozen", False):
    install_shared_pyz()
