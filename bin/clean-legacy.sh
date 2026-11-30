#!/usr/bin/env bash
# Remove leftovers of this app's earlier names (kitchen-sink, workspace-switcher): a still-running
# old quick agent keeps Hyper+S / Hyper+X (first registrant wins), so the new app never gets them
# and the palette shows the old config. Deleting the folder does not stop a running process.
# Idempotent; run by `make install`.
for old in kitchen-sink workspace-switcher; do
    pkill -f "$old.app/Contents/MacOS" 2>/dev/null
    pkill -f "/$old quick" 2>/dev/null
    for plist in "$HOME/Library/LaunchAgents/dev.danielbaker.$old".*.plist; do
        [ -f "$plist" ] || continue
        launchctl bootout "gui/$(id -u)" "$plist" 2>/dev/null
        rm -f "$plist"
        echo "removed old launch agent $(basename "$plist")"
    done
    for app in "/Applications/$old.app" "$HOME/Applications/$old.app"; do
        [ -d "$app" ] && { rm -rf "$app"; echo "removed $app"; }
    done
    tccutil reset All "dev.danielbaker.$old" >/dev/null 2>&1
done
exit 0
