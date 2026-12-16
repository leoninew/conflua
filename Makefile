.DEFAULT_GOAL := help

fix ?= 0
profile ?= dev
variant ?= debug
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
	@printf "  make android-build    Build Android APK (variant=debug|release, default debug)\n"
	@printf "  make android-install  Build and install Android APK via adb (variant=debug|release, serial=<id>)\n"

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

ifeq ($(OS),Windows_NT)
  ifeq ($(origin ANDROID_JAVA_HOME),undefined)
    ifneq ($(wildcard D:/ProgramFiles/Android/jdk-21),)
      ANDROID_JAVA_HOME := D:\ProgramFiles\Android\jdk-21
    endif
  endif
  ifeq ($(origin ANDROID_HOME),undefined)
    ifneq ($(wildcard D:/ProgramFiles/Android/Sdk),)
      ANDROID_HOME := D:\ProgramFiles\Android\Sdk
      export ANDROID_HOME
    endif
  endif
  ifeq ($(origin ANDROID_SDK_ROOT),undefined)
    ifdef ANDROID_HOME
      ANDROID_SDK_ROOT := $(ANDROID_HOME)
      export ANDROID_SDK_ROOT
    endif
  endif
endif

ANDROID_JAVA_HOME ?= $(JAVA_HOME)
ANDROID_EXE_EXT := $(if $(filter Windows_NT,$(OS)),.exe,)
ANDROID_GRADLEW := $(if $(filter Windows_NT,$(OS)),MSYS_NO_PATHCONV=1 cmd.exe /c gradlew.bat,./gradlew)
ANDROID_SDK_UNIX := $(subst \,/,$(ANDROID_HOME))
ANDROID_ADB := $(if $(ANDROID_SDK_UNIX),$(ANDROID_SDK_UNIX)/platform-tools/adb$(ANDROID_EXE_EXT),adb$(ANDROID_EXE_EXT))
ANDROID_ADB_ARGS := $(if $(strip $(serial)),-s "$(serial)",)
ANDROID_GRADLE_TASK := $(if $(filter release,$(variant)),assembleRelease,$(if $(filter debug,$(variant)),assembleDebug,))
ANDROID_APK_PATH := $(if $(filter release,$(variant)),mobile/android/app/build/outputs/apk/release/app-release.apk,mobile/android/app/build/outputs/apk/debug/app-debug.apk)

android-test android-build android-install: export JAVA_HOME := $(if $(filter Windows_NT,$(OS)),$(subst /,\,$(ANDROID_JAVA_HOME)),$(ANDROID_JAVA_HOME))

android-deps:
	cd mobile && $(PNPM) install --frozen-lockfile

android-sync:
	@test -d mobile/node_modules || (cd mobile && $(PNPM) install --frozen-lockfile)
	cd mobile && $(PNPM) run cap:sync

android-test: android-sync
	cd mobile/android && $(ANDROID_GRADLEW) testDebugUnitTest $(ANDROID_GRADLE_FLAGS)

android-build: android-sync
	@test -n "$(ANDROID_GRADLE_TASK)" || { printf "Unsupported variant '%s' (expected debug or release)\n" "$(variant)" >&2; exit 1; }
	cd mobile/android && $(ANDROID_GRADLEW) $(ANDROID_GRADLE_TASK) $(ANDROID_GRADLE_FLAGS)
	@if [ "$(variant)" = "release" ] && [ ! -f "$(ANDROID_APK_PATH)" ] && [ -f "mobile/android/app/build/outputs/apk/release/app-release-unsigned.apk" ]; then \
		printf "Built unsigned Release APK: mobile/android/app/build/outputs/apk/release/app-release-unsigned.apk\n"; \
	else \
		test -f "$(ANDROID_APK_PATH)" || { printf "APK not found: %s\n" "$(ANDROID_APK_PATH)" >&2; exit 1; }; \
		printf "Built APK: %s\n" "$(ANDROID_APK_PATH)"; \
	fi

android-install: android-build
	@test -f "$(ANDROID_APK_PATH)" || { printf "Installable signed APK not found: %s\n" "$(ANDROID_APK_PATH)" >&2; exit 1; }
	"$(ANDROID_ADB)" $(ANDROID_ADB_ARGS) install -r "$(ANDROID_APK_PATH)"
