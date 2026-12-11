//! Port of `ViewSwitcher.swift` — the `ViewSwitcherPanel` that lists the
//! header views (Ctrl+B W), previous view pre-selected, 1-9 / Return to jump.
//!
//! The list model, fuzzy filter and the digit-jump keys are complete and
//! tested; [`ViewSwitcherPanel::build`] constructs the floating `PopupPanel`
//! with its search field and row buttons on macOS.

use crate::engines::list_filter::FuzzyIndex;
use crate::ui::chrome::Rect;
use serde_json::{json, Value};

#[cfg(target_os = "macos")]
use objc2::rc::Retained;
#[cfg(target_os = "macos")]
use crate::ui::popup::PopupPanel;

/// One header view offered by the switcher (`ViewSwitcherPanel.all` rows).
#[derive(Clone, Debug, PartialEq)]
pub struct SwitchRow {
    pub nav_id: i64,
    pub name: String,
    pub location: String,
    pub aliases: Vec<String>,
    /// 1-9 for the first nine rows, else 0 (`number: i < 9 ? i + 1 : 0`).
    pub number: i64,
    pub is_current: bool,
}

impl SwitchRow {
    pub fn title(&self) -> &str {
        &self.name
    }

    /// The `testState()` row string the Swift panel emits: `"Name|location"`.
    pub fn summary(&self) -> String {
        format!("{}|{}", self.name, self.location)
    }
}

/// The `(id, name, icon, location, aliases)` tuple `show(_:current:preselect:)`
/// takes (the icon is AppKit-only and omitted).
#[derive(Clone, Debug, PartialEq)]
pub struct SwitchView {
    pub id: i64,
    pub name: String,
    pub location: String,
    pub aliases: Vec<String>,
}

impl SwitchView {
    pub fn new(id: i64, name: impl Into<String>, location: impl Into<String>) -> Self {
        SwitchView {
            id,
            name: name.into(),
            location: location.into(),
            aliases: Vec::new(),
        }
    }
}

/// macOS `NSEvent.keyCode` for the top-row digits 1-9.
pub const DIGIT_KEYCODES: [(u16, i64); 9] = [
    (18, 1),
    (19, 2),
    (20, 3),
    (21, 4),
    (23, 5),
    (22, 6),
    (26, 7),
    (28, 8),
    (25, 9),
];

pub fn digit_for(code: u16) -> Option<i64> {
    DIGIT_KEYCODES.iter().find(|(c, _)| *c == code).map(|(_, n)| *n)
}

// Panel geometry mirroring the Swift `PopupConfig` (width 520, row 32).
pub const PANEL_WIDTH: f64 = 520.0;
pub const ROW_HEIGHT: f64 = 32.0;
pub const SEARCH_HEIGHT: f64 = 34.0;
pub const PANEL_MARGIN: f64 = 6.0;
pub const MAX_ROWS: usize = 12;
pub const SEARCH_PLACEHOLDER: &str = "";

/// A plain (bottom-left) frame, matching `NSWindow.frame` in the placement math.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwitchFrame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl SwitchFrame {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        SwitchFrame { x, y, width, height }
    }

    pub fn mid_x(&self) -> f64 {
        self.x + self.width / 2.0
    }

    pub fn mid_y(&self) -> f64 {
        self.y + self.height / 2.0
    }
}

/// The panel's size for a given number of rows (`dynamicHeight`).
pub fn panel_size(row_count: usize) -> (f64, f64) {
    let rows = row_count.clamp(1, MAX_ROWS);
    (
        PANEL_WIDTH,
        SEARCH_HEIGHT + PANEL_MARGIN * 2.0 + rows as f64 * ROW_HEIGHT,
    )
}

/// `show(_:over:)`'s placement: centered over the host, nudged down 12%.
pub fn panel_origin(host: SwitchFrame, size: (f64, f64)) -> (f64, f64) {
    (
        host.mid_x() - size.0 / 2.0,
        host.mid_y() - size.1 / 2.0 + host.height * 0.12,
    )
}

