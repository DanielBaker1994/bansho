# bansho — after a pull, `make install` is all you need.
#
#   make             build + sign .build/dist/bansho.app (touches nothing installed)
#   make install     password once → build → stop every bansho process → replace
#                    /Applications/bansho.app → login item → launch
#   make uninstall   stop, remove the app, login items, privacy grants and caches
#   make clean       wipe build output and workspace junk (the installed app keeps running)
#   make test        unit tests (make test SUITE=screenshot for one suite)
#   make perms       open Full Disk Access / Screen Recording and reveal the app
#   make dmg         distributable .dmg in .build/dist/
#   make doctor      full-stack health check

SUITE ?= all

.PHONY: all build install uninstall clean test perms dmg doctor help

all: build

build:
	@bin/build-app.sh

install:
	@bin/install.sh install

uninstall:
	@bin/install.sh uninstall

# .build/vm is kept: it holds the test VM's ssh key.
clean:
	@find .build -mindepth 1 -maxdepth 1 ! -name vm -exec rm -rf {} + 2>/dev/null || true
	@rm -rf rust/target rust/*/target rust/.build README.html README.pdf bin/winwatch
	@find . -path ./.git -prune -o \( -name __pycache__ -o -name .DS_Store \) -prune -exec rm -rf {} + 2>/dev/null || true
	@[ -L bansho.app ] || rm -rf bansho.app
	@echo "clean: build output and workspace junk removed (installed app untouched)"

test:
	@bash -c '. bin/lib.sh && ws_cmd_test $(SUITE)'

perms:
	@bin/install.sh perms

dmg:
	@bash -c '. bin/lib.sh && ws_cmd_dmg'

doctor:
	@jira/jira-doctor.sh

help:
	@sed -n '1,11p' Makefile | sed 's/^# \{0,1\}//'
