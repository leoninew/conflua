"""Explicit database schema upgrade entry point."""

import argparse
import logging

from conflua.bootstrap.config import load_settings
from conflua.bootstrap.storage import migrate_database


def main() -> None:
    parser = argparse.ArgumentParser(description="Upgrade the room database using SQL migrations")
    parser.parse_args()
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
    settings = load_settings().database
    backend = settings.sqlalchemy_url().get_backend_name()
    logging.info("Database migration started backend=%s", backend)
    migrate_database(settings)
    logging.info("Database migration completed backend=%s", backend)


if __name__ == "__main__":
    main()
