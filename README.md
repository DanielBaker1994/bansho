# Bansho (bansho)

A macOS menu-bar app: Jira and Confluence in one shared window, plus Jira Config, Health Checks and Setup.
The Hyper+S palette, Hyper+X screenshots, Recent files and the small tools moved to Lens (`~/p6-lens`, plan `docs/BANSHO-MERGE-PLAN.md`).
Native AppKit app written in Rust (objc2; `rust/`). Runtime needs: python ≥ 3.11
(for `pylib/`); building needs cargo + the Xcode command line tools. Nothing else.

## Docs map

The repo has a lot of markdown; start here:

| You want | Read |
| --- | --- |
| current state / next work | `BACKLOG.md` (open items) |
| repo layout, commands, conventions | `AGENTS.md` (`CLAUDE.md` is a symlink to it) |
| non-negotiable UX rules | `rule.md` |
| open bugs / ideas | `BACKLOG.md` |
| headless control / MCP | `AGENTS.md` "MCP server / headless control" · `bin/ks-mcp-sandbox.sh` · `bin/ks-mcp --list-tools` |
| how to test / the worker playbook | `TESTING.md` |
| what the product is / how it should look | `PRODUCT.md`, `DESIGN.md` |

Consumed prompts, session reports and finished plans get deleted as their work
lands — for history, use `git log`. Live docs say so at the top; when in
doubt, the code is truth.

## Install (end user — pick one)

### The app (disk image)

Open `bansho-<version>.dmg`, drag the app to **Applications**,
open it. The first run shows **Setup & Health Check**: what this Mac has and
what is missing. Jira and Confluence work straight away. Your settings live in
`~/.config/bansho` (`commands.toml`, `config/`);
updating = dragging the new app over the old one.

Build the image: `make dmg` (→ `.build/dist/`). With `DEVELOPER_ID` +
`NOTARY_PROFILE` set in `install.conf` it is signed and notarized; without
them it is self-signed and other Macs need System Settings ▸ Privacy &
Security ▸ Open Anyway. Uninstall:
`/Applications/bansho.app/Contents/Resources/setup.sh uninstall`.

### From source


**There is ONE command.** From the repo root:

```
make install     builds + signs + zips, then installs that zip with ~/.dotfiles/setup.sh apps:
                 stops bansho, replaces /Applications/bansho.app, login item, launch
```

First install only: turn bansho on under System Settings ▸ Privacy & Security ▸
**Full Disk Access** (the installer opens the pane and reveals the app — drag it in).
That one grant covers Desktop, Documents, Downloads and every other folder, and it
survives rebuilds (the app is always signed with the same cert). `make perms`
reopens the panes.

Re-run it after every `git pull`: it is idempotent and is also the update command
(the app in /Applications is a built copy; pulling alone never changes it).
Uninstall: `make uninstall`.

No checkout yet? `git clone https://github.com/DanielBaker1994/bansho.git ~/src/bansho && make -C ~/src/bansho install`.

Repo: `https://github.com/DanielBaker1994/bansho.git`

### What you get

| Thing | Where |
| --- | --- |
| Ctrl+B W view switcher | Jira / Confluence (in the shared window) |
| Jira / Health windows | menu-bar **wrench** icon |
| Jira window | the menu bar or the Ctrl+B W switcher — spreadsheet table, columns from `commands.toml [jira] columns` |
| Jira poll on/off + options | wrench menu → **Enable Jira** / **Disable Jira** (asks whether to keep polling in the background) / **Toggle Jira Window**; the Jira view's **Tickets \| Config** pill → **Config** shows the poll jobs, schedules, Force Poll and Setup… |
| Jira poll agent | launchd `com.jira.poll` (60s tick; `jira_poll.py` runs only due endpoints) |

## Paths (everything outside this repo)

