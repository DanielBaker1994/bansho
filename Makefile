# bansho — after a pull, `make install` is all you need.
#
#   make             build + sign .build/dist/bansho.app (touches nothing installed)
#   make install     build + zip, then install it the way every Mac does: ~/.dotfiles/setup.sh apps
#   make uninstall   stop, remove the app, login items, privacy grants and caches
#   make clean       wipe build output and workspace junk (the installed app keeps running)
#   make test        unit tests (make test SUITE=screenshot for one suite)
#   make perms       open Full Disk Access / Screen Recording and reveal the app
#   make dmg         distributable .dmg in .build/dist/
#   make release     push, build, and replace THE GitHub release (the only one) — after every push
#   make doctor      full-stack health check

SUITE ?= all

.PHONY: all build zip install uninstall clean test perms dmg release doctor help

all: build

build:
	@bin/build-app.sh

ZIP := .build/dist/bansho.zip
zip: build
	@rm -f "$(ZIP)" && ditto -c -k --norsrc --keepParent ".build/dist/bansho.app" "$(ZIP)"

# + repo mode: bansho.app link and .install marker (read by setup.rs, paths.py, tests)
install: zip
	@ln -sfn /Applications/bansho.app bansho.app && printf 'mode=repo\n' > .install
	@$(HOME)/.dotfiles/setup.sh apps "$(ZIP)"

uninstall:
	@bin/install.sh uninstall

# .build/vm is kept: it holds the test VM's ssh key.
clean:
	@find .build -mindepth 1 -maxdepth 1 ! -name vm -exec rm -rf {} + 2>/dev/null || true
	@rm -rf rust/target rust/*/target rust/.build README.html README.pdf bin/winwatch bin/ks-livetext
	@find . -path ./.git -prune -o \( -name __pycache__ -o -name .DS_Store \) -prune -exec rm -rf {} + 2>/dev/null || true
	@[ -L bansho.app ] || rm -rf bansho.app
	@echo "clean: build output and workspace junk removed (installed app untouched)"

test:
	@bash -c '. bin/lib.sh && ws_cmd_test $(SUITE)'

perms:
	@bin/install.sh perms

dmg:
	@bash -c '. bin/lib.sh && ws_cmd_dmg'

# Publish THE release: one per app (tag r<commits>-<sha>), created FIRST and then every
# older release deleted, so .../releases/latest/download/<zip> never 404s mid-release.
# Rule: run after every change pushed to main (AGENTS.md). Built + signed HERE with the
# stable cert, so other Macs keep their privacy grants across updates
# (~/.dotfiles/setup.sh apps installs it).
release:
	@git diff --quiet HEAD || { echo "release: commit your changes first"; exit 1; }
	@git push -q origin HEAD
	@$(MAKE) --no-print-directory zip
	@tag="r$$(git rev-list --count HEAD)-$$(git rev-parse --short HEAD)"; \
	  if gh release view "$$tag" >/dev/null 2>&1; then gh release upload "$$tag" "$(ZIP)" --clobber; else \
	  gh release create "$$tag" "$(ZIP)" --target "$$(git rev-parse HEAD)" --latest \
	    --title "bansho $$(git rev-parse --short HEAD)" \
	    --notes "Built $$(date '+%Y-%m-%d %H:%M %Z') from $$(git rev-parse HEAD). Install/update: ~/.dotfiles/setup.sh apps."; fi && \
	  for t in $$(gh release list --limit 100 --json tagName -q '.[].tagName'); do [ "$$t" = "$$tag" ] || gh release delete "$$t" -y --cleanup-tag; done
	@echo "released bansho $$(git rev-parse --short HEAD)"

doctor:
	@jira/jira-doctor.sh

help:
	@sed -n '1,11p' Makefile | sed 's/^# \{0,1\}//'
