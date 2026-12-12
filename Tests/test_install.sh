#!/usr/bin/env bash
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
. "$ROOT/install.conf"
DIST="$ROOT/.build/dist/$APP_NAME.app"
[ -d "$DIST" ] || { echo "no dist bundle — run make first" >&2; exit 2; }

T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
export HOME="$T/home"
export WS_NO_SERVICES=1
unset WS_HOME WS_LINK_ROOT
mkdir -p "$HOME/.config" "$T/Applications"
APP="$T/Applications/$APP_NAME.app"
cp -Rp "$DIST" "$APP"
WSH="$HOME/.config/bansho"
SETUP="$APP/Contents/Resources/bin/setup-home.sh"

PASS=0; FAIL=0
t() {
    local d="$1"; shift
    if "$@" >/dev/null 2>&1; then PASS=$((PASS + 1)); printf '  \033[32m✔\033[0m %s\n' "$d"
    else FAIL=$((FAIL + 1)); printf '  \033[31m✘ %s\033[0m\n' "$d"; fi
}
is_link_to() { [ -L "$1" ] && [ "$(realpath "$1")" = "$(realpath "$2")" ]; }
real_file()  { [ -f "$1" ] && [ ! -L "$1" ]; }

echo "fresh app install"
OUT="$(bash "$SETUP" app "$APP")"
t "setup-home app succeeds" grep -q '^result=ok' <<<"$OUT"
t "commands.toml is a real file in the home" real_file "$WSH/commands.toml"
t "no personal note paths in the default" bash -c "! grep -q 'ZimaSetup\|fake.json' '$WSH/commands.toml'"
t "config seeded" real_file "$WSH/config/paths.ignore"
t "configs are copies, not links into the app" real_file "$WSH/config/paths.ignore"
t "bin resolves into the bundle" is_link_to "$WSH/bin" "$APP/Contents/Resources/bin"
t "jira resolves into the bundle" test -f "$WSH/jira/jira_poll.py"
t "pylib + settings_hub resolve into the bundle" test -f "$WSH/pylib/config_text.py" -a -f "$WSH/settings_hub/cli.py"
t "ws-settings reads the home's commands.toml" \
    test "$("$WSH/bin/ws-settings" get settings-hub.window-title 2>/dev/null)" = ws-settings
t "ws-settings lists the app's keys" bash -c "'$WSH/bin/ws-settings' keys --layer app --json | grep -q '\"layer\": \"app\"'"
t "no __pycache__ written into the bundle" test -z "$(find "$APP" -name __pycache__ -print -quit)"
t "hotkey path reaches the binary" test -x "$WSH/$APP_NAME.app/Contents/MacOS/$APP_NAME"
t "marker says app" grep -q '^mode=app' "$WSH/.install"
t "owner = app" test "$(bash "$SETUP" status)" = app

echo "re-run"
BEFORE="$(cat "$WSH/.install")"
bash "$SETUP" app "$APP" >/dev/null
t "marker unchanged" test "$BEFORE" = "$(cat "$WSH/.install")"

echo "moved app"
mkdir -p "$T/Elsewhere"
mv "$APP" "$T/Elsewhere/"
APP="$T/Elsewhere/$APP_NAME.app"; SETUP="$APP/Contents/Resources/bin/setup-home.sh"
t "links dangle before healing" test ! -e "$WSH/bin/setup-home.sh"
bash "$SETUP" app "$APP" >/dev/null
t "links heal" test -f "$WSH/bin/setup-home.sh"
t "marker follows the app" grep -q "^app=$APP\$" "$WSH/.install"

echo "new version: seeded files"
echo "my own line" >> "$WSH/config/paths.ignore"
RES="$APP/Contents/Resources"
echo "# new default" >> "$RES/config/paths.ignore"
echo "<!-- new default -->" >> "$RES/config/launchd/dev.danielbaker.bansho.daemon.plist"
sed -i '' 's/^APP_VERSION=.*/APP_VERSION="9.9.9"/' "$RES/install.conf"
OUT="$(bash "$SETUP" app "$APP")"
t "edited seed kept" grep -q 'my own line' "$WSH/config/paths.ignore"
t "its new default written beside it" grep -q 'new default' "$WSH/config/paths.ignore.new"
t "reported to the caller" grep -q '^new=.*paths.ignore.new' <<<"$OUT"
t "untouched seed follows the default" grep -q 'new default' "$WSH/config/launchd/dev.danielbaker.bansho.daemon.plist"

echo "commands.toml is app-owned"
LOCAL="$HOME/external/bansho"
t "built from the app" bash -c "head -1 '$WSH/commands.toml' | grep -q '^# GENERATED'"
mkdir -p "$LOCAL"
printf '[screenshot]\nsave-path = "~/Shots"\n' > "$LOCAL/commands.toml"
echo 'hand = "edit"' >> "$WSH/commands.toml"
sed -i '' 's/^APP_VERSION=.*/APP_VERSION="9.9.10"/' "$RES/install.conf"
bash "$SETUP" app "$APP" >/dev/null
t "a hand edit is dropped on install" bash -c "! grep -q 'hand = ' '$WSH/commands.toml'"
t "the override's keys are laid on top" grep -q 'save-path = "~/Shots"' "$WSH/commands.toml"
t "app settings come from the app" grep -q '^start-mode = "text"' "$WSH/commands.toml"

