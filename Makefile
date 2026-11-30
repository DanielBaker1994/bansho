# bansho Makefile
#
# Common targets:
#   make           build, sign with a stable identity, ensure TCC perms, relaunch
#   make build     build & sign only (no relaunch)
#   make install   build self-contained app, sign, install to /Applications, launch
#   make test      run unit tests (SUITE=screenshot make test for one suite)
#   make clean     stop app and wipe build artifacts
#   make perms     fix/reset signing identity and macOS TCC permissions
#   make dmg       build distributable .dmg
#   make doctor    full-stack health check
#   make uninstall remove installed app & LaunchAgents
#   make help      show this summary

APP_NAME  := bansho
APP_BUNDLE := $(APP_NAME).app
DIST_APP  := .build/dist/$(APP_BUNDLE)
INSTALLED := /Applications/$(APP_BUNDLE)
SUITE     ?= all

# Stable signing identity resolution (keeps macOS TCC grants sticky across
# rebuilds and fresh pulls on another Mac):
#   1. Developer ID Application (if installed in keychain)
#   2. Local self-signed "kitchen-sink codesign" cert (auto-created if missing)
#   3. Any other valid codesigning identity in keychain
# Never silently falls back to ad-hoc `-`, which changes cdhash every build
# and forces re-granting Screen Recording / Accessibility after every `make`.
SIGN_ID := $(shell security find-identity -v -p codesigning 2>/dev/null \
             | grep "Developer ID Application" | head -1 | sed -E 's/.*"(.*)".*/\1/')
ifeq ($(strip $(SIGN_ID)),)
SIGN_ID := $(shell security find-identity -v -p codesigning 2>/dev/null \
             | grep "kitchen-sink codesign" | head -1 | sed -E 's/.*"(.*)".*/\1/')
endif
ifeq ($(strip $(SIGN_ID)),)
SIGN_ID := $(shell security find-identity -v -p codesigning 2>/dev/null \
             | head -1 | sed -E 's/.*"(.*)".*/\1/')
endif

.PHONY: all build run install uninstall test clean perms dmg doctor check links home help

all: run

help:
	@echo "bansho targets:"
	@echo "  make           build, sign, ensure permissions, and relaunch"
	@echo "  make build     build & sign without relaunching"
	@echo "  make install   install self-contained signed app to $(INSTALLED)"
	@echo "  make test      run test suite (e.g. make test SUITE=screenshot)"
	@echo "  make clean     stop app and wipe build objects"
	@echo "  make perms     repair signing identity & macOS TCC permissions"
	@echo "  make dmg       build distributable .dmg in .build/dist/"
	@echo "  make doctor    run full-stack health check"
	@echo "  make uninstall remove installed app & launch agents"

# Ensure a valid, unlocked codesigning identity exists on this Mac (creates and
# trusts a local self-signed "kitchen-sink codesign" cert if none is found).
.ensure-sign:
	@bash -c '. bin/lib.sh && ws_ensure_signing_identity && ws_prune_build'

build: .ensure-sign
	@SIGN_ID="$(SIGN_ID)" bin/build-app.sh --force
	@bash -c '. bin/lib.sh && ws_permissions_ensure'

run: build
	@open -n -g "$(APP_BUNDLE)" --args quick >/dev/null 2>&1 || true
	@open -g "$(APP_BUNDLE)" >/dev/null 2>&1 || true

# Build a self-contained .app bundle, sign it with the stable identity,
# install to /Applications/bansho.app, ensure TCC grants, and launch it.
install: .ensure-sign
	@SIGN_ID="$(SIGN_ID)" bin/build-app.sh --dist
	@pkill -f "$(APP_BUNDLE)/Contents/MacOS" 2>/dev/null || true
	@rm -rf "$(INSTALLED)"
	@cp -Rp "$(DIST_APP)" "$(INSTALLED)"
	@xattr -cr "$(INSTALLED)"
	@codesign --verify --deep --strict "$(INSTALLED)"
	@# Screen Recording grants go stale when the bundle id / signing identity changes (the entry
	@# stays listed but fails). Clear it automatically exactly when the code requirement changed.
	@bash -c '. bin/lib.sh; req="$$(codesign -d -r- "$(INSTALLED)" 2>&1 | sed -n "s/^designated => //p")"; \
	  f=.build/last-designated-req; \
	  if [ "$$req" != "$$(cat $$f 2>/dev/null)" ]; then tccutil reset ScreenCapture "$$BUNDLE_ID" >/dev/null 2>&1; \
	    printf "%s" "$$req" > $$f; touch .build/screen-grant-needed; fi'
	@bash -c '. bin/lib.sh && bin/grant-permissions.sh "$$BUNDLE_ID" "$(INSTALLED)" >/dev/null 2>&1 || true'
	@QUICK_AGENT_APP="$(INSTALLED)" bin/quick-agent.sh install >/dev/null 2>&1 || true
	@open -g "$(INSTALLED)" >/dev/null 2>&1 || true
	@echo "installed $(INSTALLED)"
	@if [ -f .build/screen-grant-needed ]; then rm .build/screen-grant-needed; \
	  echo "Screen Recording reset: enable bansho in the pane that just opened (once)."; \
	  open "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"; fi

uninstall:
	@./UNINSTALL.sh
	@rm -rf "$(INSTALLED)"

test:
	@bash -c '. bin/lib.sh && ws_cmd_test $(SUITE)'

clean:
	@bash -c '. bin/lib.sh && ws_cmd_clean --all'

perms:
	@bash -c '. bin/lib.sh && ws_permissions_fix'

dmg: .ensure-sign
	@bash -c '. bin/lib.sh && ws_cmd_dmg'

doctor:
	@jira/jira-doctor.sh

check:
	@bin/preflight.sh

links:
	@./symlinks.sh

home:
	@bin/setup-home.sh status
