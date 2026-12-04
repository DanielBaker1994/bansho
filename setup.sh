#!/usr/bin/env bash
# shellcheck disable=SC2088  # "~/..." in messages is display text
# setup.sh: bansho's machine steps; ships as bansho.app/Contents/Resources/setup.sh (~/.dotfiles/CONVENTIONS.md).
#   setup.sh install|check|permissions|stop|logs|uninstall   (~/.dotfiles/setup.sh apps runs install + permissions)
#   DRY=1 setup.sh install   print the commands only.  Settings in ~/external/bansho are never touched.
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"   # the repo, or bansho.app/Contents/Resources
. "$ROOT/install.conf"
export PATH="/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
APP="/Applications/$APP_NAME.app"
case "$ROOT" in *.app/Contents/Resources) APP="${ROOT%/Contents/Resources}" ;; esac
AGENTS="$HOME/Library/LaunchAgents"
GUI="gui/$(id -u)"
LEGACY="kitchen-sink workspace-switcher"   # this app's earlier names
PANES="AllFiles ScreenCapture Accessibility"
LSR=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister

# ---- shared helpers v1: identical in ~/.dotfiles/setup.sh and every app's setup.sh (setup.sh check compares) ----
ok() { printf '\033[32m  ✔ %s\033[0m\n' "$1"; }
bad() { printf '  \033[31m✘\033[0m %s%s\n' "$1" "${2:+$(printf '  \033[2m→ %s\033[0m' "$2")}"; }
warn() { printf '\033[33m  ! %s\033[0m\n' "$1"; }
dry() { [ "${DRY:-0}" = 1 ]; }
quote() { local c; c="$(printf '%q ' "$@")"; printf '%s' "${c% }"; }
show() { local c; c="$(quote "$@")"; printf '\033[2m  $ %s\033[0m\n' "${c//"$HOME"/\~}" >&2; }
# run CMD...: print the exact command, run it (DRY=1: print only); on failure print it to retry by hand
run() {
    local e
    show "$@"
    dry && return 0
    "$@" && return 0
    e=$?
    printf '\033[31m  ✘ exit %s. Retry by hand:\n    %s\033[0m\n' "$e" "$(quote "$@")" >&2
    return "$e"
}
# try CMD...: like run, but failing is fine (pkill with nothing running, unloading something not loaded)
try() { show "$@"; dry || "$@" >/dev/null 2>&1 || true; }
# ---- end shared helpers ----

# every login agent of this app and its old names (the quick agent has KeepAlive: boot out before killing)
agent_plists() { local n; for n in "$APP_NAME" $LEGACY; do ls "$AGENTS/dev.danielbaker.$n".*.plist 2>/dev/null; done; return 0; }
procs() {
    local n
    for n in "$APP_NAME" $LEGACY; do pgrep -f "$n\.app/Contents/MacOS/"; pgrep -f "/usr/bin/open -W .*$n\.app"; done | sort -u
}

# move_once FROM TO: a real folder/file FROM becomes TO, only when TO does not exist yet
move_once() { [ -e "$1" ] && [ ! -L "$1" ] && [ ! -e "$2" ] && { run mkdir -p "${2%/*}" && run mv "$1" "$2"; }; return 0; }