echo "old hand-kept commands.toml: personal keys move to the override"
rm "$LOCAL/commands.toml"
grep -v '^# GENERATED' "$RES/commands.default.toml" | sed -e '/^\[jira\]/,/^\[/ s/^enabled = false/enabled = true/' \
    -e 's|^save-path = .*|save-path = "/private/tmp"|' -e 's|^contrast-opacity = .*|contrast-opacity = 42|' > "$WSH/commands.toml"
sed -i '' 's/^APP_VERSION=.*/APP_VERSION="9.9.11"/' "$RES/install.conf"
OUT="$(bash "$SETUP" app "$APP")"
t "jira switch moved" grep -q '^enabled = true' "$LOCAL/commands.toml"
t "save path moved" grep -q 'save-path = "/private/tmp"' "$LOCAL/commands.toml"
t "an app setting is not moved" bash -c "! grep -q contrast-opacity '$LOCAL/commands.toml'"
t "the old file is kept" test -f "$WSH/commands.toml.pre-app-owned"
t "reported" grep -q '^config=moved to override: \[jira\] enabled' <<<"$OUT"
t "version recorded" grep -q '^version=9.9.11' "$WSH/.install"

echo "jira + confluence tokens and downloaded data survive reinstall"
mkdir -p "$LOCAL/jira/cache" "$LOCAL/jira/jira_json" "$LOCAL/confluence/cache"
printf '{"site":"https://jira.work","token":"secret-jira"}\n' > "$LOCAL/jira/config.json"
printf '{"issues":{"PRO-1":{}}}\n' > "$LOCAL/jira/cache/jiras.json"
printf '[{"key":"PRO-1"}]\n' > "$LOCAL/jira/jira_json/all.json"
printf '{"site":"https://conf.work","token":"secret-conf"}\n' > "$LOCAL/confluence/config.json"
printf '[jira]\nsources = "~/Library/Caches/bansho/jira_json"\n' > "$LOCAL/commands.toml"
sed -i '' 's/^APP_VERSION=.*/APP_VERSION="9.9.12"/' "$RES/install.conf"
OUT="$(bash "$SETUP" app "$APP")"
t "jira token untouched" grep -q 'secret-jira' "$LOCAL/jira/config.json"
t "confluence token untouched" grep -q 'secret-conf' "$LOCAL/confluence/config.json"
t "downloaded jira cache untouched" grep -q 'PRO-1' "$LOCAL/jira/cache/jiras.json"
t "downloaded jira tabs untouched" grep -q 'PRO-1' "$LOCAL/jira/jira_json/all.json"
t "jira stays enabled when config.json exists" awk '/^\[jira\]/{f=1;next}/^\[/{f=0}f && /^enabled = true/{ok=1}END{exit !ok}' "$WSH/commands.toml"
t "legacy sources cache path upgraded to external/bansho" grep -q 'sources = "~/external/bansho/jira/jira_json"' "$WSH/commands.toml"
t "stale legacy sources dropped from override" bash -c "! grep -q 'Library/Caches/bansho/jira_json' '$LOCAL/commands.toml'"

echo "non-destructive merge_dir from old homes (never overwrites existing tokens)"
mkdir -p "$HOME/.config/bansho-local/jira" "$HOME/Library/Caches/bansho/jira" "$HOME/Library/Caches/bansho/jira_boards" "$HOME/Library/Caches/bansho/confluence"
printf '{"site":"https://old.jira","token":"OLD-MUST-NOT-OVERWRITE"}\n' > "$HOME/.config/bansho-local/jira/config.json"
printf '{"project_keys":["PRO"]}\n' > "$HOME/.config/bansho-local/jira/team.json"
printf '{"ok":true}\n' > "$HOME/Library/Caches/bansho/jira/status.json"
printf '[{"id":1}]\n' > "$HOME/Library/Caches/bansho/jira_boards/board-1.json"
printf '{"cached":1}\n' > "$HOME/Library/Caches/bansho/confluence/page.json"
bash -c "
  set -uo pipefail
  source <(sed -n '/^ok()/,/^install()/p' '$RES/setup.sh' | sed '\$d')
  merge_dir '$HOME/.config/bansho-local' '$LOCAL'
  merge_dir '$HOME/Library/Caches/bansho/jira' '$LOCAL/jira/cache'
  merge_dir '$HOME/Library/Caches/bansho/jira_boards' '$LOCAL/jira/jira_boards'
  merge_dir '$HOME/Library/Caches/bansho/confluence' '$LOCAL/confluence/cache'