/// The stacked row rects (flipped, top-left origin) inside the rows view.
pub fn row_frames(count: usize) -> Vec<Rect> {
    (0..count)
        .map(|i| Rect::new(0.0, i as f64 * ROW_HEIGHT, PANEL_WIDTH, ROW_HEIGHT))
        .collect()
}

/// The visible label for a row (the Swift `draw` text, minus the icon).
pub fn row_summary(row: &SwitchRow) -> String {
    let number = if row.number > 0 {
        row.number.to_string()
    } else {
        " ".to_string()
    };
    let location = if row.location.is_empty() {
        String::new()
    } else {
        format!("   {}", row.location)
    };
    let current = if row.is_current { "   ● here" } else { "" };
    format!("{number}   {}{location}{current}", row.name)
}

/// The pick / close callbacks, shared with the AppKit rows (a row
/// click picks without going through the host's key router).
#[derive(Default)]
pub struct SwitchCallbacks {
    pub on_pick: Option<Box<dyn FnMut(i64)>>,
    /// Called (alongside hiding) when Esc cancels the panel.
    pub on_close: Option<Box<dyn FnMut()>>,
}

#[derive(Default)]
pub struct ViewSwitcherPanel {
    pub rows: Vec<SwitchRow>,
    pub current_query: String,
    pub selection: usize,
    pub shown: bool,
    pub callbacks: std::rc::Rc<std::cell::RefCell<SwitchCallbacks>>,
    /// The query the cursor was last placed for (a change resets it).
    seen_query: String,
    #[cfg(target_os = "macos")]
    ui: Option<std::rc::Rc<switch_ui::SwitchUi>>,
}

impl std::fmt::Debug for ViewSwitcherPanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewSwitcherPanel")
            .field("rows", &self.rows)
            .field("current_query", &self.current_query)
            .field("selection", &self.selection)
            .field("shown", &self.shown)
            .finish()
    }
}

impl ViewSwitcherPanel {
    pub fn new() -> Self {
        ViewSwitcherPanel::default()
    }

    /// `show(_:current:preselect:)` — build the rows, then select the
    /// pre-selected view (or the first).
    pub fn show(&mut self, views: &[SwitchView], current: Option<i64>, preselect: Option<i64>) {
        self.rows = views
            .iter()
            .enumerate()
            .map(|(i, v)| SwitchRow {
                nav_id: v.id,
                name: v.name.clone(),
                location: v.location.clone(),
                aliases: v.aliases.clone(),
                number: if i < 9 { i as i64 + 1 } else { 0 },
                is_current: current == Some(v.id),
            })
            .collect();
        self.current_query.clear();
        #[cfg(target_os = "macos")]
        if let Some(ui) = &self.ui {
            ui.clear_query();
        }
        self.selection = self
            .rows
            .iter()
            .position(|r| preselect == Some(r.nav_id))
            .unwrap_or(0);
        self.seen_query.clear();
        self.shown = true;
    }

    fn search_text(r: &SwitchRow) -> String {
        format!("{} {} {}", r.name, r.location, r.aliases.join(" "))
    }

    /// `filter(_:)` — indices into [`Self::rows`], ranked by the shared fuzzy
    /// matcher; an empty query keeps source order.
    pub fn filter(&self, query: &str) -> Vec<usize> {
        let q = query.trim();
        if q.is_empty() {
            return (0..self.rows.len()).collect();
        }
        let texts: Vec<String> = self.rows.iter().map(Self::search_text).collect();
        let mut idx = FuzzyIndex::new(&texts);
        idx.ranked(q)
    }

    /// `key(_:_:)` — a bare digit jumps straight to that numbered view. Returns
    /// the picked nav id, or `None` if the key is not consumed.
    pub fn key(&self, code: u16, cmd: bool, ctrl: bool, opt: bool) -> Option<i64> {
        if cmd || ctrl || opt || !self.live_query().is_empty() {
            return None;
        }
        let n = digit_for(code)?;
        self.rows
            .iter()
            .find(|r| r.number == n)
            .map(|r| r.nav_id)
    }

