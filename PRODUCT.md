# Product

<!-- impeccable:product-schema 1 -->

## Platform

macos

Native macOS app: Rust + AppKit (objc2), Apple silicon, minimum macOS from
`install.conf` `MACOS_MIN`. A menu-bar app (status item, no Dock icon unless
`[app] dock-icon = true`). Linux and Windows were dropped in Nov 2026. None of
the `web` / `ios` / `android` values fit; treat platform guidance as macOS
desktop (AppKit, Human Interface Guidelines for macOS), never web or mobile.

## Users

- **Primary: the owner.** A developer who works all day in a tiling-window
  setup (a tiling window manager, borders, Ghostty, herdr, nvim) and uses Jira and
  Confluence at work. Hyper+S, Hyper+X, Recent files and the small tools live in
  Lens now; Bansho is where Jira and Confluence live. They choose what gets built,
  based on what they use every day.
- **Later: other people on other Macs.** Colleagues or anyone who installs
  the DMG. The notarized DMG, `commands.default.toml` (personal settings
  stripped, Jira off) and the Setup & Health Check window exist for them.
  They matter, but they do not set priorities yet.

## Product Purpose

**Name.** The product is **Bansho** (canonical since Nov 21, 2026): every
name a user sees says Bansho (bundle display name, status menu, About,
palette row, tooltips). **bansho** is the technical name and stays on
purpose: the repo, the executable and bundle (`bansho.app`), the bundle
id `dev.danielbaker.bansho` (TCC grants hang off it), the CLI, the
config and cache paths (`~/.config/bansho`, `~/Library/Caches/bansho`) and
the sockets. Write Bansho in user-facing text and bansho for code,
paths and commands.

Bansho puts Jira and Confluence behind a menu-bar icon and one shared window: tickets,
the board, releases, Jira Config, Confluence search, health checks and setup. The
Hyper+S palette and the Hyper+X screenshots are **no longer the product**: Lens owns
those keys (plan `~/p6-lens/docs/BANSHO-MERGE-PLAN.md`). Success: the owner reaches for it
before browser Jira or Confluence because it is faster and does what the keyboard expects.

## Positioning

In priority order:

1. **Jira and Confluence are the product.** The Jira poller, the views and the headless
   socket (`ks-mcp`) come before anything else.
2. **Keyboard speed and reliability.** Esc, edit shortcuts and focus hand-back
   behave the same way in every view.
3. **At home in a tiling workflow, tied to none.** No window-manager
   dependency (AeroSpace support was removed in Nov 2026): it never moves or
   lays out windows, so any tiling manager can place it.
4. **One shared window.** Jira and Confluence are views of one window (Ctrl+Tab and
   header icons switch them; Ctrl+B W is the view switcher). It has no hotkey of its
   own: it is reached from the menu-bar item.

## Operating Context

- Opened from the menu-bar icon (no global hotkey since the quick agent was retired,
  2026-12). It is used in short bursts between other work and dismissed with Esc.
- Lives alongside Ghostty plus herdr panes, nvim, Webex, Outlook, and a
  corporate Jira and Confluence (Server/DC or Cloud).
- Configured through `commands.toml` plus a personal override in
  `~/external/bansho/`. Themes, presets and header styles switch live.
- Installed two ways: from the repo checkout (`make` / `make install`) or from the DMG
  (everyone else; `make dmg`).

## Capabilities and Constraints

- **Main app:** the shared window's views (Jira lists / detail / releases / config,
  Confluence search), Health Checks, Setup, the headless socket + `ks-mcp`, the menu-bar icon.
- **Gone (moved to Lens, plan §5):** the quick agent, Hyper+S palette, screenshots / OCR / pane-shot,
  Files view, Find Recent Files, the tools, the AI view, `ws-settings`, the unread-count row.
- One feature, one implementation in `ks-core`, never a copy (`rule.md` rule 7).
- Every text input honors Cmd+C/V/X/A/Z and Ctrl+C/V (rule 1). Right-click
  menus in file lists offer the obvious actions (rule 2).
- Jira and Confluence never query outside the user-typed project or space
  scope.
- Tests drive the app or unit-test code (socket `state` / `do:` hooks, the
  headless MCP sandbox, GUI flows in a macOS VM). Source-grep "tests" don't
  count.

## Evidence on Hand

- Agent and system docs: `AGENTS.md`; test strategy: `TESTING.md`; open
  items: `BACKLOG.md`.
- Tests: `cd rust && cargo test` , Python suites under `Tests/` via
  `bin/run-tests.sh`, GUI flows `Tests/run_flows.py` in the VM (`bin/ks-vm`).
- App icons and view icons (`[app] *-icon`, `confluence_icon.png`).
- Missing (do not invent any of these): user counts, testimonials, external
  users, pricing, license terms, public marketing site.

## Product Principles

1. **Instant, or it isn't used.** Opening a view is judged in milliseconds; cache the
   Jira data, never fetch on the open path.
2. **Keyboard-first.** Every action has a key, and the mouse is optional.
   Esc follows one predictable chain: close the innermost thing first.
3. **Never steal focus.** Showing, hiding and tool panels leave the user
   where they were: no surprise activation, no workspace jumps, no typed keys
   landing in the wrong app.
4. **Config over code.** User-facing strings, sizes, paths and switches live
   in `commands.toml`. Validation is the
   app's own (`config-check`).
5. **One of everything, less of it.** One implementation per feature shared
   by every surface, one opener, one codec, one theme path. Delete before
   adding; a new feature joins the shared system instead of growing a
   parallel one.
6. **Owner's daily use decides; others get sane defaults.** Build for the
   owner's real workflow, and keep the DMG defaults and first run working
   for someone who has none of the owner's setup.