install() {
    local n f old="$HOME/.config/bansho-local" new="${WS_CONFIG_DIR:-$HOME/external/bansho}"
    # settings moved to ~/external/bansho (2026-12-03, CONVENTIONS.md): move an old folder once
    move_once "$old" "$new"
    # caches -> ~/Library/Caches/bansho, logs -> ~/Library/Logs/bansho (2026-12-03): move the old ones once
    move_once "$HOME/.cache/bansho" "$HOME/Library/Caches/bansho"
    for n in jira confluence notifications; do move_once "$HOME/.cache/$n" "$HOME/Library/Caches/bansho/$n"; done
    if [ -d "$WS_HOME_DEFAULT/logs" ] && [ ! -L "$WS_HOME_DEFAULT/logs" ]; then
        run mkdir -p "$HOME/Library/Logs/bansho"
        for f in "$WS_HOME_DEFAULT"/logs/*/*; do   # file by file: a day folder may exist on both sides
            [ -e "$f" ] || continue
            n="$HOME/Library/Logs/bansho/${f#"$WS_HOME_DEFAULT"/logs/}"
            [ -e "$n" ] && n="${n%.*}.from-config.${n##*.}"
            move_once "$f" "$n"
        done
        run rm -rf "$WS_HOME_DEFAULT/logs"
    fi
    # ~/.config/bansho: commands.toml rebuilt from this app + ~/external/bansho (exit 3: a repo-mode checkout, left alone)
    run "$APP/Contents/Resources/bin/setup-home.sh" app "$APP" || warn "~/.config/bansho not rebuilt (see above)"
    # the AI view has no rule files any more (2026-12-04: Polish + Open in Outlook, rules in dotfiles'
    # email_agent/CLAUDE.md): drop the shipped ones, then the folder if nothing of yours is left
    for n in grammar-check ask markdown-format email-polish reply; do [ -f "$WS_HOME_DEFAULT/rules/$n.md" ] && run rm -f "$WS_HOME_DEFAULT/rules/$n.md"; done
    [ -d "$WS_HOME_DEFAULT/rules" ] && [ -z "$(ls -A "$WS_HOME_DEFAULT/rules")" ] && run rmdir "$WS_HOME_DEFAULT/rules"
    for n in $LEGACY; do
        for f in "$AGENTS/dev.danielbaker.$n".*.plist; do [ -e "$f" ] && { try launchctl bootout "$GUI" "$f"; run rm -f "$f"; }; done
        [ -e "/Applications/$n.app" ] && run sudo rm -rf "/Applications/$n.app"
    done
    # login items: the quick agent (Hyper+S / Hyper+X) and main daemon (menu bar)
    run mkdir -p "$AGENTS" &&
        run cp "$APP/Contents/Resources/config/launchd/$QUICK_AGENT_LABEL.plist" "$QUICK_AGENT_PLIST" &&
        run sed -i '' "s|__APP__|$APP|g" "$QUICK_AGENT_PLIST" &&
        run cp "$APP/Contents/Resources/config/launchd/$DAEMON_AGENT_LABEL.plist" "$DAEMON_AGENT_PLIST" &&
        run sed -i '' "s|__APP__|$APP|g" "$DAEMON_AGENT_PLIST" || return 1
    try launchctl bootout "$GUI" "$QUICK_AGENT_PLIST"
    run launchctl bootstrap "$GUI" "$QUICK_AGENT_PLIST" || return 1
    try launchctl bootout "$GUI" "$DAEMON_AGENT_PLIST"
    run launchctl bootstrap "$GUI" "$DAEMON_AGENT_PLIST" || return 1
    # Ensure the main daemon is started immediately (idempotent if RunAtLoad already launched it).
    run open -n -g "$APP" --args background
}

main_pid() {
    local p cmd
    for p in $(pgrep -f "$APP/Contents/MacOS/" 2>/dev/null); do
        cmd="$(ps -o command= -p "$p" 2>/dev/null)"
        case "$cmd" in *"MacOS/$APP_NAME quick"*) continue ;; esac
        echo "$p"; return 0
    done
    return 1
}

check() {
    local n=0 mode
    mode="$(sed -n 's/^mode=//p' "$WS_HOME_DEFAULT/.install" 2>/dev/null)"
    [ "$mode" = app ] && ok "~/.config/bansho is the app's home (mode=app)" ||
        { bad "~/.config/bansho mode=${mode:-missing}" "$0 install"; n=1; }
    launchctl print "$GUI/$QUICK_AGENT_LABEL" >/dev/null 2>&1 && ok "quick login item loaded (Hyper+S / Hyper+X)" ||
        { bad "quick login item not loaded" "$0 install"; n=1; }
    [ -f "$DAEMON_AGENT_PLIST" ] && ok "main login item installed (menu bar)" ||
        { bad "main login item missing" "$0 install"; n=1; }
    pgrep -qf "$APP/Contents/MacOS/$APP_NAME quick" && ok "quick agent running" ||
        { bad "quick agent not running" "$0 install"; n=1; }
    main_pid >/dev/null && ok "main app running (menu bar)" ||
        { bad "main app not running" "open -n -g $APP --args background"; n=1; }
    # AI view: Polish + Open in Outlook both run dotfiles' mdgen (optional: the rest works without)
    [ -x "$HOME/.local/bin/mdgen" ] && ok "AI view: ~/.local/bin/mdgen (Polish, Open in Outlook)" ||
        warn "AI view: ~/.local/bin/mdgen missing, Polish + Open in Outlook off  → ~/.dotfiles/setup.sh fix"
    return "$n"
}

# one privacy pane at a time; grants are keyed to the signing cert, so this is needed once per Mac
permissions() {
    local p
    for p in $PANES; do
        echo "  Turn ON $APP_NAME in Privacy & Security ▸ $p (not listed? drag it in from the Finder window)."
        run open "x-apple.systempreferences:com.apple.preference.security?Privacy_$p"
        run open -R "$APP"
        if ! dry && [ -t 0 ] && [ "${YES_ALL:-0}" != 1 ]; then read -r -p "    Enter when done… " _ || true; fi
    done
}

# logs: the newest day's log files (~/Library/Logs/bansho/YYYY_MM_DD; the checkout's logs/ in repo mode)
logs() {
    local d="$HOME/Library/Logs/bansho" day
    [ -e "$ROOT/bin/build-app.sh" ] && d="$ROOT/logs"
    day="$(ls -d "$d"/????_??_?? 2>/dev/null | tail -1)"
    if [ -n "$day" ]; then ls "$day"/*.log 2>/dev/null; else echo "$d/$(date +%Y_%m_%d)/daemon.log"; fi
    return 0
}

stop() {
    local p pids
    while IFS= read -r p; do [ -n "$p" ] && try launchctl bootout "$GUI" "$p"; done < <(agent_plists)
    pids="$(procs)"
    [ -n "$pids" ] || return 0
    # shellcheck disable=SC2086  # one pid per word
    try kill $pids
    dry && return 0
    for _ in $(seq 30); do [ -z "$(procs)" ] && return 0; sleep 0.1; done
    # shellcheck disable=SC2046  # one pid per word
    try kill -9 $(procs)
}

uninstall() {
    local p d
    stop
    while IFS= read -r p; do [ -n "$p" ] && run rm -f "$p"; done < <(agent_plists)
    try launchctl bootout "$GUI" "$JIRA_AGENT_PLIST"
    [ -f "$JIRA_AGENT_PLIST" ] && run rm -f "$JIRA_AGENT_PLIST"
    [ -e "$APP" ] && { try "$LSR" -u "$APP"; run sudo rm -rf "$APP"; }
    try tccutil reset All "$BUNDLE_ID"
    for d in $CACHE_DIRS; do
        case "$d" in "" | / | "$HOME" | "$HOME/") continue ;; esac
        [ -e "$d" ] && run rm -rf "$d"
    done
    for p in $RUNTIME_FILES "${TMPDIR:-/tmp}"/ks-quick.sock "${TMPDIR:-/tmp}"/ws-notes.sock "${TMPDIR:-/tmp}/$APP_NAME.lockdir"; do
        [ -e "$p" ] && run rm -rf "$p"
    done
    echo "Kept your settings: ${WS_CONFIG_DIR:-~/external/bansho}"
}

case "${1:-}" in
    install) install ;;
    check) check ;;
    permissions) permissions ;;
    stop) stop ;;
    logs) logs ;;
    uninstall) uninstall ;;
    *) sed -n '3,5p' "$0" >&2; exit 2 ;;
esac