    /// Up/Down (`ViewSwitcher.key`): move the selection inside the filtered
    /// list, wrapping.
    pub fn move_selection(&mut self, delta: i64) {
        self.reconcile_query();
        let list = self.entries();
        if list.is_empty() {
            return;
        }
        let pos = self.cursor_pos(&list);
        // wrapping at both ends
        let next = (pos as i64 + delta.signum()).rem_euclid(list.len() as i64) as usize;
        self.selection = list[next];
        self.sync_ui();
    }

    /// Return: the selected row's nav id (the filtered list's selection
    /// index).
    pub fn accept(&self) -> Option<i64> {
        let idx = self.filter(&self.live_query());
        let i = idx
            .iter()
            .position(|j| *j == self.selection)
            .unwrap_or(0);
        idx.get(i).map(|j| self.rows[*j].nav_id)
    }

    /// The matching views (indices into `rows`).
    pub fn entries(&self) -> Vec<usize> {
        self.filter(&self.live_query())
    }

    /// The cursor's position in `list`.
    fn cursor_pos(&self, list: &[usize]) -> usize {
        list.iter().position(|e| *e == self.selection).unwrap_or(0)
    }

    /// Typing moved on: the cursor goes to the top like the drawn list
    /// (`SwitchUi::refilter`).
    fn reconcile_query(&mut self) {
        let q = self.live_query();
        if q == self.seen_query {
            return;
        }
        self.seen_query = q;
        self.place_cursor();
        self.sync_ui();
    }

    /// The cursor's start for the current query: the best match.
    fn place_cursor(&mut self) {
        if let Some(first) = self.entries().first() {
            self.selection = *first;
        }
    }

    /// Hide the panel: `orderOut` the window (if built) and clear `shown`.
    pub fn hide_panel(&mut self) {
        self.shown = false;
        #[cfg(target_os = "macos")]
        if let Some(ui) = &self.ui {
            ui.panel.orderOut(None);
        }
    }

    /// Whether the panel window is currently ordered front (`NSWindow.isVisible`);
    /// falls back to the `shown` flag when the AppKit window is not built.
    pub fn is_visible(&self) -> bool {
        #[cfg(target_os = "macos")]
        if let Some(ui) = &self.ui {
            return ui.panel.isVisible();
        }
        self.shown
    }

    /// Whether the panel window currently has the keyboard.
    pub fn has_key(&self) -> bool {
        #[cfg(target_os = "macos")]
        if let Some(ui) = &self.ui {
            return ui.panel.isKeyWindow();
        }
        false
    }

    /// The live query: the AppKit search field's text when built, else
    /// [`Self::current_query`].
    pub fn live_query(&self) -> String {
        #[cfg(target_os = "macos")]
        if let Some(ui) = &self.ui {
            return ui.query();
        }
        self.current_query.clone()
    }

    /// True when the current search text starts with `/` (palette command mode).
    /// Wire the pick callback.
    pub fn set_callbacks(&mut self, on_pick: Box<dyn FnMut(i64)>) {
        self.callbacks.borrow_mut().on_pick = Some(on_pick);
    }

    /// Wire the Esc/close callback.
    pub fn set_on_close(&mut self, on_close: Box<dyn FnMut()>) {
        self.callbacks.borrow_mut().on_close = Some(on_close);
    }

