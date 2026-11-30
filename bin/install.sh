#!/usr/bin/env bash
# install.sh — the one install/uninstall path (called by the Makefile).
#
#   install.sh install     deps check, build, stop everything, swap /Applications/bansho.app,
#                          login item, launch, permission panes when the signature changed
#   install.sh uninstall   stop everything, remove the app, login items, grants, caches
#   install.sh stop        kill every bansho process (and the old names) — used by make clean
#   install.sh perms       open the privacy panes and reveal the app to drag in
#
# Asks for your password ONCE up front (sudo -v, kept alive for the run): replacing
# /Applications/bansho.app and killing stray processes may need root.
# Your settings in ~/.config/bansho-local are never touched.
set -euo pipefail
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
ROOT="$(cd "$DIR/.." && pwd -P)"
. "$ROOT/install.conf"
export PATH="/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"

INSTALLED="/Applications/$APP_NAME.app"
DIST="$ROOT/.build/dist/$APP_NAME.app"
REPO_LINK="$ROOT/$APP_NAME.app"            # symlink → $INSTALLED (scripts + tests use it)
STATE="$HOME/Library/Application Support/$APP_NAME-install"   # survives make clean
LEGACY="kitchen-sink workspace-switcher"   # this app's earlier names
GUI="gui/$(id -u)"
LSR=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
QUICK_TEMPLATE="$ROOT/config/launchd/$QUICK_AGENT_LABEL.plist"

c() { printf '\033[%sm%s\033[0m\n' "$1" "$2"; }
step() { c '1;36' "== $* =="; }
ok()   { c 32 "  ✔ $*"; }
warn() { c 33 "  ! $*"; }
die()  { c 31 "install: $*" >&2; exit 1; }

# ---- sudo up front -------------------------------------------------------------
SUDO_KEEPALIVE=""
need_sudo() {
    [ "$(id -u)" != 0 ] || die "run as yourself (make asks for the password) — not under sudo"
    if ! sudo -n true 2>/dev/null; then
        echo "bansho needs your password once (replace $INSTALLED, stop stray processes)."
        sudo -v || die "sudo failed"
    fi
    ( while kill -0 $$ 2>/dev/null; do sudo -n true 2>/dev/null; sleep 50; done ) &
    SUDO_KEEPALIVE=$!
    trap '[ -n "$SUDO_KEEPALIVE" ] && kill "$SUDO_KEEPALIVE" 2>/dev/null; true' EXIT
}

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
        warn "still running after SIGTERM — SIGKILL ($pids)"
        kill -9 $pids 2>/dev/null || sudo -n kill -9 $pids 2>/dev/null || true
        sleep 0.3
    fi
    [ -z "$(procs)" ] || die "could not stop: $(procs | tr '\n' ' ')"
    ok "stopped all $APP_NAME processes"
}

# ---- leftovers of earlier names / layouts --------------------------------------
clean_legacy() {
    local n p a
    for n in $LEGACY; do
        for p in "$HOME/Library/LaunchAgents/dev.danielbaker.$n".*.plist; do
            [ -f "$p" ] && { rm -f "$p"; ok "removed old launch agent ${p##*/}"; }
        done
        for a in "/Applications/$n.app" "$HOME/Applications/$n.app"; do
            [ -e "$a" ] && { "$LSR" -u "$a" 2>/dev/null || true; sudo rm -rf "$a"; ok "removed $a"; }
        done
        tccutil reset All "dev.danielbaker.$n" >/dev/null 2>&1 || true
    done
    # A real bundle at the repo root (the old `make`): a second copy with the same
    # bundle id makes LaunchServices and TCC pick either one.
    if [ -d "$REPO_LINK" ] && [ ! -L "$REPO_LINK" ]; then
        "$LSR" -u "$REPO_LINK" 2>/dev/null || true
        rm -rf "$REPO_LINK"
        ok "removed the repo-root build copy (now a link to $INSTALLED)"
    fi
    # helpers the app-mode setup copied into the cache; the installed bundle
    # ships its own (Contents/Resources/helpers-bin)
    rm -rf "$HOME/.cache/$APP_NAME/helpers"
    rm -f "$ROOT/.build/last-designated-req" "$ROOT/.build/screen-grant-needed"
}

# ---- deps: only what the build and the app actually use ------------------------
python_ok() {
    local p
    for p in /opt/homebrew/bin/python3 /usr/local/bin/python3; do
        [ -x "$p" ] && "$p" -c 'import sys; sys.exit(sys.version_info < (3, 11))' 2>/dev/null && return 0
    done
    return 1
}
deps() {
    xcode-select -p >/dev/null 2>&1 || { xcode-select --install || true; die "install the Xcode command line tools, then re-run"; }
    if ! command -v cargo >/dev/null; then
        command -v brew >/dev/null || die "cargo missing and no Homebrew — install Rust (https://rustup.rs), then re-run"
        brew install rust
    fi
    if ! python_ok; then
        command -v brew >/dev/null || die "python ≥ 3.11 missing and no Homebrew — install it, then re-run"
        brew install python
    fi
    ok "Xcode tools, cargo, python ≥ 3.11"
}

