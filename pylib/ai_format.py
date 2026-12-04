from __future__ import annotations

import os
import re
import subprocess

_SEPARATOR = re.compile(r"^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)*\|?\s*$")


def _is_separator(s: str) -> bool:
    return _SEPARATOR.match(s) is not None


def _cells(row: str) -> list:
    s = row.strip()
    if s.startswith("|"):
        s = s[1:]
    if s.endswith("|") and not s.endswith("\\|"):
        s = s[:-1]
    parts = s.replace("\\|", "\x01").split("|")
    return [re.sub(r"\*\*|__|`", "", p.replace("\x01", "|")).strip() for p in parts]


def tables_as_text(md: str) -> str:
    lines = md.split("\n")
    out = []
    i = 0
    in_fence = False
    while i < len(lines):
        t = lines[i].strip()
        if t.startswith("```") or t.startswith("~~~"):
            in_fence = not in_fence
        if not in_fence and t.startswith("|") and i + 1 < len(lines) and _is_separator(lines[i + 1]):
            rows = [_cells(lines[i])]
            j = i + 2
            while j < len(lines) and lines[j].strip().startswith("|"):
                rows.append(_cells(lines[j]))
                j += 1
            n = max((len(r) for r in rows), default=0)
            rows2 = [r + [""] * (n - len(r)) for r in rows]
            w = [max((len(r[c]) for r in rows2), default=0) for c in range(n)]

            def line(r):
                return "  ".join(cell.ljust(w[o]) for o, cell in enumerate(r)).strip()

            out.append("```")
            out.append(line(rows2[0]))
            out.append("  ".join("-" * max(1, x) for x in w))
            out += [line(r) for r in rows2[1:]]
            out.append("```")
            i = j
            continue
        out.append(lines[i])
        i += 1
    return "\n".join(out)


def markdown_for(md: str, target: str) -> str:
    return md


def pandoc_html(md: str, highlight: bool, pandoc_bin: str):
    if not pandoc_bin or not os.access(os.path.expanduser(pandoc_bin), os.X_OK):
        return None
    p = subprocess.run([os.path.expanduser(pandoc_bin), "-f", "gfm", "-t", "html",
                        "--syntax-highlighting=%s" % ("default" if highlight else "none"),
                        "--wrap=none"],
                       input=md, capture_output=True, text=True)
    return p.stdout if p.returncode == 0 else None


def styled(fragment: str, target: str) -> str:
    font = ("Aptos,Calibri,'Segoe UI',Helvetica,Arial,sans-serif" if target == "outlook"
            else "-apple-system,'Segoe UI',Helvetica,Arial,sans-serif")
    size = "11pt" if target == "outlook" else "10.5pt"
    mono = "Menlo,Consolas,'Courier New',monospace"
    cell = "border:1px solid #bfbfbf;padding:4px 10px;vertical-align:top;"
    h = fragment

    def sub(pattern, repl):
        nonlocal h
        h = re.sub(pattern, repl, h)

    sub(r"<table[^>]*>",
        '<table style="border-collapse:collapse;margin:6px 0 10px 0;font-family:%s;font-size:%s">' % (font, size))
    sub(r'<th( style="([^"]*)")?>',
        '<th style="%sbackground:#f2f2f2;font-weight:bold;text-align:left;\\g<2>">' % cell)
    sub(r'<td( style="([^"]*)")?>', '<td style="%s\\g<2>">' % cell)
    sub(r"<pre[^>]*>\s*<code[^>]*>",
        '<pre style="background:#f6f8fa;border:1px solid #d0d7de;border-radius:4px;'
        'padding:8px 10px;margin:6px 0 10px 0;white-space:pre-wrap;font-family:%s;font-size:9.5pt;'
        'color:#1f2328"><code style="font-family:%s;font-size:9.5pt">' % (mono, mono))
    sub(r"<code>",
        '<code style="font-family:%s;font-size:9.5pt;background:#f0f1f3;padding:1px 4px;'
        'border-radius:3px;color:#1f2328">' % mono)
    sub(r"<p>", '<p style="margin:0 0 8px 0">')
    sub(r"<(ul|ol)>", '<\\g<1> style="margin:0 0 8px 0;padding-left:22px">')
    for name, color, tint in [("note", "#0969da", "#eef5fd"), ("tip", "#1a7f37", "#eef8f0"),
                              ("important", "#8250df", "#f4effc"), ("warning", "#9a6700", "#fdf6e6"),
                              ("caution", "#cf222e", "#fdeff0")]:
        sub(r'<div class="%s">\s*<div class="title">\s*<p[^>]*>' % name,
            '<div style="margin:0 0 8px 0;padding:6px 10px;border-left:3px solid %s;background:%s">'
            '<div><p style="margin:0 0 4px 0;font-weight:bold;color:%s">' % (color, tint, color))
    sub(r"<blockquote>",
        '<blockquote style="margin:0 0 8px 0;padding-left:10px;border-left:3px solid #c8c8c8;color:#555">')
    sub(r"<h1([^>]*)>", '<h1\\g<1> style="font-size:16pt;margin:10px 0 6px 0">')
    sub(r"<h2([^>]*)>", '<h2\\g<1> style="font-size:14pt;margin:10px 0 6px 0">')
    sub(r"<h([3-6])([^>]*)>", '<h\\g<1>\\g<2> style="font-size:12pt;margin:8px 0 4px 0">')
    return '<div style="font-family:%s;font-size:%s;color:#1f1f1f;line-height:1.35">%s</div>' % (font, size, h)


def html(md: str, target: str, pandoc_bin: str):
    raw = pandoc_html(markdown_for(md, target), False, pandoc_bin)
    return None if raw is None else styled(raw, target)