    /// The row icons (`SharedWindow.navIcons` images) by nav id.
    #[cfg(target_os = "macos")]
    pub fn set_icons(&mut self, icons: Vec<(i64, Retained<objc2_app_kit::NSImage>)>) {
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            self.ensure_ui(mtm);
        }
        if let Some(ui) = &self.ui {
            *ui.icons.borrow_mut() = icons.into_iter().collect();
        }
    }

    /// The currently displayed rows as strings: filtered view summaries
    /// (`"Name|location"`).
    pub fn display_rows(&self) -> Vec<String> {
        self.filter(&self.live_query())
            .into_iter()
            .map(|i| self.rows[i].summary())
            .collect()
    }

    /// `testState()` shape for the socket, keeping the Swift form
    /// (`shown` / `selection` / `rows` of `"Name|location"` strings) and adding
    /// the live `query`.
    pub fn test_state(&self) -> Value {
        let q = self.live_query();
        json!({
            "shown": self.shown,
            "selection": self.selection,
            "rows": self.display_rows(),
            "query": q,
        })
    }

    /// Build the AppKit panel (search line + drawn rows).
    #[cfg(target_os = "macos")]
    pub fn build(&mut self, mtm: objc2::MainThreadMarker) {
        self.ensure_ui(mtm);
    }

    #[cfg(target_os = "macos")]
    fn ensure_ui(&mut self, mtm: objc2::MainThreadMarker) {
        if self.ui.is_none() {
            self.ui = Some(switch_ui::SwitchUi::new(mtm, self.callbacks.clone()));
        }
    }

    /// Push rows / filter / selection into the drawn list and size the panel.
    fn sync_ui(&self) {
        #[cfg(target_os = "macos")]
        if let Some(ui) = &self.ui {
            ui.sync(self);
        }
    }

    /// `show` over a host window: rebuild the rows and place the panel.
    pub fn present(&mut self, host: Option<SwitchFrame>) {
        self.shown = true;
        #[cfg(target_os = "macos")]
        {
            let Some(mtm) = objc2::MainThreadMarker::new() else { return };
            self.ensure_ui(mtm);
            let ui = self.ui.clone().unwrap();
            ui.sync(self);
            let size = ui.panel.frame().size;
            if let Some(host) = host {
                let (x, y) = panel_origin(host, (size.width, size.height));
                ui.panel.setFrameOrigin(objc2_foundation::NSPoint::new(x, y));
            }
            ui.panel.makeKeyAndOrderFront(None);
            ui.panel.makeFirstResponder(Some(&ui.list.search));
        }
    }
}

/// The AppKit side of the view switcher: `ViewSwitcherPanel`'s
/// `PopupWindow(toolPanel)` look via [`crate::ui::list_panel::ListPanel`] and
/// `ViewSwitcherPanel.draw(_:_:_:)` for each row.
#[cfg(target_os = "macos")]
mod switch_ui {
    use super::*;
    use crate::ui::list_panel::ListPanel;
    use crate::ui::style::{self, Weight};
    use crate::ui::theme::PopupColors;
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSImage;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::{Rc, Weak};

    /// What the row drawer reads.
    #[derive(Default)]
    struct DrawModel {
        rows: Vec<SwitchRow>,
        /// The matching views (indices into `rows`).
        entries: Vec<usize>,
    }

    impl DrawModel {
        fn len(&self) -> usize {
            self.entries.len()
        }
    }

    pub struct SwitchUi {
        pub panel: Retained<PopupPanel>,
        pub list: ListPanel,
        pub icons: RefCell<HashMap<i64, Retained<NSImage>>>,
        model: RefCell<DrawModel>,
        callbacks: Rc<RefCell<SwitchCallbacks>>,
        /// Typing re-filters through the owning panel's model; the panel
        /// lives in the host state, so the field change re-syncs from here.
        colors: PopupColors,
    }

