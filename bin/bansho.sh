#!/bin/bash
# /bin/bash, not `env bash`: every Hyper+S / Hyper+X press starts this script,
# and Homebrew's bash 5 takes ~7 ms to start against ~2.6 ms (bash 3.2 is
# enough here). One subshell, no `dirname`: forks are the press's cost.
set -uo pipefail
case "${BASH_SOURCE[0]}" in */*) _here="${BASH_SOURCE[0]%/*}" ;; *) _here=. ;; esac
ROOT="$(cd -P "$_here/.." && pwd -P)"
DIR="$ROOT/bin"
. "$ROOT/install.conf"
APP="$ROOT/$APP_NAME.app"
BUNDLED=0
case "$ROOT" in *.app/Contents/Resources) BUNDLED=1; APP="${ROOT%/Contents/Resources}" ;; esac
[ -L "$APP" ] && APP="$(readlink "$APP")"
BIN="${WS_BIN:-$APP/Contents/MacOS/$APP_NAME}"
# WS_BIN (dev/gate) points at another bundle's executable: follow it so the
# LaunchServices `open` calls below launch the same app the ping uses.
case "$BIN" in *.app/Contents/MacOS/*) APP="${BIN%/Contents/MacOS/*}" ;; esac
TMP="${TMPDIR:-/tmp}"
MODE="${1:-}"

if [ "$MODE" = "jira-poll" ]; then
    exec "$BIN" jira-poll "${2:-toggle}"
fi

# WS_DEBUG=1 logs the launch steps to logs/YYYY_MM_DD/launch.log
LOG(){
  if [ "${WS_DEBUG:-}" = "1" ]; then
    _log_date=$(date '+%Y_%m_%d')
    _log_dir="$HOME/Library/Logs/bansho/$_log_date"; [ -e "$ROOT/bin/build-app.sh" ] && _log_dir="$ROOT/logs/$_log_date"
    mkdir -p "$_log_dir" 2>/dev/null || true
    echo "$(date '+%H:%M:%S') $*" >>"$_log_dir/launch.log"
  fi
}

# In a checkout, $ROOT/bansho.app is a symlink to /Applications/bansho.app
# (made by `make install`); follow it so pgrep/open see the real bundle path.
# Nothing is ever built from here: a missing app means `make install`.
build() {
    [ -x "$BIN" ] && return 0
    echo "bansho.sh: $APP is not installed — run: make install" >&2
    exit 1
}

# Hyper+S (palette) and Hyper+X (screenshot) belong to the QUICK AGENT
# (`bansho quick`, its own socket $TMPDIR/ks-quick.sock): a small
# resident process of the same signed bundle that works with the main app not
# running. On a running agent a press is one socket write. With no agent
# answering, start it through LaunchServices (TCC) with the press as its first
# action — no lock (the agent's own lock makes a second `open -n` hand its
# action over and exit). The main app is not involved.
if [ "${WS_BUILD_ONLY:-}" != "1" ]; then
    case "$MODE" in
    "")
        "$BIN" quick-toggle >/dev/null 2>&1 && exit 0
        start=show ;;
    screenshot)
        "$BIN" quick-screenshot "${@:2}" >/dev/null 2>&1 && exit 0
        start=screenshot ;;
    *) start="" ;;
    esac
    if [ -n "$start" ]; then
        [ -x "$BIN" ] || build
        LOG "quick agent not answering -> starting it ($start)"
        open -n -g "$APP" --args quick "$start" >/dev/null 2>&1 || LOG "LaunchServices launch FAILED — TCC grants will be broken"
        exit 0
    fi
fi

# Stop stray MAIN-app processes but spare the quick agent (argv `quick`),
# which must outlive the main app being restarted.
kill_main() {
    local p cmd
    for p in $(pgrep -f "$APP/Contents/MacOS" 2>/dev/null); do
        cmd=$(ps -o command= -p "$p" 2>/dev/null)
        case "$cmd" in *"MacOS/$APP_NAME quick"*) continue ;; esac
        kill "$p" 2>/dev/null
    done
    return 0
}

export PATH="/opt/homebrew/bin:/usr/local/bin:$PATH"

LOCK="$TMP/bansho.lockdir"
if ! mkdir "$LOCK" 2>/dev/null; then
    if [ -d "$LOCK" ] && [ "$(find "$LOCK" -mmin +1 2>/dev/null)" = "$LOCK" ]; then
        rm -rf "$LOCK"
        mkdir "$LOCK" 2>/dev/null || exit 0
    else
        exit 0
    fi
fi
trap 'rmdir "$LOCK" 2>/dev/null' EXIT

if [ "${WS_BUILD_ONLY:-}" = "1" ] || [ ! -x "$BIN" ]; then
    build
fi

# Build-only mode (installer): rebuild + re-grant TCC, then stop. The window
# is launched by the user afterwards (installer Done screen).
if [ "${WS_BUILD_ONLY:-}" = "1" ]; then
    exit 0
fi

# `bansho.sh quick [show|screenshot]`: just (re)start the quick agent.
case "$MODE" in quick)
    if ! "$BIN" quick-state >/dev/null 2>&1; then
        build
        open -n -g "$APP" --args quick "${2:-}" >/dev/null 2>&1 || LOG "LaunchServices launch FAILED"
    fi
    exit 0
esac

case "$MODE" in open|window|jira|files|confluence|ai)
    LOG "== invoke MODE=$MODE =="
    # ping the running daemon; launch a command-first daemon if there is none
    if WS_PING_ONLY=1 "$BIN" "$MODE" >/dev/null 2>&1; then
        LOG "daemon ping: delivered"
    else
        build
        # LaunchServices launch: macOS then attributes microphone/speech TCC
        # to the APP BUNDLE. A nohup child of the hotkey tool's shell inherits that
        # shell as its responsible process, so the bundle's mic grant never
        # applies and voice stays dead for the whole session.
        LOG "daemon ping: FAILED -> launching fresh daemon via LaunchServices ($MODE)"
        # drop any zombie/stale daemon (a pre-fix daemon keeps its broken
        # attribution and would answer future pings forever); the quick
        # agent is spared
        kill_main
        # cold start: "window" opens the first view, files —
        # the CLI client (rust/ws-rs/src/app/cli.rs) maps it
        if ! open -n -g "$APP" --args "$MODE" >/dev/null 2>&1; then
            LOG "LaunchServices launch FAILED — voice permissions will be broken"
        fi
    fi
    exit 0
esac

echo "bansho.sh: unknown mode '$MODE'" >&2
LOG "unknown mode '$MODE'"
exit 2