# ---- permissions ---------------------------------------------------------------
designated_req() { codesign -d -r- "$1" 2>&1 | sed -n 's/^designated => //p'; }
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
check_perms() {
    local req prev
    req="$(designated_req "$INSTALLED")"
    prev="$(cat "$STATE/designated-req" 2>/dev/null || true)"
    case "$req" in *cdhash*|"") warn "ad-hoc signature — every rebuild loses the privacy grants (add a codesigning cert)" ;; esac
    if [ "$req" = "$prev" ]; then
        ok "signature unchanged — existing privacy grants kept"
        return 0
    fi
    # Signature changed (first install, new cert): old grants are stale entries that
    # silently fail. Clear them so macOS asks fresh, then show where to grant.
    [ -n "$prev" ] && tccutil reset All "$BUNDLE_ID" >/dev/null 2>&1 || true
    mkdir -p "$STATE"
    printf '%s' "$req" > "$STATE/designated-req"
    warn "new signature — grant the permissions once:"
    open_panes
}

# ---- login item ---------------------------------------------------------------
install_agent() {
    [ -f "$QUICK_TEMPLATE" ] || die "missing $QUICK_TEMPLATE"
    mkdir -p "$HOME/Library/LaunchAgents"
    sed "s|__APP__|$INSTALLED|g" "$QUICK_TEMPLATE" > "$QUICK_AGENT_PLIST"
    plutil -lint "$QUICK_AGENT_PLIST" >/dev/null || die "bad plist $QUICK_AGENT_PLIST"
    launchctl bootstrap "$GUI" "$QUICK_AGENT_PLIST" 2>/dev/null || launchctl load "$QUICK_AGENT_PLIST"
    ok "login item $QUICK_AGENT_LABEL (Hyper+S / Hyper+X)"
}

# ---- commands ------------------------------------------------------------------
cmd_install() {
    need_sudo
    step "dependencies"
    deps
    step "build"
    # build BEFORE stopping anything: a failed build leaves the running app alone
    "$DIR/build-app.sh"
    step "stop"
    stop_all
    clean_legacy
    step "install $INSTALLED"
    sudo rm -rf "$INSTALLED"
    [ ! -e "$INSTALLED" ] || die "could not remove the old $INSTALLED"
    sudo ditto "$DIST" "$INSTALLED"
    sudo chown -R "$(id -un):admin" "$INSTALLED"
    xattr -cr "$INSTALLED" 2>/dev/null || true   # quarantine etc.; com.apple.provenance cannot be removed and is harmless
    codesign --verify --deep --strict "$INSTALLED" || die "the installed copy does not verify"
    "$LSR" -u "$DIST" 2>/dev/null || true          # one registered copy per bundle id
    "$LSR" -f "$INSTALLED"
    ln -sfn "$INSTALLED" "$REPO_LINK"
    printf 'mode=repo\n' > "$ROOT/.install"
    ok "installed"
    step "launch"
    install_agent
    # -n: without it LaunchServices just re-activates the quick agent instance the
    # login item started a moment ago, and the main (menu bar) app never launches
    open -n -g "$INSTALLED"
    ok "running"
    step "permissions"
    check_perms
    echo
    c 32 "done. Hyper+S palette · Hyper+X screenshot · menu bar wrench for Jira / health"
}

cmd_uninstall() {
    need_sudo
    step "stop"
    stop_all
    step "remove"
    local p
    while IFS= read -r p; do [ -n "$p" ] && rm -f "$p" && ok "removed ${p##*/}"; done < <(agent_plists)
    launchctl bootout "$GUI" "$JIRA_AGENT_PLIST" 2>/dev/null || true
    [ -f "$JIRA_AGENT_PLIST" ] && rm -f "$JIRA_AGENT_PLIST" && ok "removed ${JIRA_AGENT_PLIST##*/}"
    clean_legacy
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
    rm -rf "$STATE" "${TMPDIR:-/tmp}/$APP_NAME.lockdir"
    rm -f "$ROOT/.install"
    ok "caches removed (settings in ${WS_CONFIG_DIR:-~/.config/bansho-local} kept)"
}

case "${1:-}" in
    install)   cmd_install ;;
    uninstall) cmd_uninstall ;;
    stop)      stop_all ;;
    perms)     open_panes ;;
    *) sed -n '2,12p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