    impl SwitchUi {
        pub fn new(mtm: MainThreadMarker, callbacks: Rc<RefCell<SwitchCallbacks>>) -> Rc<SwitchUi> {
            use crate::ui::popup::{CardFrame, PopupConfig};
            let colors = crate::ui::theme::PopupThemeDefaults::colors();
            let list = ListPanel::new(mtm, colors, PANEL_WIDTH, ROW_HEIGHT, SEARCH_PLACEHOLDER);
            let h = list.height(1, MAX_ROWS);
            let config = PopupConfig {
                name: "view-switcher".to_string(),
                frame: CardFrame { x: 0.0, y: 0.0, width: PANEL_WIDTH, height: h },
                tool_panel: true,
                floating: true,
                ..PopupConfig::default()
            };
            let panel = PopupPanel::create(mtm, &config);
            panel.setOpaque(false);
            panel.setBackgroundColor(Some(&objc2_app_kit::NSColor::clearColor()));
            panel.setHasShadow(true);
            panel.setContentView(Some(&list.root));
            let ui = Rc::new(SwitchUi {
                panel,
                list,
                icons: RefCell::new(HashMap::new()),
                model: RefCell::new(DrawModel::default()),
                callbacks,
                colors,
            });
            // Click-off closes the switcher (like Esc).
            let weak: Weak<SwitchUi> = Rc::downgrade(&ui);
            ui.panel.set_on_resign(Box::new(move || {
                let Some(ui) = weak.upgrade() else { return };
                if !ui.panel.isVisible() {
                    return;
                }
                ui.panel.orderOut(None);
                // `on_close` may already be borrowed (a pick in flight).
                let guard = ui.callbacks.try_borrow_mut();
                if let Ok(mut cb) = guard {
                    if let Some(f) = cb.on_close.as_mut() {
                        f();
                    }
                }
            }));
            let weak: Weak<SwitchUi> = Rc::downgrade(&ui);
            ui.list.set_drawer(Box::new(move |r, i, sel, hover| {
                if let Some(ui) = weak.upgrade() {
                    ui.draw_row(r, i, sel, hover);
                }
            }));
            let weak: Weak<SwitchUi> = Rc::downgrade(&ui);
            ui.list.set_on_click(Box::new(move |row, _x, _double| {
                if let Some(ui) = weak.upgrade() {
                    ui.pick_visible(row);
                }
            }));
            let weak: Weak<SwitchUi> = Rc::downgrade(&ui);
            let weak_cmd: Weak<SwitchUi> = Rc::downgrade(&ui);
            ui.list.set_on_field(
                Box::new(move |q: String| {
                    if let Some(ui) = weak.upgrade() {
                        ui.refilter(&q);
                    }
                }),
                Box::new(move |cmd| {
                    // Arrows / Return / Esc arrive through the host's key
                    // monitor first; this covers a click-focused field.
                    let Some(ui) = weak_cmd.upgrade() else { return false };
                    match cmd {
                        "cancelOperation:" => {
                            ui.panel.orderOut(None);
                            if let Some(cb) = ui.callbacks.borrow_mut().on_close.as_mut() {
                                cb();
                            }
                            true
                        }
                        "insertNewline:" => {
                            let sel = ui.list.rows.selection();
                            ui.pick_visible(sel);
                            true
                        }
                        _ => false,
                    }
                }),
            );
            ui
        }

        pub fn query(&self) -> String {
            self.list.search.stringValue().to_string()
        }

        pub fn clear_query(&self) {
            self.list.search.setStringValue(&objc2_foundation::NSString::from_str(""));
        }

        /// Mirror the panel model into the drawn rows and resize to fit.
        pub fn sync(&self, p: &ViewSwitcherPanel) {
            let entries = p.entries();
            let sel = p.cursor_pos(&entries);
            *self.model.borrow_mut() = DrawModel { rows: p.rows.clone(), entries };
            let n = self.model.borrow().len();
            self.list.set_rows(n, sel);
            self.resize(n);
        }

        /// Typing in the field: re-filter with the stored rows, cursor on top.
        fn refilter(&self, q: &str) {
            let n = {
                let mut m = self.model.borrow_mut();
                let tmp = ViewSwitcherPanel { rows: m.rows.clone(), ..ViewSwitcherPanel::new() };
                m.entries = tmp.filter(q);
                (m.len(), 0)
            };
            let (n, sel) = n;
            self.list.set_rows(n, sel);
            self.resize(n);
        }

