# Backlog

Every open item for the app, newest theme first. Each entry says what is wrong or
wanted, where it lives, and what a fix probably looks like. The code is truth:
re-check an item before working on it. Items about removed features (Notes view,
Compare view, prose/PDF pop-out, SwiftTerm terminal drawer, the Swift build) were
dropped in the Nov 2026 doc consolidation; `git log -- <old file>` has the history.

Resolved bugs live in git history, not here. Test workers read `TESTING.md` §
"Bug ledger" for how to report new ones.

---

## Shortcuts and key routing

- **`Cmd+K` action picker and the `Cmd+/` shortcuts sheet** are not built; keys are
  recorded and ignored. Wanted per view: Jira and Confluence open-in-browser, copy link.
- **Missing keys** (check each against the code first): Jira `Cmd+F` live search (`views/jira_search_bar.rs`
  is the start), `Cmd+I` issue panel. Confluence: `Cmd+F` find in page, back/forward.
- **Vim search highlight** (`hlsearch`): list rows are ported (files, Jira, Confluence);
  web targets (`CSS.highlights`) are not.
- **Hide-on-focus-loss**: the setting is reported, but the old `ws-aerospace-focus`
  watcher bridge is not ported. AeroSpace re-show differs from the Swift version
  ("no jump back" in the focus suite). Ask the owner before touching either.
- **Window menu** opens no dropdown (S3, report MB-WINDOW-01). `app/menu.rs` builds
  Minimize / Zoom / Bring All to Front; not confirmable under ks-drive (clicks are
  window-relative). Re-check by hand.
- **Window-resize shortcuts are untestable under AeroSpace**: the window is tiled, so
  Ctrl+Shift+HJKL / Cmd+Opt+± snap back. Verify with `aerospace layout floating`, or
  document that they only apply when floating.

## Jira / Confluence

- **Jira setup window** (`ui/jira_setup.rs`): Test Connection, Copy curl and Save & Enable
  are not verified live. Do it in an isolated daemon with every Jira env override
  (`JIRA_CONFIG_FILE`, `JIRA_TEAM_JSON`, `JIRA_CACHE_DIR`, `JIRA_CONFIG_JSON`) against
  `jira/fake_jira.py` on :8766; Save & Enable touches the real LaunchAgent plist. Its
  header text may clip at the third line.
- **Jira Group By menu** and saving fitted column widths (`columnsResized` →
  `jira_config.py --set-columns`) are not ported.
- **Jira direct spawns may ignore `WS_PYTHON`**: `app/jira_poll.rs` tries brew pythons
  before `WS_PYTHON`. Align the discovery order (the helper and Confluence already
  prefer `WS_PYTHON`).
- **`do:board:*` has no handler** ("unhandled action"); Jira registers a palette row only.
  Register a Jira `test_do` for the board verbs. Route-around: the jira CLI
  (`--board-*`, `--pin-*`, `--import-filters`).
- **Theme menu extras**: live preview on hover, Custom Color…, Transparency ▸,
  per-view card theme menu; Jira list text zoom toasts.

## Closed in Phase 6 (2026-12, Lens merge)

The palette (Hyper+S), the screenshot / OCR / pane-shot code, the Files view with Find Recent
Files and the path shelf, the tools, the AI view, `ws-settings`, and the unread-count row left
Bansho; their open items are closed here. Still wanted, moved to `~/p6-lens/docs/review/WORK-PLAN.md`
(§ "From Bansho BACKLOG"): the screenshot font-family picker, the `.fast` OCR gaps and the macOS 27
accurate-OCR failure, a second-display check, `screenshot:recents*` verbs, the "No results" row
in Lens's palette.

## MCP / headless control

- **Full MCP catalog deferred** — thin v1 shipped (`bin/ks-mcp`: `ks_state` / `ks_do` /
  `ks_raw`). Left out on purpose: the 150-method `ks_helper` registry, `ks_jira`,
  `ks_confluence`, `ks_notify`, `ks_settings`, `ks_launch`/`ks_reload`/`ks_restart`, the L1
  sandbox + L2 data suites, modern MCP protocol (`protocol: auto`, `2026-07-28`).
- **Wave-2 leads not fixed**: `ks_do` advertises `board:<sub>` but it always errors;
  `tool-close:<unknown>` and `key:<garbage>` succeed silently; `back` goes home, not to
  the previous view; no `show` to pair `hide`; no state schema / verb-list tool; Windows
  `Reply::peer_closed` is a stub.
- **Key-only surfaces have no headless entry**: `do:key:SPEC` records `last_key` only, so
  Cmd+K pickers, find bars and right-click menus cannot be driven headless.
- **Known failing tests** (not regressions): `Tests/test_mcp_verbs.py::test_every_do_host_action_verb_is_in_the_table`; `jira_poll_on_headless_reenables_config` (cargo, writes commands.toml; fails in the sandbox).

## Tooling cleanup (from the teardown handoff)

- Microphone / speech TCC rows and usage strings: removed in Phase 6 (Info.plist, entitlements). `bin/lib.sh` was checked for leftovers.
- Needs the owner around: signing-identity and TCC.db duplication in `bin/lib.sh` /
  `grant-permissions.sh`, app-kill logic in ~7 scripts, splitting `host.rs` giants.

## Leads

Unverified bug leads from test runs (Oct 2026). Reproduce before fixing; `Tests/night_run.py`'s
fix phase reads the `- S<n>` bullets below (ledger-table rows with an `open` status are read
too). Move a lead to git history once fixed and replayed.

- S3 Jira board Table mode with the issue panel: the Columns/Table pill overlaps the inspector title; every header / key cell is "…".
- S4 Jira board header count clipped at 900 pt ("5 issue…").
- S3 config: TOML arrays are accepted as scalars (`hide-on-focus-loss = [true]` acts as `true`). By design? Rejecting needs a scalar-key schema in the shared codec. Owner decision.
