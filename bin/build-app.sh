#!/usr/bin/env bash
# build-app.sh — compile rust/ and assemble ONE signed, self-contained bundle:
#   .build/dist/bansho.app
#
#   build-app.sh           build (cargo is incremental, the bundle is always fresh)
#   build-app.sh --stale   exit 0 when sources are newer than the bundle (no build)
#
# Never touches /Applications or running processes: `make install`
# (~/.dotfiles/apps/apps-update.sh) owns that. This file's existence is also the "repo mode"
# marker read by pylib/log_hub.py, settings_hub/paths.py and ks-core paths.rs.
set -euo pipefail
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
ROOT="$(cd "$DIR/.." && pwd -P)"
. "$ROOT/install.conf"
export PATH="/opt/homebrew/bin:/usr/local/bin:$PATH"

# NOTE: do NOT export MACOSX_DEPLOYMENT_TARGET=$MACOS_MIN here — the Homebrew
# rustc produces a corrupt proc-macro dylib for that target.
export CARGO_TARGET_DIR="$ROOT/.build/rust-target"
APP="$ROOT/.build/dist/$APP_NAME.app"
BIN="$APP/Contents/MacOS/$APP_NAME"
RES="$APP/Contents/Resources"

stale() {
    [ -x "$BIN" ] || return 0
    [ -n "$(find "$ROOT/rust" -path "$ROOT/rust/target" -prune -o \
        \( -name '*.rs' -o -name '*.toml' -o -name 'Cargo.lock' \) -newer "$BIN" -print 2>/dev/null | head -1)" ] && return 0
    for f in "$ROOT/Info.plist" "$ROOT/install.conf" "$ROOT/entitlements.plist"; do
        [ "$f" -nt "$BIN" ] && return 0
    done
    return 1
}
case "${1:-}" in
    --stale) stale; exit $? ;;
    "") ;;
    *) echo "usage: build-app.sh [--stale]" >&2; exit 2 ;;
esac

"$DIR/check-macos.sh"
command -v cargo >/dev/null || { echo "build-app: cargo not found — run: brew install rust" >&2; exit 1; }

# Stable signing identity keeps TCC grants (Full Disk Access, Screen Recording,
# Accessibility, mic) sticky across rebuilds: DEVELOPER_ID > a Developer ID
# Application cert > the first valid codesigning cert > ad-hoc (grants reset
# on every build). Same rule as murmur's Makefile — both apps share the cert.
sign_id() {
    [ -n "${DEVELOPER_ID:-}" ] && { echo "$DEVELOPER_ID"; return; }
    local ids id
    ids="$(security find-identity -v -p codesigning 2>/dev/null || true)"
    id="$(printf '%s\n' "$ids" | grep "Developer ID Application" | head -1 | sed -E 's/.*"(.*)".*/\1/' || true)"
    [ -n "$id" ] || id="$(printf '%s\n' "$ids" | grep '"' | head -1 | sed -E 's/.*"(.*)".*/\1/' || true)"
    echo "${id:--}"
}
SIGN="$(sign_id)"

# Version = APP_VERSION's major.minor + the commit count (1.0.<n>): every release is a
# new version, so an installed app re-runs its home setup (bin/setup-home.sh: re-seeds
# defaults it can, keeps user edits) on the first launch after `apps-update`.
VERSION="${APP_VERSION%.*}.$(git -C "$ROOT" rev-list --count HEAD 2>/dev/null || echo 0)"

# ---- compile -----------------------------------------------------------------
LOG="$(mktemp "${TMPDIR:-/tmp}/bansho-cargo.XXXXXX")"
echo "cargo build --release …"
if ! (cd "$ROOT/rust" && cargo build --release -p ws-rs -p ws-helpers) >"$LOG" 2>&1; then
    grep -E 'error(\[|:)' -A6 "$LOG" >&2 || tail -40 "$LOG" >&2
    echo "build-app: cargo build failed (full log: $LOG)" >&2
    exit 1
fi
rm -f "$LOG"

# ---- assemble a fresh bundle (never patch an old one: no stale signatures) ---
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$RES/bin" "$RES/helpers-bin"
cp "$CARGO_TARGET_DIR/release/$APP_NAME" "$BIN"
chmod 755 "$BIN"
printf 'APPL????' > "$APP/Contents/PkgInfo"

cp "$ROOT/Info.plist" "$APP/Contents/Info.plist"
pl_set() {
    /usr/libexec/PlistBuddy -c "Add :$1 string $2" "$APP/Contents/Info.plist" >/dev/null 2>&1 \
        || /usr/libexec/PlistBuddy -c "Set :$1 $2" "$APP/Contents/Info.plist" >/dev/null
}
pl_set CFBundleShortVersionString "$VERSION"
pl_set CFBundleVersion "$VERSION"
pl_set LSMinimumSystemVersion "$MACOS_MIN"
pl_set CFBundleIconFile AppIcon

