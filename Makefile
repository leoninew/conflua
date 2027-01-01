.DEFAULT_GOAL := help

UV := uv
UV_RUN := $(UV) run --locked --no-sync
PNPM ?= $(if $(filter Windows_NT,$(OS)),corepack.cmd,corepack) pnpm
export PNPM

fix ?= 0
profile ?= debug
serial ?=
force ?=
detach ?=
fast ?=
restart ?=
skip_web ?=
target ?=
target_arch ?=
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
MAINTAINED_SCRIPTS := scripts/android_run.py scripts/desktop_build.py scripts/desktop_restart.py scripts/install_cli.py scripts/project_meta.py scripts/uninstall.py scripts/version_calc.py

GATE_BIN_EXT := $(if $(filter Windows_NT,$(OS)),.exe,)

.PHONY: help deps check check-python check-web check-rust \
	test test-python test-web test-rust \
	web web-build webapi migrate doc desktop install uninstall \
	desktop-build desktop-bundle desktop-smoke \
	gate-test gate-stress gate-build portal-build \
	android-deps android-sync android-test android-build android-install \
	version

help:
	@printf "Setup & Quality:\n"
	@printf "  make deps                  Install locked script/test, Web, and help-site dependencies\n"
	@printf "  make check [fix=1]         Run script/packaging, Web, and Rust type, lint, and format checks; fix=1 applies fixes\n"
	@printf "  make test                  Run packaging/agent, Web, and Rust unit tests\n"
	@printf "\nLocal Dev:\n"
	@printf "  make web [profile=debug]     Start the Vite development server on port 9080\n"
	@printf "  make webapi [profile=debug]  Start the Rust conflua-server development server on port 9081\n"
	@printf "  make desktop [profile=debug] Build frontend and launch single-process Tauri desktop app\n"
	@printf "  make migrate [profile=debug] Upgrade the configured database schema via Rust conflua-cli\n"
	@printf "  make doc                     Serve the bilingual help site at http://127.0.0.1:9083/conflua/\n"
	@printf "\nLocal CLI:\n"
	@printf "  make install [force=1]     Build and install the Rust conflua CLI binary\n"
	@printf "  make uninstall             Uninstall CLI and remove Conflua plugin and marketplace registrations\n"
	@printf "\nDesktop:\n"
	@printf "  make desktop-build [restart=1 fast=1 skip_web=1 detach=1 delay=N target=PATH target_arch=x64|amd64|arm64] Build desktop package; restart=1 updates and relaunches (macOS installs to Applications)\n"
	@printf "  make desktop-bundle [skip_web=1 unsigned=1] Build Windows x64 Tauri NSIS installer, .sig, latest.json and SHA-256\n"
	@printf "  make desktop-smoke [target_arch=x64|amd64|arm64] Validate an existing desktop package and run single-process desktop + CLI + MCP smoke checks\n"
	@printf "\nGate & Portal:\n"
	@printf "  make gate-test             Run Rust unit, integration, and protocol tests for the public Gate proxy\n"
	@printf "  make gate-stress           Run ignored stress and stability tests for the public Gate proxy on demand\n"
	@printf "  make gate-build            Build the standalone Rust Gate binary into build/\n"
	@printf "  make portal-build          Build the bilingual static Gate portal into portal/dist/\n"
	@printf "\nAndroid:\n"
	@printf "  make android-deps          Install locked Capacitor Android dependencies\n"
	@printf "  make android-sync          Sync mobile assets and Capacitor Android plugins\n"
	@printf "  make android-test          Run Android unit tests\n"
	@printf "  make android-build         Build Android APK (profile=debug|release)\n"
	@printf "  make android-install       Build and install Android APK via adb (profile=debug|release, serial=<id>)\n"
	@printf "\nRelease:\n"
	@printf "  make version [apply=1 ver=X.Y.Z] Preview or apply derived/explicit version across manifests\n"

# ---------------------------------------------------------------------------
# Setup & Quality
# ---------------------------------------------------------------------------

