.DEFAULT_GOAL := help

fix ?= 0
profile ?= dev
variant ?= $(if $(filter prod,$(profile)),release,debug)
serial ?=
ANDROID_GRADLE_FLAGS ?=
PNPM ?= $(if $(filter Windows_NT,$(OS)),corepack.cmd,corepack) pnpm
export PNPM

RUFF_CHECK_ARGS := $(if $(filter 1,$(fix)),--fix,)
RUFF_FORMAT_ARGS := $(if $(filter 1,$(fix)),.,--check .)
WEB_LINT_SCRIPT := $(if $(filter 1,$(fix)),lint:fix,lint)
WEB_FORMAT_SCRIPT := $(if $(filter 1,$(fix)),format:write,format)

.PHONY: help deps install uninstall skill check test web doc desktop binary migrate webapi gate-test gate-build portal-build android-deps android-sync android-test android-build android-install

help:
	@printf "Available targets:\n"
	@printf "  make deps             Install locked backend and frontend dependencies\n"
	@printf "  make install          Install CLI and publish the Conflua plugin to available clients\n"
	@printf "  make uninstall        Uninstall CLI and remove the Conflua plugin and marketplace registrations\n"
	@printf "  make skill            Overwrite files in installed Conflua plugin packages\n"
	@printf "  make check [fix=1]    Check backend and frontend types, lint, and format; fix=1 applies fixes\n"
	@printf "  make test             Run backend and frontend unit tests\n"
	@printf "  make web              Start the Vite development server on port 9080\n"
	@printf "  make doc              Serve the help site at http://127.0.0.1:9083/conflua/\n"
	@printf "  make desktop          Build the frontend and start the WebView application\n"
	@printf "  make binary           Build a native Windows x64 or macOS amd64/arm64 desktop ZIP\n"
	@printf "  make migrate          Upgrade the configured database schema\n"
	@printf "  make webapi           Start the FastAPI development server on port 9081\n"
	@printf "  make gate-test        Run Go race tests and go vet for the public Gate proxy\n"
	@printf "  make gate-build       Build the standalone Gate binary into build/\n"
	@printf "  make portal-build     Build the bilingual static Gate portal into portal/dist/\n"
	@printf "  make android-deps     Install locked Capacitor Android dependencies\n"
	@printf "  make android-sync     Sync mobile assets and Capacitor Android plugins\n"
	@printf "  make android-test     Run Android unit tests\n"
	@printf "  make android-build    Build Android APK (profile=dev|prod, variant=debug|release; prod defaults to release)\n"
	@printf "  make android-install  Build and install Android APK via adb (profile=dev|prod, variant=debug|release, serial=<id>)\n"

deps:
	uv sync --all-groups --all-extras --locked
	cd web && $(PNPM) install --frozen-lockfile
	cd help && $(PNPM) install --frozen-lockfile

install:
	uv run --locked --no-sync python scripts/agent.py check
	uv run --locked --no-sync python scripts/install_cli.py $(if $(filter 1 true yes,$(force)),--force,)
	conflua --version
	uv run --locked --no-sync python scripts/agent.py apply
	@printf "Restart your agent sessions to load the installed MCP and skills.\n"

uninstall:
	uv run --locked --no-sync python scripts/uninstall.py
	@printf "Restart your agent sessions to drop the uninstalled MCP and skills.\n"

skill:
	uv run --no-project python scripts/refresh_plugin.py

check:
	uv run --locked --no-sync mypy src tests
	uv run --locked --no-sync mypy migrations
	uv run --locked --no-sync ruff check . $(RUFF_CHECK_ARGS)
	uv run --locked --no-sync ruff format $(RUFF_FORMAT_ARGS)
	cd web && $(PNPM) run typecheck
	cd web && $(PNPM) run $(WEB_LINT_SCRIPT)
	cd web && $(PNPM) run $(WEB_FORMAT_SCRIPT)

test:
	uv run --locked --no-sync pytest tests/unit scripts/test_agent.py
	cd web && $(PNPM) run test

web:
	cd web && $(PNPM) exec vite --mode "$(profile)"

doc:
	cd help && $(PNPM) run dev --host 127.0.0.1 --port 9083 --strictPort

desktop:
	cd web && $(PNPM) build
	uv run --locked --no-sync python -m conflua.desktop

binary:
	cd web && $(PNPM) build
	uv run --locked --no-sync pyinstaller --noconfirm --clean --distpath dist --workpath build/pyinstaller packaging/conflua.spec
	uv run --locked --no-sync python scripts/binary.py

desktop migrate webapi: export CONFLUA_PROFILE = $(profile)
migrate:
	uv run --locked --no-sync python -m conflua.migrate

webapi:
	uv run --locked --no-sync python -m conflua.server

GATE_BIN_EXT := $(if $(filter Windows_NT,$(OS)),.exe,)
GATE_CC ?= $(if $(filter Windows_NT,$(OS)),$(if $(shell command -v x86_64-w64-mingw32-gcc 2>/dev/null),x86_64-w64-mingw32-gcc,),)

gate-test:
	cd gate && $(if $(GATE_CC),CC=$(GATE_CC) CGO_ENABLED=1,) go test -race ./...
	cd gate && go vet ./...

gate-build:
	mkdir -p build
	cd gate && go build -o ../build/gate$(GATE_BIN_EXT) ./cmd/gate

portal-build:
	node portal/scripts/build.mjs

android-deps:
	cd mobile && $(PNPM) install --frozen-lockfile

android-sync:
	@test -d mobile/node_modules || (cd mobile && $(PNPM) install --frozen-lockfile)
	cd mobile && $(PNPM) run cap:sync

android-test: android-sync
	uv run --locked --no-sync python scripts/android_run.py test --profile "$(profile)" --gradle-flags "$(ANDROID_GRADLE_FLAGS)"

android-build: android-sync
	uv run --locked --no-sync python scripts/android_run.py build --profile "$(profile)" --variant "$(variant)" --gradle-flags "$(ANDROID_GRADLE_FLAGS)"

android-install: android-build
	uv run --locked --no-sync python scripts/android_run.py install --profile "$(profile)" --variant "$(variant)" --serial "$(serial)"