        /// Minimalist width: the longest view name + the number column and
        /// padding (no icon / location / "here" mark).
        fn fit_width(&self) -> f64 {
            let font = style::system_font(13.0, Weight::Medium);
            let m = self.model.borrow();
            let longest = m.rows.iter().map(|r| style::text_size(&r.name, &font).0).fold(0.0, f64::max);
            (longest.ceil() + 64.0).clamp(150.0, PANEL_WIDTH)
        }

        fn resize(&self, n: usize) {
            let w = self.fit_width();
            let h = self.list.height(n, MAX_ROWS);
            let f = self.panel.frame();
            // Keep the top edge put (AppKit frames grow from the bottom).
            let top = f.origin.y + f.size.height;
            self.panel.setFrame_display(
                objc2_foundation::NSRect::new(
                    objc2_foundation::NSPoint::new(f.origin.x, top - h),
                    objc2_foundation::NSSize::new(w, h),
                ),
                true,
            );
        }

        /// The row at visible position `pos` was clicked / accepted.
        fn pick_visible(&self, pos: usize) {
            let nav = {
                let m = self.model.borrow();
                match m.entries.get(pos) {
                    Some(i) => m.rows.get(*i).map(|r| r.nav_id),
                    None => return,
                }
            };
            self.panel.orderOut(None);
            let mut cb = self.callbacks.borrow_mut();
            if let Some(id) = nav {
                if let Some(f) = cb.on_pick.as_mut() {
                    f(id);
                }
            }
            if let Some(f) = cb.on_close.as_mut() {
                f();
            }
        }

        /// `ViewSwitcherPanel.draw(_:_:_:)`.
        fn draw_row(&self, rect: crate::ui::chrome::Rect, pos: usize, selected: bool, hovered: bool) {
            use crate::ui::chrome::Rect;
            let c = &self.colors;
            let m = self.model.borrow();
            let i = match m.entries.get(pos) {
                Some(i) => *i,
                None => return,
            };
            let inner = Rect::new(rect.x + 6.0, rect.y + 2.0, rect.width - 12.0, rect.height - 4.0);
            // Mouse feedback parity with the files/jira lists.
            style::row_pill(inner, 7.0, selected, selected, hovered, c, style::RowAccent::Rounded(4.0));
            let mono = style::mono_font(11.0, Weight::Regular);
            let mut x = inner.x + 12.0;
            let band = |x: f64, w: f64| Rect::new(x, inner.y, w.max(0.0), inner.height);
            let r = &m.rows[i];
            let num = if r.number > 0 { r.number.to_string() } else { " ".into() };
            style::draw_text_left(&num, band(x, 14.0), &mono, c.dim);
            x += 22.0;
            style::draw_text_left(
                &r.name,
                band(x, inner.max_x() - x - 6.0),
                &style::system_font(13.0, Weight::Medium),
                c.text,
            );
        }

    }
}

// ---------------------------------------------------------------------------
// Snapshot / Event contract (Wave 3 frontend contract; pure, no cfg)
// ---------------------------------------------------------------------------

/// One row a switcher / palette panel draws.
#[derive(Clone, Debug, PartialEq)]
pub enum SwitcherRow {
    /// A view row (the Ctrl+B W switcher, view mode).
    View(SwitchRow),
}

/// Everything a switcher / palette panel draws, pushed by the model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SwitcherSnapshot {
    /// The rows to draw, in display order.
    pub rows: Vec<SwitcherRow>,
    /// The selected row index into [`Self::rows`].
    pub selection: usize,
    pub query: String,
    pub shown: bool,
}

/// Clicks / typing / keys reported to the owner.
#[derive(Clone, Debug, PartialEq)]
pub enum SwitcherEvent {
    /// A row was clicked (`row` is a visible index).
    Click { row: usize },
    Query(String),
    /// Return: accept the selected row.
    Enter,
    /// Up / Down (or Ctrl+N / Ctrl+P).
    Move(i64),
    /// Esc: close (a live palette query clears instead).
    Escape,
}

