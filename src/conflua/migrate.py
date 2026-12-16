"""Explicit database schema upgrade entry point."""

import argparse
import logging

from conflua.bootstrap.config import load_settings
from conflua.bootstrap.storage import migrate_database


def main() -> None:
    parser = argparse.ArgumentParser(description="Upgrade the room database using SQL migrations")
    parser.parse_args()
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
    migrate_database(load_settings().database)


if __name__ == "__main__":
    main()