| Path | What |
|---|---|
| `/Applications/bansho.app` | the app; `Contents/Resources/setup.sh install\|check\|permissions\|stop\|logs\|uninstall` are its machine steps |
| `~/external/bansho/` | **your settings**: `commands.toml` (override), `jira/config.json` + `team.json` (token, chmod 600), `confluence/config.json` (`pylib/paths.json` `configDir`) |
| `~/.config/bansho/` | the app's home, rebuilt on install: generated `commands.toml`, `config/`, links into the app |
| `~/Library/Logs/bansho/YYYY_MM_DD/*.log` | logs, 7 days kept (`~/.dotfiles/setup.sh logs bansho`; repo mode: the checkout's `logs/`) |
| `~/Library/Caches/bansho/`, `~/Library/Caches/bansho/jira/` | caches, safe to delete (`config-*.json`: newest 48 kept) |
| `~/Library/LaunchAgents/com.jira.poll.plist` | the Jira poller, when Jira is enabled |
| `/tmp/ws-notes.sock` | the socket while running |
| `Contents/Resources/backgrounds/` (repo: `backgrounds/`) | the 8 Liquid Glass photos; credits and licences in [`backgrounds/CREDITS.md`](backgrounds/CREDITS.md) (photographers via Unsplash/Pexels as listed there) |

`[theme] style = "glass"` (default) or `"card"`; `[theme] photo = "rotate"` (default), `"off"`, a bundled file name or a path.

## Development

Use `make` from the repo root (`make help` lists every target):

```bash
make                        # build + sign .build/dist/bansho.app (touches nothing installed)
make install                # password once, build, stop all bansho processes, install, launch
make uninstall              # remove app, login items, privacy grants, caches
make test                   # run all unit tests (or: make test SUITE=jira-data)
make clean                  # wipe build output + workspace junk
make perms                  # open Full Disk Access / Accessibility, reveal the app
make doctor                 # health check of the whole stack
make dmg                    # build the distributable disk image
```

`bin/fake-confluence.sh` starts/stops the fake Confluence fixture.

- `rust/ws-rs` — the app (`bansho` binary): `app/` host, socket, CLI
  client, config, Python helper client; `ui/` popup framework + shared
  window; `views/` jira, confluence, setup, …;
  `engines/` pure logic; `panes/` pane focus + vim keys
- `bin/build-app.sh` — `cargo build` → the signed `.build/dist/bansho.app`
- `setup.sh` — this app's machine steps (`install`, `check`, `permissions`, `stop`, `uninstall`); ships as
  `Contents/Resources/setup.sh`, and `~/.dotfiles/setup.sh apps` runs it after swapping the bundle
- `commands.toml` — every user-facing string + window definition (the app is
  config-driven; new windows need no code)
- `bin/bansho.sh` — hotkey launcher (pings the daemon, launches via
  LaunchServices so TCC grants attach to the app bundle)
- `jira/` — python poller (stdlib only): `jira_api.py` (API client, JQL
  queries, `--sync`, curl logging), `jira_poll.py` (per-endpoint scheduler,
  lock, publish), `jira_config.py` (config.json load/migrate/validate +
  `[jira] columns` → API `fields=`), `jira_status.py` (status.json);
  `jira-doctor.sh`
  (health checks, `/health-checks` window). Tests: `python3 Tests/test_jira_poll.py`

### Headless control + MCP

`bansho headless` runs the daemon with no window, menu or Dock presence
(socket-only), and `bin/ks-mcp-sandbox.sh` runs one against an isolated
`TMPDIR`/`WS_HOME` under `.build/mcp-sandbox`:

```bash
bin/ks-mcp-sandbox.sh start          # live-safe cargo build + start
export KS_SOCKET=$(bin/ks-mcp-sandbox.sh sock)
printf 'state\n'      | nc -U -w3 "$KS_SOCKET" | jq .
echo 'do:open:jira'   | nc -U -w3 "$KS_SOCKET" | jq .views.jira.shown
bin/ks-mcp-sandbox.sh stop
```

`bin/ks-mcp` is a thin MCP server over the same socket (`ks_state` / `ks_do` /
`ks_raw`; `--list-tools`), registered in `opencode.json` — the live entry is
read-only, the sandbox entry is disabled until wanted.

### Jira poller at a glance

| What | Where |
| --- | --- |
| On/off switch | `commands.toml [jira] enabled` (menu **Enable Jira** / **Disable Jira**; `poll-when-disabled = true` keeps the poller running while disabled; or `bin/bansho.sh jira-poll on\|off\|toggle\|setup`) |
| Credentials + **poll jobs** (schedules) | `~/external/bansho/jira/config.json` → `endpoints` (chmod 600; edited by the **Jira Config** window) |
| Team schema (custom fields, JQL templates, …) | `~/external/bansho/jira/team.json` (optional; example `jira/team.example.json`) |
| Live state (last/next run, errors, lock) | `~/Library/Caches/bansho/jira/status.json` · `jira/jira_status.py` · `jira-doctor.sh` |
| Logs (poll summary, debug, every HTTP request) | `logs/YYYY_MM_DD/jira-{poll,debug}.log` · `logs/YYYY_MM_DD/jira-curl.log` (chmod 600 — contains the basic-auth token) · `bin/ws-logs` |
| Window data | `~/Library/Caches/bansho/jira_json/<endpoint file>.json` |

### Where the poll jobs (and their JSON files) come from

Every tab in the Jira window is a JSON file written by one **poll job**, and
every poll job is one entry of `endpoints` in `~/external/bansho/jira/config.json`:

```jsonc
{
  "site": "https://you.atlassian.net", "email": "…", "token": "…",
  "outDir": "~/Library/Caches/bansho/jira_json",
  "endpoints": [
    {"name": "all",      "type": "issues",   "projects": "*",     "window": "10m", "file": "all.json"},
    {"name": "KAN",      "type": "issues",   "projects": ["KAN"], "window": "30m", "file": "KAN.json"},
    {"name": "releases", "type": "releases", "projects": "*",     "window": "1h",  "file": "releases.json"},
    {"name": "directory","type": "directory","projects": "*",     "window": "1w"}
  ]
}
```

- `name` = the job (sidebar item in the Jira Config window), `file` = what it
  writes into `outDir` (= the Jira window tab), `window` = how often it runs,
  `projects` = `"*"` or a list of keys, `type` = `issues` / `releases` /
  `directory` (users + projects for the pickers; no tab). Each job also owns
  its `columns`.
- **Who creates them:** `jira/jira_config.py`. A fresh config gets the
  defaults (`all`, `releases`, `directory` — `DEFAULT_ENDPOINTS`). Configs
  migrated from the old env-style `~/external/bansho/jira/config` got one extra job
  per project (`KAN`, `SAM1`, …). After that the file is yours: add / edit /
  delete jobs in **Jira Config** (each job page shows *Defined in
  `config.json › endpoints › NAME`* and an **Open config.json** button), or
  edit the file directly.
- **Who runs them:** launchd `com.jira.poll` wakes `jira/jira_poll.py` every
  60 s; it polls only the jobs whose `window` is due and writes their files.
- CLI: `python3 jira/jira_config.py --show` (token masked), `--path`,
  `python3 jira/jira_poll.py --describe` (every job's schedule, JQL and curl).


## Uninstall

```bash
make uninstall
```