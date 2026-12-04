//! The live AI view: "Markdown" (your text, editable) on the left, the right pane (Changes = what the
//! last Polish changed, Outlook = how the text renders there), and two buttons in the footer:
//! Polish ⌃↩ (the herdr agent `email`, replaces the text: ⌘Z undoes) and Open in Outlook (mdgen email).
//! The model stays in [`super::ai::AIWindowModel`].

pub const FOOT_H: f64 = 44.0;
pub const HEAD_H: f64 = 32.0;
pub const PAD: f64 = 12.0;
pub const GAP: f64 = 10.0;

/// One output run: `(kind, text)` with kind -1 deleted, 0 same, 1 inserted.
pub type OutRun = (i8, String);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AISnapshot {
    pub modes: Vec<String>,
    pub mode: usize,
    pub placeholder: String,
    /// The output pane (None → the web preview shows instead).
    pub output: Option<Vec<OutRun>>,
    pub running: bool,
    pub status: String,
    pub tone: u8,
    /// Right-aligned footer hint (where to watch the email agent).
    pub hint: String,
    /// Set the input text (restore on build) — `None` leaves it alone.
    pub set_input: Option<String>,
    /// Replace the input with the polished text as one undoable edit (⌘Z).
    pub replace_input: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AIEvent {
    InputChanged(String),
    Mode(usize),
    Run,
    Outlook,
}

pub const C_MODE: i32 = 10;
pub const C_RUN: i32 = 31;
pub const C_OUTLOOK: i32 = 33;

/// The two footer buttons' labels.
pub fn run_label(running: bool) -> &'static str {
    if running { "Stop  ⌘." } else { "✦ Polish  ⌃↩" }
}
pub const OUTLOOK_LABEL: &str = "✉ Open in Outlook";

#[cfg(target_os = "macos")]
pub use appkit::AIView;

