"""app_config.py - the installed app's commands.toml is app-owned.

    python3 app_config.py DEFAULT DST OVERRIDE

DST (~/.config/bansho/commands.toml) is rebuilt on every install from the
app's own DEFAULT (Contents/Resources/commands.default.toml) with the personal
OVERRIDE (~/external/bansho/commands.toml: tokens, paths, pins) laid on
top. App settings live in the app, not in an external file.

The first time it meets an old hand-kept DST (no GENERATED header), personal
keys that differ from DEFAULT (path values, [jira]/[confluence] enabled) move
to OVERRIDE; DST is kept as DST.pre-app-owned. Prints what it did.
"""
import os
import sys

from config_text import config_entry, config_section_header, config_setting

HEADER = ("# GENERATED on install from the app + ~/external/bansho/commands.toml. "
          "Edits here are lost; personal keys (tokens, paths) go in that override.")
PERSONAL_KEYS = {
    ("jira", "enabled"),
    ("jira", "config"),
    ("confluence", "enabled"),
    ("confluence", "config"),
}
LEGACY_JIRA_SOURCES = {
    "~/.cache/kitchen-sink/jira_json",
    "~/.cache/bansho/jira_json",
    "~/Library/Caches/bansho/jira_json",
}


def unquote(value):
    v = value.strip()
    if len(v) >= 2 and v[0] == v[-1] and v[0] in ('"', "'"):
        return v[1:-1]
    return v


def entries(lines):
    """[(section, key, value)] in file order; a repeated key keeps its last value."""
    out, cur = {}, None
    for line in lines:
        h = config_section_header(line)
        if h is not None:
            cur = h
            continue
        e = config_entry(line.strip()) if cur and not line.strip().startswith("#") else None
        if e:
            out[(cur, e[0])] = e[1]
    return out


def personal(section, key, value):
    if (section, key) == ("jira", "sources") and unquote(value) in LEGACY_JIRA_SOURCES:
        return False
    v = value.strip()
    return (section, key) in PERSONAL_KEYS or v.startswith(("~/", "/"))


def read(path):
    try:
        with open(path, encoding="utf-8") as fh:
            return fh.read().lstrip("\ufeff").split("\n")
    except OSError:
        return None


def write(path, lines):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as fh:
        fh.write("\n".join(lines))
    os.replace(tmp, path)


def main(default, dst, override):
    base = read(default)
    if base is None:
        sys.exit(f"app_config: no {default}")
    over = read(override) or []
    old = read(dst)
    d = entries(base)
    over_changed = False
    if override and over:
        have = entries(over)
        # Drop stale legacy default [jira] sources so the new persistent path in
        # ~/external/bansho/jira/jira_json takes effect (custom paths stay intact).
        if ("jira", "sources") in have and unquote(have[("jira", "sources")]) in LEGACY_JIRA_SOURCES:
            over = config_setting(over, "jira", [("sources", None)])
            over_changed = True
            print("updated legacy [jira] sources to persistent default")
    if old is not None and not (old and old[0].startswith("# GENERATED")):
        mine, have = entries(old), entries(over)
        moved = [(s, k, v) for (s, k), v in mine.items()
                 if d.get((s, k)) != v and personal(s, k, v) and (s, k) not in have]
        dropped = [(s, k, v) for (s, k), v in mine.items()
                   if (s, k) in d and d[(s, k)] != v and not personal(s, k, v)]
        if not override:   # WS_COMMANDS_OVERRIDE="" turns the override off
            moved = []
        if moved:
            if not over:
                over = ["# Personal overrides for bansho (machine-local): tokens, paths, pins.",
                        "# Any [section] key here wins over the app's own setting."]
            for s, k, v in moved:
                over = config_setting(over, s, [(k, v)])
            over_changed = True
        os.replace(dst, dst + ".pre-app-owned")
        for s, k, v in moved:
            print(f"moved to override: [{s}] {k} = {v}")
        for s, k, v in dropped:
            print(f"app setting now: [{s}] {k} = {d[(s, k)]}  (was {v}; old file: {dst}.pre-app-owned)")
    elif old is not None and override:
        # Even when dst is already # GENERATED, preserve critical personal keys
        # (e.g. [jira]/[confluence] enabled/config) that were written only to dst.
        mine, have = entries(old), entries(over)
        preserved = [(s, k, v) for (s, k), v in mine.items()
                     if (s, k) in PERSONAL_KEYS and d.get((s, k)) != v and (s, k) not in have]
        if preserved:
            if not over:
                over = ["# Personal overrides for bansho (machine-local): tokens, paths, pins.",
                        "# Any [section] key here wins over the app's own setting."]
            for s, k, v in preserved:
                over = config_setting(over, s, [(k, v)])
            over_changed = True
            for s, k, v in preserved:
                print(f"preserved to override: [{s}] {k} = {v}")
    # If Jira/Confluence credentials already exist in ~/external/bansho and the
    # override didn't explicitly disable them, keep them enabled across reinstalls.
    if override:
        over_dir = os.path.dirname(override)
        have = entries(over)
        for sec, rel in (("jira", "jira/config.json"), ("confluence", "confluence/config.json")):
            if (sec, "enabled") not in have and d.get((sec, "enabled")) != "true":
                if os.path.exists(os.path.join(over_dir, rel)):
                    if not over:
                        over = ["# Personal overrides for bansho (machine-local): tokens, paths, pins.",
                                "# Any [section] key here wins over the app's own setting."]
                    over = config_setting(over, sec, [("enabled", "true")])
                    over_changed = True
                    print(f"kept [{sec}] enabled = true ({rel} present)")
    if over_changed and override:
        write(override, over)
    merged = list(base)
    for (s, k), v in entries(over).items():
        merged = config_setting(merged, s, [(k, v)])
    write(dst, [HEADER] + merged)
    print(f"rebuilt {dst}")


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit("usage: app_config.py DEFAULT DST OVERRIDE")
    main(*sys.argv[1:])
