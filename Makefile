.DEFAULT_GOAL := help

UV := uv
UV_RUN := $(UV) run --locked --no-sync
PNPM ?= $(if $(filter Windows_NT,$(OS)),corepack.cmd,corepack) pnpm
export PNPM

fix ?= 0
edition ?= pywebview
profile ?= dev
variant ?= $(if $(filter prod,$(profile)),release,debug)
serial ?=
force ?=
detach ?=
fast ?=
skip_web ?=
unsigned ?=
delay ?=
apply ?=
ver ?=
ANDROID_GRADLE_FLAGS ?=

RUFF_CHECK_ARGS := $(if $(filter 1,$(fix)),--fix,)
RUFF_FORMAT_ARGS := $(if $(filter 1,$(fix)),.,--check .)
CARGO_FMT_ARGS := $(if $(filter 1,$(fix)),,--check)
WEB_LINT_SCRIPT := $(if $(filter 1,$(fix)),lint:fix,lint)
WEB_FORMAT_SCRIPT := $(if $(filter 1,$(fix)),format:write,format)
MAINTAINED_SCRIPTS := scripts/android_run.py scripts/desktop_build.py scripts/desktop_restart.py scripts/install_cli.py scripts/uninstall.py scripts/version_calc.py

GATE_BIN_EXT := $(if $(filter Windows_NT,$(OS)),.exe,)
GATE_CC ?= $(if $(filter Windows_NT,$(OS)),$(if $(shell command -v x86_64-w64-mingw32-gcc 2>/dev/null),x86_64-w64-mingw32-gcc,),)

.PHONY: help deps check test web webapi migrate doc install uninstall \
	desktop-dev desktop-build desktop-smoke desktop-restart \
	desktop-tauri-dev desktop-tauri-build desktop-tauri-bundle desktop-tauri-smoke \
	gate-test gate-build portal-build \
	android-deps android-sync android-test android-build android-install \
	version

help:
	@printf "Setup & Quality:\n"
	@printf "  make deps                  Install locked backend, Web, and help-site dependencies\n"
	@printf "  make check [fix=1]         Run Python/script/Web/Rust type, lint, and format checks; fix=1 applies fixes\n"
	@printf "  make test                  Run backend, Web, and Rust unit tests\n"
	@printf "\nLocal Dev:\n"
	@printf "  make web [profile=dev]     Start the Vite development server on port 9080\n"
	@printf "  make webapi [profile=dev]  Start the FastAPI development server on port 9081\n"
	@printf "  make migrate [profile=dev] Upgrade the configured database schema\n"
	@printf "  make doc                   Serve the bilingual help site at http://127.0.0.1:9083/conflua/\n"
	@printf "\nLocal CLI:\n"
	@printf "  make install [force=1]     Install editable Conflua CLI via uv\n"
	@printf "  make uninstall             Uninstall CLI and remove Conflua plugin and marketplace registrations\n"
	@printf "\nDesktop (PyWebView):\n"
	@printf "  make desktop-dev [profile=dev] Build frontend and launch the desktop WebView app from source\n"
	@printf "  make desktop-build         Build, validate, and archive a native Windows x64 or macOS desktop ZIP\n"
	@printf "  make desktop-smoke         Validate an existing desktop package and run CLI + stdio MCP smoke checks\n"
	@printf "  make desktop-restart [edition=pywebview|tauri detach=1 fast=1 skip_web=1 delay=N] Stop dist processes, rebuild, and relaunch\n"
	@printf "\nDesktop (Tauri):\n"
	@printf "  make desktop-tauri-dev [profile=dev] Build frontend and launch the Tauri desktop shell with source sidecar\n"
	@printf "  make desktop-tauri-build   Build, validate, and archive a native Windows x64 or macOS Tauri ZIP + SHA-256\n"
	@printf "  make desktop-tauri-bundle [unsigned=1] Build Windows x64 Tauri NSIS installer, .sig, latest.json and SHA-256\n"
	@printf "  make desktop-tauri-smoke   Validate an existing Tauri package and run CLI + MCP + sidecar smoke checks\n"
	@printf "\nGate & Portal:\n"
	@printf "  make gate-test             Run Go race tests and go vet for the public Gate proxy\n"
	@printf "  make gate-build            Build the standalone Gate binary into build/\n"
	@printf "  make portal-build          Build the bilingual static Gate portal into portal/dist/\n"
	@printf "\nAndroid:\n"
	@printf "  make android-deps          Install locked Capacitor Android dependencies\n"
	@printf "  make android-sync          Sync mobile assets and Capacitor Android plugins\n"
	@printf "  make android-test          Run Android unit tests\n"
	@printf "  make android-build         Build Android APK (profile=dev|prod, variant=debug|release)\n"
	@printf "  make android-install       Build and install Android APK via adb (serial=<id>)\n"
	@printf "\nRelease:\n"
	@printf "  make version [apply=1 ver=X.Y.Z] Preview or apply derived/explicit version across manifests\n"