#[cfg(target_os = "macos")]
mod appkit {
    use super::*;
    use crate::ui::chrome::Rect;
    use crate::ui::style::{self, ButtonState, Weight};
    use crate::ui::theme::{PopupColors, PopupTone, Rgba};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, ProtocolObject};
    use objc2::{define_class, msg_send, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSBackgroundColorAttributeName, NSColor, NSControlSize, NSEvent, NSFont, NSFontAttributeName,
        NSForegroundColorAttributeName, NSProgressIndicator, NSProgressIndicatorStyle, NSScrollView,
        NSStrikethroughColorAttributeName, NSStrikethroughStyleAttributeName, NSTextDelegate, NSTextView,
        NSTextViewDelegate, NSTrackingArea, NSView,
    };
    use objc2_foundation::{
        NSAttributedString, NSAttributedStringKey, NSDictionary, NSMutableAttributedString, NSNotification,
        NSNumber, NSObjectProtocol, NSRect, NSSize, NSString,
    };
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use crate::ui::view_base::{self};

    use crate::ui::style::ns;

    type Sink = Rc<dyn Fn(AIEvent)>;

    fn text_view(mtm: MainThreadMarker, colors: &PopupColors, editable: bool) -> (Retained<NSScrollView>, Retained<NSTextView>) {
        let scroll = crate::ui::style::plain_scroll(mtm);
        let tv = NSTextView::new(mtm);
        tv.setEditable(editable);
        tv.setAllowsUndo(editable); // Cmd+Z / Cmd+Shift+Z, including undoing a Polish
        tv.setSelectable(true);
        tv.setRichText(false);
        tv.setDrawsBackground(false);
        tv.setTextContainerInset(NSSize::new(10.0, 8.0));
        tv.setFont(Some(&NSFont::systemFontOfSize(14.0)));
        tv.setTextColor(Some(&colors.text.to_nscolor()));
        tv.setInsertionPointColor(Some(&colors.accent_on().to_nscolor()));
        tv.setVerticallyResizable(true);
        tv.setHorizontallyResizable(false);
        tv.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable);
        unsafe {
            tv.setAutomaticQuoteSubstitutionEnabled(false);
            tv.setAutomaticDashSubstitutionEnabled(false);
        }
        // Cmd+F / Cmd+G / Cmd+Shift+G: the standard find bar (Notes, TextEdit).
        tv.setUsesFindBar(true);
        tv.setIncrementalSearchingEnabled(true);
        if let Some(tc) = unsafe { tv.textContainer() } {
            tc.setWidthTracksTextView(true);
        }
        scroll.setDocumentView(Some(&tv));
        (scroll, tv)
    }

    pub struct AIIvars {
        snap: RefCell<AISnapshot>,
        colors: Cell<PopupColors>,
        in_scroll: Retained<NSScrollView>,
        input: Retained<NSTextView>,
        out_scroll: Retained<NSScrollView>,
        output: Retained<NSTextView>,
        web: Retained<NSView>,
        spinner: Retained<NSProgressIndicator>,
        sink: RefCell<Option<Sink>>,
        hover: Cell<Option<i32>>,
        pressed: Cell<Option<i32>>,
        tracking: RefCell<Option<Retained<NSTrackingArea>>>,
        split: Cell<f64>,
        /// Set while the host replaces the text, so `textDidChange` doesn't re-enter it.
        replacing: Cell<bool>,
        shown_out: RefCell<Option<Vec<OutRun>>>,
    }

    define_class!(
        #[unsafe(super(crate::ui::view_base::WSFlippedView))]
        #[thread_kind = MainThreadOnly]
        #[name = "WSAIView"]
        #[ivars = AIIvars]
        pub struct AIView;

        impl AIView {

            #[unsafe(method(setFrameSize:))]
            fn set_frame_size(&self, size: NSSize) {
                let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
                self.layout_all();
            }

            #[unsafe(method(updateTrackingAreas))]
            fn uta(&self) {
                let _: () = unsafe { msg_send![super(self), updateTrackingAreas] };
                view_base::reset_tracking(self, &self.ivars().tracking, view_base::hover_opts());
            }

            #[unsafe(method(mouseMoved:))]
            fn mouse_moved(&self, e: &NSEvent) {
                let p = view_base::mouse_point(self, e);
                let h = self.hit(p.x, p.y);
                let tip = h.and_then(|id| match id {
                    C_RUN => Some("The email agent fixes grammar + markdown and replaces your text (⌘Z undoes) — Ctrl+Enter".to_string()),
                    C_OUTLOOK => Some("Build the email from your markdown (no AI) and open the Outlook draft".into()),
                    _ => None,
                });
                let cur: Option<String> = self.toolTip().map(|t| t.to_string());
                if cur != tip {
                    self.setToolTip(tip.as_deref().map(NSString::from_str).as_deref());
                }
                view_base::set_hover(self, &self.ivars().hover, h);
            }

            #[unsafe(method(mouseExited:))]
            fn mouse_exited(&self, _e: &NSEvent) {
                view_base::set_hover(self, &self.ivars().hover, None);
            }

            #[unsafe(method(mouseDown:))]
            fn mouse_down(&self, e: &NSEvent) {
                let p = view_base::mouse_point(self, e);
                self.ivars().pressed.set(self.hit(p.x, p.y));
                self.setNeedsDisplay(true);
            }

            #[unsafe(method(mouseUp:))]
            fn mouse_up(&self, e: &NSEvent) {
                let p = view_base::mouse_point(self, e);
                let h = self.hit(p.x, p.y);
                let was = self.ivars().pressed.replace(None);
                self.setNeedsDisplay(true);
                let Some(id) = h.filter(|_| h == was) else { return };
                let ev = match id {
                    C_RUN => AIEvent::Run,
                    C_OUTLOOK => AIEvent::Outlook,
                    id if id >= C_MODE && id < C_MODE + 10 => AIEvent::Mode((id - C_MODE) as usize),
                    _ => return,
                };
                self.emit(ev);
            }

            #[unsafe(method(drawRect:))]
            fn draw_rect(&self, _dirty: NSRect) {
                self.draw();
            }

            #[unsafe(method(textView:doCommandBySelector:))]
            fn do_command(&self, _tv: &NSTextView, cmd: objc2::runtime::Sel) -> objc2::runtime::Bool {
                if cmd == objc2::sel!(insertLineBreak:) || cmd == objc2::sel!(insertNewlineIgnoringFieldEditor:) {
                    self.emit(AIEvent::Run);
                    return objc2::runtime::Bool::YES;
                }
                if cmd == objc2::sel!(cancelOperation:) && self.ivars().snap.borrow().running {
                    self.emit(AIEvent::Run);
                    return objc2::runtime::Bool::YES;
                }
                objc2::runtime::Bool::NO
            }

            #[unsafe(method(textDidChange:))]
            fn text_did_change(&self, _n: &NSNotification) {
                if self.ivars().replacing.get() {
                    return;
                }
                let s = self.ivars().input.string().to_string();
                self.emit(AIEvent::InputChanged(s));
                self.setNeedsDisplay(true);
            }
        }

        unsafe impl NSObjectProtocol for AIView {}
        unsafe impl NSTextDelegate for AIView {}
        unsafe impl NSTextViewDelegate for AIView {}
    );

    impl AIView {
        /// `AIWindow.navPanes`: input, answer (web or text).
        pub fn nav_panes(&self) -> Vec<crate::app::live_panes::LivePane> {
            use crate::app::live_panes::LivePane;
            let iv = self.ivars();
            let mut out = vec![LivePane::new("input", &iv.in_scroll).focusing(&iv.input)];
            if !iv.web.isHidden() {
                out.push(LivePane::new("answer", &iv.web));
            } else {
                out.push(LivePane::new("answer", &iv.out_scroll).focusing(&iv.output));
            }
            out
        }
        pub fn new(mtm: MainThreadMarker, colors: PopupColors, web: Retained<NSView>, split: f64) -> Retained<Self> {
            let (in_scroll, input) = text_view(mtm, &colors, true);
            let (out_scroll, output) = text_view(mtm, &colors, false);
            let spinner = NSProgressIndicator::new(mtm);
            spinner.setStyle(NSProgressIndicatorStyle::Spinning);
            spinner.setControlSize(NSControlSize::Small);
            spinner.setDisplayedWhenStopped(false);
            let this = Self::alloc(mtm).set_ivars(AIIvars {
                snap: RefCell::new(AISnapshot::default()),
                colors: Cell::new(colors),
                in_scroll,
                input,
                out_scroll,
                output,
                web,
                spinner,
                sink: RefCell::new(None),
                hover: Cell::new(None),
                pressed: Cell::new(None),
                tracking: RefCell::new(None),
                split: Cell::new(split),
                replacing: Cell::new(false),
                shown_out: RefCell::new(None),
            });
            let v: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
            let iv = v.ivars();
            for sub in [&*iv.in_scroll as &NSView, &iv.out_scroll, &iv.web, &iv.spinner] {
                v.addSubview(sub);
            }
            unsafe { iv.input.setDelegate(Some(ProtocolObject::from_ref(&*v))) };
            v
        }

        pub fn set_on_event(&self, cb: Box<dyn Fn(AIEvent)>) {
            let rc: Sink = Rc::from(cb);
            *self.ivars().sink.borrow_mut() = Some(rc);
        }

        fn emit(&self, ev: AIEvent) {
            let s = self.ivars().sink.borrow().clone();
            if let Some(s) = s {
                s(ev);
            }
        }

        pub fn input_view(&self) -> Retained<NSTextView> {
            self.ivars().input.clone()
        }

        pub fn input_text(&self) -> String {
            self.ivars().input.string().to_string()
        }

        pub fn apply(&self, mut s: AISnapshot) {
            let iv = self.ivars();
            if let Some(t) = s.replace_input.take() {
                // One undoable edit (⌘Z restores your draft), without re-entering the host.
                let tv = &iv.input;
                let all = objc2_foundation::NSRange::new(0, tv.string().length());
                let new = NSString::from_str(&t);
                iv.replacing.set(true);
                if tv.shouldChangeTextInRange_replacementString(all, Some(&new)) {
                    if let Some(ts) = unsafe { tv.textStorage() } {
                        ts.replaceCharactersInRange_withString(all, &new);
                    }
                    tv.didChangeText();
                }
                iv.replacing.set(false);
            }
            if let Some(t) = s.set_input.take() {
                iv.input.setString(&NSString::from_str(&t));
                iv.input.setFont(Some(&NSFont::systemFontOfSize(14.0)));
                iv.input.setTextColor(Some(&iv.colors.get().text.to_nscolor()));
            }
            if s.running {
                unsafe { iv.spinner.startAnimation(None) };
            } else {
                unsafe { iv.spinner.stopAnimation(None) };
            }
            let show_web = s.output.is_none();
            iv.out_scroll.setHidden(show_web);
            iv.web.setHidden(!show_web);
            if *iv.shown_out.borrow() != s.output {
                *iv.shown_out.borrow_mut() = s.output.clone();
                if let Some(runs) = &s.output {
                    self.set_output(runs);
                }
            }
            *iv.snap.borrow_mut() = s;
            self.layout_all();
            self.setNeedsDisplay(true);
        }

        /// `renderAnswer()`'s attributed diff.
        fn set_output(&self, runs: &[OutRun]) {
            let c = self.ivars().colors.get();
            let font = NSFont::systemFontOfSize(14.0);
            let out = NSMutableAttributedString::new();
            let danger = c.tone(PopupTone::Danger);
            let success = c.tone(PopupTone::Success);
            for (kind, text) in runs {
                let fg: Retained<NSColor> = if *kind < 0 { danger.with_alpha(0.9).to_nscolor() } else { c.text.to_nscolor() };
                let mut keys: Vec<&NSAttributedStringKey> = unsafe { vec![NSFontAttributeName, NSForegroundColorAttributeName] };
                let mut objs: Vec<Retained<AnyObject>> = vec![
                    unsafe { Retained::cast_unchecked(font.clone()) },
                    unsafe { Retained::cast_unchecked(fg) },
                ];
                if *kind < 0 {
                    keys.push(unsafe { NSStrikethroughStyleAttributeName });
                    objs.push(unsafe { Retained::cast_unchecked(NSNumber::numberWithInt(1)) });
                    keys.push(unsafe { NSStrikethroughColorAttributeName });
                    objs.push(unsafe { Retained::cast_unchecked(danger.to_nscolor()) });
                    keys.push(unsafe { NSBackgroundColorAttributeName });
                    objs.push(unsafe { Retained::cast_unchecked(danger.with_alpha(0.16).to_nscolor()) });
                } else if *kind > 0 {
                    keys.push(unsafe { NSBackgroundColorAttributeName });
                    objs.push(unsafe { Retained::cast_unchecked(success.with_alpha(0.28).to_nscolor()) });
                }
                let refs: Vec<&AnyObject> = objs.iter().map(|o| &**o).collect();
                let attrs = NSDictionary::from_slices(&keys, &refs);
                let piece = unsafe {
                    NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &NSString::from_str(text), Some(&attrs))
                };
                out.appendAttributedString(&piece);
            }
            if let Some(ts) = unsafe { self.ivars().output.textStorage() } {
                ts.setAttributedString(&out);
            }
        }

        fn left(&self) -> f64 {
            0.0
        }

        /// (left box, right box, footer y) — `layoutAll`.
        fn regions(&self) -> (Rect, Rect, f64) {
            let b = self.bounds();
            let left = self.left();
            let w = (b.size.width - left).max(200.0);
            let top = PAD;
            let body_h = (b.size.height - top - FOOT_H).max(80.0);
            let avail = w - PAD * 2.0 - GAP;
            let lw = (avail * self.ivars().split.get()).round();
            let lbox = Rect::new(left + PAD, top, lw, body_h);
            let rbox = Rect::new(left + PAD + lw + GAP, top, avail - lw, body_h);
            let fy = top + body_h + (FOOT_H - 28.0) / 2.0;
            (lbox, rbox, fy)
        }

        pub fn layout_all(&self) {
            let iv = self.ivars();
            let (lbox, rbox, fy) = self.regions();
            iv.in_scroll.setFrame(ns(Rect::new(lbox.x + 2.0, lbox.y + HEAD_H, lbox.width - 4.0, lbox.height - HEAD_H - 2.0)));
            let out = Rect::new(rbox.x + 2.0, rbox.y + HEAD_H, rbox.width - 4.0, rbox.height - HEAD_H - 2.0);
            iv.out_scroll.setFrame(ns(out));
            iv.web.setFrame(ns(out));
            let btn = self.controls().into_iter().find(|(i, _)| *i == C_OUTLOOK).map(|(_, r)| r).unwrap_or(Rect::ZERO);
            iv.spinner.setFrame(ns(Rect::new(btn.max_x() + 10.0, fy + 6.0, 16.0, 16.0)));
        }

        fn controls(&self) -> Vec<(i32, Rect)> {
            let mut out = Vec::new();
            let (_, rbox, fy) = self.regions();
            let snap = self.ivars().snap.borrow();
            let bf = style::system_font(12.0, Weight::Medium);
            let geo = style::CAPSULE_GEO;
            let (widths, total) = style::capsule_metrics(&snap.modes, &bf);
            let mut sx = rbox.max_x() - 8.0 - total + geo.track_pad;
            for (i, w) in widths.iter().enumerate() {
                out.push((C_MODE + i as i32, Rect::new(sx, rbox.y + (HEAD_H - 26.0) / 2.0 + geo.track_pad, *w, 20.0)));
                sx += w + geo.gutter;
            }
            let font = style::system_font(13.0, Weight::Semibold);
            let rw = style::text_size(run_label(snap.running), &font).0.ceil() + 40.0;
            let run = Rect::new(self.left() + PAD, fy, rw, 28.0);
            out.push((C_RUN, run));
            let ow = style::text_size(OUTLOOK_LABEL, &font).0.ceil() + 40.0;
            out.push((C_OUTLOOK, Rect::new(run.max_x() + 10.0, fy, ow, 28.0)));
            out
        }

        fn hit(&self, x: f64, y: f64) -> Option<i32> {
            self.controls().into_iter().find(|(_, r)| r.contains(x, y)).map(|(id, _)| id)
        }

        fn draw(&self) {
            let c = self.ivars().colors.get();
            let snap = self.ivars().snap.borrow();
            let (lbox, rbox, fy) = self.regions();
            let controls = self.controls();
            let rect_of = |id: i32| controls.iter().find(|(i, _)| *i == id).map(|(_, r)| *r);
            let hover = self.ivars().hover.get();
            // Boxes.
            for (bx, title) in [(lbox, "Markdown".to_string()), (rbox, String::new())] {
                style::fill_rounded(bx, 8.0, c.mantle().with_alpha(0.45));
                style::stroke_rounded(bx, 8.0, 1.0, c.hairline());
                let tf = style::system_font(11.0, Weight::Semibold);
                let (_, th) = style::text_size(&title, &tf);
                style::draw_text(&title, bx.x + 12.0, bx.y + (HEAD_H - th) / 2.0 + 1.0, &tf, c.text);
            }
            // Input placeholder.
            if self.ivars().input.string().length() == 0 && !snap.placeholder.is_empty() {
                let pf = style::system_font(14.0, Weight::Regular);
                style::draw_text(&snap.placeholder, lbox.x + 2.0 + 15.0, lbox.y + HEAD_H + 8.0, &pf, c.dim.with_alpha(0.8));
            }
            // Mode segments.
            let bf = style::system_font(12.0, Weight::Medium);
            let geo = style::CAPSULE_GEO;
            if let (Some(a), Some(b)) = (rect_of(C_MODE), rect_of(C_MODE + snap.modes.len() as i32 - 1)) {
                style::capsule_track(
                    Rect::new(
                        a.x - geo.track_pad,
                        a.y - geo.track_pad,
                        b.max_x() - a.x + 2.0 * geo.track_pad,
                        a.height + 2.0 * geo.track_pad,
                    ),
                    &c,
                );
                for (i, m) in snap.modes.iter().enumerate() {
                    let r = rect_of(C_MODE + i as i32).unwrap();
                    let on = snap.mode == i;
                    // Press shows on any chip (`TabPillView` semantics).
                    let hov = self.ivars().pressed.get() == Some(C_MODE + i as i32)
                        || (!on && hover == Some(C_MODE + i as i32));
                    style::capsule_chip(r, &c, on, hov);
                    style::draw_text_centered(m, r, &bf, if on { c.text } else if hov { c.text.with_alpha(0.9) } else { c.dim });
                }
            }
            // Footer: the two buttons, then the status.
            let font = style::system_font(13.0, Weight::Semibold);
            if let Some(r) = rect_of(C_OUTLOOK) {
                style::capsule_outline(r, &c, hover == Some(C_OUTLOOK) || self.ivars().pressed.get() == Some(C_OUTLOOK));
                style::draw_text_centered(OUTLOOK_LABEL, r, &font, c.text.with_alpha(0.9));
            }
            if let (Some(r0), Some(r)) = (rect_of(C_RUN), rect_of(C_OUTLOOK)) {
                style::capsule_outline(r0, &c, hover == Some(C_RUN) || self.ivars().pressed.get() == Some(C_RUN));
                style::draw_text_centered(run_label(snap.running), r0, &font, c.accent);
                let tone = match snap.tone {
                    1 => c.tone(PopupTone::Success),
                    2 => c.tone(PopupTone::Warning),
                    3 => c.tone(PopupTone::Danger),
                    _ => c.text.with_alpha(0.85),
                };
                let tf = style::system_font(11.0, Weight::Regular);
                let tw = style::text_size(&snap.hint, &tf).0.min(rbox.max_x() * 0.4);
                style::draw_text_right(&snap.hint, Rect::new(rbox.max_x() - tw - 2.0, fy + 6.0, tw + 2.0, 16.0), &tf, c.dim);
                let sx = r.max_x() + if snap.running { 32.0 } else { 10.0 };
                style::draw_text_left(&snap.status, Rect::new(sx, fy + 6.0, (rbox.max_x() - tw - 12.0 - sx).max(0.0), 16.0), &style::system_font(11.5, Weight::Regular), tone);
            }
            let _ = ButtonState::Idle;
        }
    }
}
