#!/usr/bin/env bash
# install.sh — uninstall / stop / perms (called by the Makefile). Installing is NOT here:
# `make install` builds the release zip and hands it to ~/.dotfiles/apps/apps-update.sh,
# the same installer every other Mac uses.
#
#   install.sh uninstall   stop everything, remove the app, login items, grants, caches
#   install.sh stop        kill every bansho process (and the old names)
#   install.sh perms       open the privacy panes and reveal the app to drag in
#
# Your settings in ~/.config/bansho-local are never touched.
set -euo pipefail
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
ROOT="$(cd "$DIR/.." && pwd -P)"
. "$ROOT/install.conf"
export PATH="/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"

INSTALLED="/Applications/$APP_NAME.app"
REPO_LINK="$ROOT/$APP_NAME.app"            # symlink → $INSTALLED (scripts + tests use it)
LEGACY="kitchen-sink workspace-switcher"   # this app's earlier names
GUI="gui/$(id -u)"
LSR=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister

c() { printf '\033[%sm%s\033[0m\n' "$1" "$2"; }
ok()   { c 32 "  ✔ $*"; }
die()  { c 31 "install: $*" >&2; exit 1; }

# ---- processes -----------------------------------------------------------------
# Launch agents first: the quick agent has KeepAlive, so a plain kill makes launchd
# respawn it straight away — mid-copy, from a half-written bundle.
agent_plists() {
    local n
    for n in "$APP_NAME" $LEGACY; do
        ls "$HOME/Library/LaunchAgents/dev.danielbaker.$n".*.plist 2>/dev/null || true
    done
}
stop_agents() {
    local p
    while IFS= read -r p; do
        [ -n "$p" ] || continue
        launchctl bootout "$GUI" "$p" 2>/dev/null || true
    done < <(agent_plists)
}
procs() {   # pids of every bundle/agent of this app and its old names
    local n
    for n in "$APP_NAME" $LEGACY; do
        pgrep -f "$n\.app/Contents/MacOS/" || true
        pgrep -f "/usr/bin/open -W .*$n\.app" || true
    done | sort -u
}
stop_all() {
    stop_agents
    local pids i
    pids="$(procs)"
    [ -n "$pids" ] || { ok "no $APP_NAME processes running"; return 0; }
    kill $pids 2>/dev/null || sudo -n kill $pids 2>/dev/null || true
    for i in $(seq 1 30); do [ -z "$(procs)" ] && break; sleep 0.1; done
    pids="$(procs)"
    if [ -n "$pids" ]; then
        kill -9 $pids 2>/dev/null || sudo -n kill -9 $pids 2>/dev/null || true
        sleep 0.3
    fi
    [ -z "$(procs)" ] || die "could not stop: $(procs | tr '\n' ' ')"
    ok "stopped all $APP_NAME processes"
}

# ---- permissions ---------------------------------------------------------------
open_panes() {
    open "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles"
    open -R "$INSTALLED"
    echo "  Turn bansho ON in System Settings ▸ Privacy & Security (drag it in from"
    echo "  the Finder window if it is not listed, or press + and pick $INSTALLED):"
    echo "    • Full Disk Access — covers Desktop, Documents, Downloads and every other"
    echo "      folder, so there are no more per-folder prompts"
    echo "    • Screen Recording — Hyper+X screenshots (macOS asks on first use)"
    echo "    • Accessibility    — dock badges"
    echo "  The grants stick across rebuilds: the app is always signed with the same cert."
}

# ---- commands ------------------------------------------------------------------
cmd_uninstall() {
    sudo -v
    stop_all
    local p
    while IFS= read -r p; do [ -n "$p" ] && rm -f "$p" && ok "removed ${p##*/}"; done < <(agent_plists)
    launchctl bootout "$GUI" "$JIRA_AGENT_PLIST" 2>/dev/null || true
    [ -f "$JIRA_AGENT_PLIST" ] && rm -f "$JIRA_AGENT_PLIST" && ok "removed ${JIRA_AGENT_PLIST##*/}"
    if [ -e "$INSTALLED" ]; then
        "$LSR" -u "$INSTALLED" 2>/dev/null || true
        sudo rm -rf "$INSTALLED"
        ok "removed $INSTALLED"
    fi
    [ -L "$REPO_LINK" ] && rm -f "$REPO_LINK"
    tccutil reset All "$BUNDLE_ID" >/dev/null 2>&1 || true
    ok "privacy grants reset"
    for d in $CACHE_DIRS; do
        case "$d" in ""|/|"$HOME"|"$HOME/") continue ;; esac
        rm -rf "$d"
    done
    rm -f $RUNTIME_FILES "${TMPDIR:-/tmp}"/ks-quick.sock "${TMPDIR:-/tmp}"/ws-notes.sock
    rm -rf "${TMPDIR:-/tmp}/$APP_NAME.lockdir"
    rm -f "$ROOT/.install"
    ok "caches removed (settings in ${WS_CONFIG_DIR:-~/.config/bansho-local} kept)"
}

case "${1:-}" in
    uninstall) cmd_uninstall ;;
    stop)      stop_all ;;
    perms)     open_panes ;;
    *) sed -n '2,10p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