deps:
	$(UV) sync --all-groups --locked
	cd web && $(PNPM) install --frozen-lockfile
	cd help && $(PNPM) install --frozen-lockfile

check-python:
	$(UV_RUN) mypy $(MAINTAINED_SCRIPTS) tests/unit/packaging
	$(UV_RUN) ruff check . $(RUFF_CHECK_ARGS)
	$(UV_RUN) ruff format $(RUFF_FORMAT_ARGS)

check-web:
	cd web && $(PNPM) run typecheck
	cd web && $(PNPM) run $(WEB_LINT_SCRIPT)
	cd web && $(PNPM) run $(WEB_FORMAT_SCRIPT)

check-rust:
	cargo fmt --all $(CARGO_FMT_ARGS) && cargo clippy --workspace --all-targets -- -D warnings

check: check-python check-web check-rust

test-python:
	$(UV_RUN) pytest tests/unit/packaging scripts/test_agent.py

test-web:
	cd web && $(PNPM) run test

test-rust:
	cargo test --workspace --locked

test: test-python test-web test-rust

# ---------------------------------------------------------------------------
# Local Dev
# ---------------------------------------------------------------------------

desktop migrate webapi: export CONFLUA_PROFILE = $(profile)

web:
	cd web && $(PNPM) exec vite --mode "$(profile)"

web-build:
	cd web && node --max-old-space-size=4096 ./node_modules/vite/bin/vite.js build --mode release

webapi:
	cargo build --locked -p conflua-cli
	cargo run --locked -p conflua-server

desktop:
	cd web && $(PNPM) build
	cargo build --locked -p conflua-cli
	cargo run --manifest-path desktop/Cargo.toml --locked

migrate:
	cargo run --locked -p conflua-cli -- migrate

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

desktop-build:
ifneq ($(filter 1 true yes,$(restart)),)
	$(UV_RUN) python scripts/desktop_build.py --build --restart \
		$(if $(filter 1 true yes,$(detach)),--detach,) \
		$(if $(filter 1 true yes,$(fast)),--fast,) \
		$(if $(filter 1 true yes,$(skip_web)),--skip-web-build,) \
		$(if $(delay),--delay $(delay),) \
		$(if $(target),--install-dir "$(target)",)
else
	$(UV_RUN) python scripts/desktop_build.py --build$(if $(filter 1 true yes,$(skip_web)), --skip-web-build,)$(if $(target_arch), --target-arch $(target_arch),)
endif

desktop-bundle:
	$(UV_RUN) python scripts/desktop_build.py --bundle$(if $(filter 1 true yes,$(skip_web)), --skip-web-build,)$(if $(filter 1 true yes,$(unsigned)), --unsigned-bundle,)

desktop-smoke:
	$(UV_RUN) python scripts/desktop_build.py --smoke$(if $(target_arch), --target-arch $(target_arch),)

# ---------------------------------------------------------------------------
# Gate & Portal
# ---------------------------------------------------------------------------

gate-test:
	cargo test -p conflua-protocol -p conflua-gate --locked

gate-stress:
	cargo test -p conflua-gate --test stress_and_stability --locked -- --ignored

gate-build:
	mkdir -p build
	cargo build --release -p conflua-gate --locked
	cp target/release/conflua-gate$(GATE_BIN_EXT) build/gate$(GATE_BIN_EXT)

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
	$(UV_RUN) python scripts/android_run.py build --profile "$(profile)" --gradle-flags "$(ANDROID_GRADLE_FLAGS)"

android-install: android-build
	$(UV_RUN) python scripts/android_run.py install --profile "$(profile)" --serial "$(serial)"

# ---------------------------------------------------------------------------
# Release
# ---------------------------------------------------------------------------

version:
	$(UV_RUN) python scripts/version_calc.py $(if $(filter 1 true yes,$(apply)),--no-dry-run,) $(if $(ver),--version $(ver),)