impl ViewSwitcherPanel {
    /// Everything the panel draws: the filtered rows plus the live query and selection as the lone visible index.
    pub fn snapshot(&self) -> SwitcherSnapshot {
        let query = self.live_query();
        let visible = self.filter(&query);
        let selection = visible.iter().position(|i| *i == self.selection).unwrap_or(0);
        let rows = visible.iter().map(|i| SwitcherRow::View(self.rows[*i].clone())).collect();
        SwitcherSnapshot { rows, selection, query, shown: self.shown }
    }

    /// Dispatch one frontend event through the panel's own methods (the same
    /// ones the AppKit half calls today). Accepts are read back through
    /// [`Self::accept`]; a click selects, it does not pick.
    pub fn handle(&mut self, ev: SwitcherEvent) {
        match ev {
            SwitcherEvent::Query(q) => self.current_query = q,
            SwitcherEvent::Move(d) => self.move_selection(d),
            SwitcherEvent::Enter => {
                if self.accept().is_some() {
                    self.hide_panel();
                }
            }
            SwitcherEvent::Escape => self.hide_panel(),
            SwitcherEvent::Click { row } => {
                if let Some(&i) = self.filter(&self.live_query()).get(row) {
                    self.selection = i;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    fn views() -> Vec<SwitchView> {
        vec![
            SwitchView::new(64, "Files", "~/src"),
            SwitchView::new(60, "Notes", "todo.md"),
            SwitchView::new(61, "Jira", "PROJ"),
        ]
    }

    #[test]
    fn numbers_first_nine_then_zero() {
        let all: Vec<SwitchView> = (0..11)
            .map(|i| SwitchView::new(100 + i, format!("v{i}"), ""))
            .collect();
        let mut p = ViewSwitcherPanel::new();
        p.show(&all, None, None);
        assert_eq!(p.rows[0].number, 1);
        assert_eq!(p.rows[8].number, 9);
        assert_eq!(p.rows[9].number, 0);
        assert_eq!(p.rows[10].number, 0);
    }

    #[test]
    fn show_marks_current_and_preselects() {
        let mut p = ViewSwitcherPanel::new();
        p.show(&views(), Some(60), Some(61));
        assert!(p.rows.iter().find(|r| r.nav_id == 60).unwrap().is_current);
        assert!(!p.rows.iter().find(|r| r.nav_id == 64).unwrap().is_current);
        assert_eq!(p.selection, 2, "preselect wins");
        assert!(p.shown);

        p.show(&views(), None, Some(999));
        assert_eq!(p.selection, 0, "unknown preselect falls back to 0");
    }

    #[test]
    fn filter_is_empty_returns_source_order() {
        let mut p = ViewSwitcherPanel::new();
        p.show(&views(), None, None);
        assert_eq!(p.filter("   "), vec![0, 1, 2]);
    }

    #[test]
    fn filter_matches_name_location_and_aliases() {
        let mut p = ViewSwitcherPanel::new();
        let mut v = views();
        v[1].aliases = vec!["markdown".into()];
        p.show(&v, None, None);
        assert_eq!(p.filter("jira"), vec![2]);
        assert_eq!(p.filter("todo"), vec![1], "location match");
        assert_eq!(p.filter("markdown"), vec![1], "alias match");
        assert!(p.filter("zzz").is_empty());
        assert_eq!(p.filter("files"), vec![0]);
    }

    #[test]
    fn digit_key_jumps_when_query_empty() {
        let mut p = ViewSwitcherPanel::new();
        p.show(&views(), None, None);
        assert_eq!(p.key(19, false, false, false), Some(60), "digit 2 -> Notes");
        assert_eq!(p.key(20, false, false, false), Some(61));
        assert_eq!(p.key(18, false, false, false), Some(64));
        assert_eq!(p.key(21, false, false, false), None, "no 4th row");
        assert_eq!(p.key(19, true, false, false), None, "modifier blocks");
        p.current_query = "note".into();
        assert_eq!(p.key(19, false, false, false), None, "query blocks");
    }

    #[test]
    fn panel_size_grows_and_clamps() {
        // A dynamic panel keeps at least one row.
        assert_eq!(panel_size(0), (PANEL_WIDTH, SEARCH_HEIGHT + 2.0 * PANEL_MARGIN + ROW_HEIGHT));
        assert_eq!(panel_size(3).1, SEARCH_HEIGHT + 2.0 * PANEL_MARGIN + 3.0 * ROW_HEIGHT);
        assert_eq!(panel_size(100).1, panel_size(MAX_ROWS).1);
    }

    #[test]
    fn panel_origin_centers_over_host() {
        let host = SwitchFrame::new(0.0, 0.0, 1000.0, 800.0);
        let (x, y) = panel_origin(host, (520.0, 200.0));
        assert_eq!(x, 500.0 - 260.0);
        assert_eq!(y, 400.0 - 100.0 + 96.0);
    }

    #[test]
    fn row_frames_stack() {
        let f = row_frames(3);
        assert_eq!(f.len(), 3);
        assert_eq!(f[0], Rect::new(0.0, 0.0, PANEL_WIDTH, ROW_HEIGHT));
        assert_eq!(f[2].y, 2.0 * ROW_HEIGHT);
    }

    #[test]
    fn row_summary_includes_markers() {
        let mut p = ViewSwitcherPanel::new();
        p.show(&views(), Some(60), None);
        let notes = p.rows.iter().find(|r| r.nav_id == 60).unwrap();
        assert!(row_summary(notes).contains("2   Notes"));
        assert!(row_summary(notes).contains("● here"));
        let files = p.rows.iter().find(|r| r.nav_id == 64).unwrap();
        assert!(!row_summary(files).contains("here"));
        assert!(row_summary(files).contains("~/src"));
    }

    #[test]
    fn show_hide_visibility_and_test_state_shape() {
        let mut p = ViewSwitcherPanel::new();
        p.show(&views(), Some(60), None);
        assert!(p.shown);
        assert!(p.is_visible(), "falls back to shown when unbuilt");

        let state = p.test_state();
        assert_eq!(state["shown"], json!(true));
        assert_eq!(state["selection"], json!(0));
        assert_eq!(state["query"], json!(""));
        assert_eq!(
            state["rows"],
            json!(["Files|~/src", "Notes|todo.md", "Jira|PROJ"])
        );

        p.hide_panel();
        assert!(!p.shown);
        assert!(!p.is_visible());
        assert_eq!(p.test_state()["shown"], json!(false));

        // present() re-shows.
        p.present(None);
        assert!(p.shown);
        assert!(p.is_visible());
    }

    #[test]
    fn test_state_reflects_live_query_filtering() {
        let mut p = ViewSwitcherPanel::new();
        p.show(&views(), None, None);
        p.current_query = "jira".into();
        let state = p.test_state();
        assert_eq!(state["query"], json!("jira"));
        assert_eq!(state["rows"], json!(["Jira|PROJ"]));
    }

    #[test]
    fn switcher_snapshot_and_events() {
        let mut p = ViewSwitcherPanel::new();
        p.show(&views(), Some(60), None);
        let before = p.snapshot();
        assert!(before.shown && before.rows.len() == 3);

        p.handle(SwitcherEvent::Move(1));
        let moved = p.snapshot();
        assert_ne!(moved, before, "Move changes the selection");
        assert_eq!(moved.selection, 1);

        p.handle(SwitcherEvent::Click { row: 2 });
        assert_eq!(p.snapshot().selection, 2, "a click selects the visible row");

        p.handle(SwitcherEvent::Query("jira".into()));
        assert_eq!(p.snapshot().rows.len(), 1, "typing filters");

        p.handle(SwitcherEvent::Escape);
        assert!(!p.snapshot().shown);
    }
}