" >/dev/null
t "existing jira token NOT overwritten by old copy" grep -q 'secret-jira' "$LOCAL/jira/config.json"
t "missing team.json merged from old home" grep -q 'project_keys' "$LOCAL/jira/team.json"
t "downloaded jira status merged from old cache" test -f "$LOCAL/jira/cache/status.json"
t "downloaded jira boards merged from old cache" test -f "$LOCAL/jira/jira_boards/board-1.json"
t "downloaded confluence cache merged from old cache" test -f "$LOCAL/confluence/cache/page.json"

echo "stack: config links"
OUT="$(bash "$SETUP" stack 2>&1)"
t "stack succeeds" grep -q 'result=ok' <<<"$OUT"
t "helpers precompiled into the cache" test -x "$HOME/Library/Caches/bansho/helpers/dock_badges"
t "symlinks --check passes" env WS_LINK_ROOT="$WSH" bash "$RES/symlinks.sh" --check

echo "preflight"
sed -i '' 's|^mdgen-bin *=.*|mdgen-bin = "/nonexistent/mdgen"|' "$WSH/commands.toml"
JSON="$(bash "$RES/bin/preflight.sh" --json --mode app --app "$APP")"; RC=$?
t "valid JSON" python3 -c 'import json,sys; json.loads(sys.argv[1])' "$JSON"
t "missing email agent is a warning" python3 -c '
import json, sys
c = {x["id"]: x for x in json.loads(sys.argv[1])["checks"]}["email-agent"]
assert c["ok"] is False and c["level"] == "warn" and "AI view" in c["fix"]' "$JSON"
t "and does not fail the preflight" python3 -c '
import json, sys
d = json.loads(sys.argv[1])
bad = [x["id"] for x in d["checks"] if x["level"] == "required" and not x["ok"]]
assert (int(sys.argv[2]) == 0) == (not bad)
assert "email-agent" not in bad' "$JSON" "$RC"
JSON="$(bash "$RES/bin/preflight.sh" --json --mode app --app "/Volumes/ws/$APP_NAME.app")"
t "running from the disk image is required-failed" python3 -c '
import json, sys
c = {x["id"]: x for x in json.loads(sys.argv[1])["checks"]}["location"]
assert not c["ok"] and c["level"] == "required" and c["action"] == "move-app"' "$JSON"
t "setup-home refuses the disk image" bash -c "! bash '$SETUP' app '/Volumes/ws/$APP_NAME.app'"

echo "app -> repo"
REPO="$T/checkout"
mkdir -p "$REPO/bin" "$REPO/.git"
cp "$ROOT/install.conf" "$ROOT/symlinks.sh" "$REPO/"
cp "$ROOT/bin/setup-home.sh" "$REPO/bin/"
cp -R "$ROOT/config" "$REPO/config"
echo "# the checkout's config" > "$REPO/commands.toml"
echo "# edited in the app install" >> "$WSH/commands.toml"
t "repo refuses while the app owns the home" bash -c "! bash '$REPO/bin/setup-home.sh' repo 2>/dev/null"
t "the app's home is untouched" grep -q 'edited in the app install' "$WSH/commands.toml"
rm -rf "$WSH"   # the user removes it by hand
t "repo takes the empty home" bash "$REPO/bin/setup-home.sh" repo
ROOT="$REPO" bash "$REPO/symlinks.sh" --fix >/dev/null 2>&1
t "home links to the checkout" is_link_to "$WSH" "$REPO"
t "owner = repo" test "$(bash "$REPO/bin/setup-home.sh" status)" = repo

echo "repo -> app"
OUT="$(bash "$SETUP" app "$APP")"; RC=$?
t "a checkout is left alone" test "$RC" = 3
t "still the link" is_link_to "$WSH" "$REPO"
echo "# edited in the checkout" >> "$REPO/config/paths.ignore"
OUT="$(bash "$SETUP" app "$APP" --switch)"
t "--switch hands over" grep -q '^result=ok' <<<"$OUT"
t "home is a real directory" bash -c "[ -d '$WSH' ] && [ ! -L '$WSH' ]"
t "the checkout is kept" test -f "$REPO/commands.toml"
t "its commands.toml kept as a backup" grep -q "the checkout's config" "$WSH/commands.toml.pre-app-owned"
t "the app's own config is used" bash -c "head -1 '$WSH/commands.toml' | grep -q '^# GENERATED'"
t "its config edits carried over" grep -q 'edited in the checkout' "$WSH/config/paths.ignore"
t "the checkout itself is untouched by the app" test ! -e "$REPO/bin/jira"
bash "$SETUP" stack >/dev/null 2>&1

echo "repo -> app (the checkout IS the home)"
rm -rf "$WSH"; cp -R "$REPO" "$WSH"
t "--switch refuses a real checkout" bash -c "! bash '$SETUP' app '$APP' --switch 2>/dev/null"
t "the checkout is not moved" test -d "$WSH/.git"
bash "$SETUP" stack >/dev/null 2>&1
t "stack from the app never moves the checkout" bash -c "[ -d '$WSH/.git' ] && [ ! -L '$WSH' ]"
t "nothing renamed beside it" bash -c "! ls -d '$WSH'.repo-* 2>/dev/null"

printf '\n%d passed, %d failed\n' "$PASS" "$FAIL"
[ "$FAIL" = 0 ]