# icon: cached in .build, re-rendered only when app_icon.png changes
ICNS="$ROOT/.build/AppIcon.icns"
if [ -f "$ROOT/app_icon.png" ] && { [ ! -f "$ICNS" ] || [ "$ROOT/app_icon.png" -nt "$ICNS" ]; }; then
    set_dir="$(mktemp -d)/AppIcon.iconset"; mkdir -p "$set_dir"
    for n in 16 32 128 256 512; do
        sips -z "$n" "$n" "$ROOT/app_icon.png" --out "$set_dir/icon_${n}x${n}.png" >/dev/null
        sips -z $((n * 2)) $((n * 2)) "$ROOT/app_icon.png" --out "$set_dir/icon_${n}x${n}@2x.png" >/dev/null
    done
    iconutil -c icns "$set_dir" -o "$ICNS"
    rm -rf "$(dirname "$set_dir")"
fi
[ -f "$ICNS" ] && cp "$ICNS" "$RES/AppIcon.icns"

# resources: tracked + untracked-but-not-ignored files only (no caches, no junk)
for d in $RESOURCE_LINK_DIRS $RESOURCE_SEED_DIRS; do
    { [ "$d" = bin ] || [ ! -d "$ROOT/$d" ]; } && continue
    (cd "$ROOT" && git ls-files -co --exclude-standard -- "$d") | while IFS= read -r f; do
        mkdir -p "$RES/$(dirname "$f")"
        cp -p "$ROOT/$f" "$RES/$f"
    done
done
for f in $RESOURCE_BIN; do cp -p "$ROOT/bin/$f" "$RES/bin/$f"; done
# winwatch (Find Window PID): compiled here; winwatch.sh would otherwise build it inside the signed app
swiftc -O "$ROOT/bin/winwatch.swift" -o "$RES/bin/winwatch"
for f in $RESOURCE_FILES; do cp -p "$ROOT/$f" "$RES/$f"; done
sed -i '' "s/^APP_VERSION=.*/APP_VERSION=\"$VERSION\"/" "$RES/install.conf"   # setup-home's marker
for h in $HELPER_BINS; do cp -p "$CARGO_TARGET_DIR/release/$h" "$RES/helpers-bin/$h"; done
awk '
    /^\[/ { sec = $0 }
    /^config[ \t]*=.*fake\.json/ { next }
    /^vim-bin[ \t]*=/ { print "vim-bin = \"nvim\""; next }
    # Jira needs a site + token first: off until "Enable Jira" in the menu
    sec == "[jira]" && /^enabled[ \t]*=/ { print "enabled = false"; next }
    # /screenshot: the Flameshot defaults, not the owner flameshot.ini
    # (no apostrophes in here: this awk program is single-quoted)
    sec == "[screenshot]" && /^contrast-opacity[ \t]*=/ { print "contrast-opacity = 190"; next }
    sec == "[screenshot]" && /^draw-color[ \t]*=/ { print "draw-color = \"#ff0000\""; next }
    sec == "[screenshot]" && /^save-path[ \t]*=/ { print "save-path = \"~/Desktop\""; next }
    sec == "[screenshot]" && /^start-mode[ \t]*=/ { print "start-mode = \"screenshot\""; next }
    { print }' "$ROOT/commands.toml" > "$RES/commands.default.toml"
printf '%s\n' "$VERSION" > "$RES/VERSION"

# ---- sign ----------------------------------------------------------------------
# Garbage that makes codesign refuse or leaves a stale signature: caches, Finder
# files, half-written *.cstemp from a killed codesign, and extended attributes
# ("resource fork, Finder information, or similar detritus not allowed").
find "$APP" \( -name '__pycache__' -o -name '.DS_Store' -o -name '*.cstemp' -o -name '*.pyc' \) -prune -exec rm -rf {} +
xattr -cr "$APP"

OPTS=(--force --sign "$SIGN" --timestamp=none)
case "$SIGN" in *"Developer ID Application"*) OPTS=(--force --sign "$SIGN" --timestamp --options runtime) ;; esac
quiet() { "$@" 2> >(grep -v 'replacing existing signature' >&2); }   # cargo's linker signature
for h in "$RES/helpers-bin/"* "$RES/bin/winwatch"; do quiet codesign "${OPTS[@]}" "$h"; done
quiet codesign "${OPTS[@]}" --identifier "$BUNDLE_ID" --entitlements "$ROOT/entitlements.plist" "$APP"
codesign --verify --deep --strict "$APP"
if [ "$SIGN" = - ]; then SIGNED=ad-hoc; else SIGNED="stable local cert"; fi
echo "built $APP $VERSION  [signed: $SIGNED]"
[ "$SIGN" = - ] && echo "  ! ad-hoc signature: macOS will re-ask for every permission after each build" >&2
exit 0