# ---------------------------------------------------------------------------
# Setup & Quality
# ---------------------------------------------------------------------------

deps:
	$(UV) sync --all-groups --all-extras --locked
	cd web && $(PNPM) install --frozen-lockfile
	cd help && $(PNPM) install --frozen-lockfile

check:
	$(UV_RUN) mypy src tests
	$(UV_RUN) mypy migrations
	$(UV_RUN) mypy $(MAINTAINED_SCRIPTS)
	$(UV_RUN) ruff check . $(RUFF_CHECK_ARGS)
	$(UV_RUN) ruff format $(RUFF_FORMAT_ARGS)
	cd web && $(PNPM) run typecheck
	cd web && $(PNPM) run $(WEB_LINT_SCRIPT)
	cd web && $(PNPM) run $(WEB_FORMAT_SCRIPT)
	cd desktop && cargo fmt $(CARGO_FMT_ARGS) && cargo clippy --all-targets -- -D warnings

test:
	$(UV_RUN) pytest tests/unit scripts/test_agent.py
	cd web && $(PNPM) run test
	cd desktop && cargo test --locked

# ---------------------------------------------------------------------------
# Local Dev
# ---------------------------------------------------------------------------

desktop-dev desktop-tauri-dev migrate webapi: export CONFLUA_PROFILE = $(profile)

web:
	cd web && $(PNPM) exec vite --mode "$(profile)"

webapi:
	$(UV_RUN) python -m conflua.server

migrate:
	$(UV_RUN) python -m conflua.migrate

doc:
	cd help && $(PNPM) run dev --host 127.0.0.1 --port 9083 --strictPort

# ---------------------------------------------------------------------------
# Local CLI
# ---------------------------------------------------------------------------

install:
	$(UV_RUN) python scripts/install_cli.py $(if $(filter 1 true yes,$(force)),--force,)
	conflua --version

uninstall:
	$(UV_RUN) python scripts/uninstall.py
	@printf "Restart your agent sessions to drop the uninstalled MCP and skills.\n"

# ---------------------------------------------------------------------------
# Desktop
# ---------------------------------------------------------------------------

desktop-dev:
	cd web && $(PNPM) build
	$(UV_RUN) python -m conflua.desktop

desktop-build:
	$(UV_RUN) python scripts/desktop_build.py --build

desktop-smoke:
	$(UV_RUN) python scripts/desktop_build.py --smoke

desktop-restart:
	$(UV_RUN) python scripts/desktop_restart.py \
		--edition $(edition) \
		$(if $(filter 1 true yes,$(detach)),--detach,) \
		$(if $(filter 1 true yes,$(fast)),--fast,) \
		$(if $(filter 1 true yes,$(skip_web)),--skip-web-build,) \
		$(if $(delay),--delay $(delay),)

desktop-tauri-dev:
	cd web && $(PNPM) build
	CONFLUA_DESKTOP_HOST_CMD="$(UV) run --locked --no-sync conflua desktop-host --shell tauri" cargo run --manifest-path desktop/Cargo.toml --locked

desktop-tauri-build:
	$(UV_RUN) python scripts/desktop_build.py --edition tauri --build

desktop-tauri-bundle:
	$(UV_RUN) python scripts/desktop_build.py --edition tauri --bundle $(if $(filter 1 true yes,$(unsigned)),--unsigned-bundle,)

desktop-tauri-smoke:
	$(UV_RUN) python scripts/desktop_build.py --edition tauri --smoke

# ---------------------------------------------------------------------------
# Gate & Portal
# ---------------------------------------------------------------------------

gate-test:
	cd gate && $(if $(GATE_CC),CC=$(GATE_CC) CGO_ENABLED=1,) go test -race ./...
	cd gate && go vet ./...

gate-build:
	mkdir -p build
	cd gate && go build -o ../build/gate$(GATE_BIN_EXT) ./cmd/gate

portal-build:
	node portal/scripts/build.mjs

# ---------------------------------------------------------------------------
# Android
# ---------------------------------------------------------------------------

android-deps:
	cd mobile && $(PNPM) install --frozen-lockfile

android-sync:
	@test -d mobile/node_modules || (cd mobile && $(PNPM) install --frozen-lockfile)
	cd mobile && $(PNPM) run cap:sync

android-test: android-sync
	$(UV_RUN) python scripts/android_run.py test --profile "$(profile)" --gradle-flags "$(ANDROID_GRADLE_FLAGS)"

android-build: android-sync
	$(UV_RUN) python scripts/android_run.py build --profile "$(profile)" --variant "$(variant)" --gradle-flags "$(ANDROID_GRADLE_FLAGS)"

android-install: android-build
	$(UV_RUN) python scripts/android_run.py install --profile "$(profile)" --variant "$(variant)" --serial "$(serial)"

# ---------------------------------------------------------------------------
# Release
# ---------------------------------------------------------------------------

version:
	$(UV_RUN) python scripts/version_calc.py $(if $(filter 1 true yes,$(apply)),--no-dry-run,) $(if $(ver),--version $(ver),)
