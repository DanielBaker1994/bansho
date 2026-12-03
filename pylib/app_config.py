"""app_config.py - the installed app's commands.toml is app-owned.

    python3 app_config.py DEFAULT DST OVERRIDE

DST (~/.config/bansho/commands.toml) is rebuilt on every install from the
app's own DEFAULT (Contents/Resources/commands.default.toml) with the personal
OVERRIDE (~/.config/bansho-local/commands.toml: tokens, paths, pins) laid on
top. App settings live in the app, not in an external file.

The first time it meets an old hand-kept DST (no GENERATED header), personal
keys that differ from DEFAULT (path values, [jira]/[confluence] enabled) move
to OVERRIDE; DST is kept as DST.pre-app-owned. Prints what it did.
"""
import os
import sys

from config_text import config_entry, config_section_header, config_setting

HEADER = ("# GENERATED on install from the app + ~/.config/bansho-local/commands.toml. "
          "Edits here are lost; personal keys (tokens, paths) go in that override.")
PERSONAL_KEYS = {("jira", "enabled"), ("confluence", "enabled")}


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
    v = value.strip()
    return (section, key) in PERSONAL_KEYS or v.startswith(("~/", "/"))


def read(path):
    try:
        with open(path, encoding="utf-8") as fh:
            return fh.read().lstrip("﻿").split("\n")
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
    if old is not None and not (old and old[0].startswith("# GENERATED")):
        d, mine, have = entries(base), entries(old), entries(over)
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
            write(override, over)
        os.replace(dst, dst + ".pre-app-owned")
        for s, k, v in moved:
            print(f"moved to override: [{s}] {k} = {v}")
        for s, k, v in dropped:
            print(f"app setting now: [{s}] {k} = {d[(s, k)]}  (was {v}; old file: {dst}.pre-app-owned)")
    merged = list(base)
    for (s, k), v in entries(over).items():
        merged = config_setting(merged, s, [(k, v)])
    write(dst, [HEADER] + merged)
    print(f"rebuilt {dst}")


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit("usage: app_config.py DEFAULT DST OVERRIDE")
    main(*sys.argv[1:])
