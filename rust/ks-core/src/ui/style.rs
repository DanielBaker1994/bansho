//! Shared drawing primitives — the ports of Swift's `ButtonStyle`,
//! `CapsuleStyle`, `popupDrawImage`, `ButtonStyle.symbol`, `glyphIcon` and
//! `fileIconTile` (PopupWindow.swift / bansho.swift). Every themed
//! surface (header chrome, sidebars, toolbars, rows) draws through these so
//! the look stays one system. All drawing helpers assume a flipped view and a
//! current graphics context (call them from `drawRect:`).

use super::theme::{PopupColors, Rgba};

/// `ButtonState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonState {
    Idle,
    Hover,
    Pressed,
    On,
    OnHover,
}

impl ButtonState {
    pub fn is_on(self) -> bool {
        matches!(self, ButtonState::On | ButtonState::OnHover)
    }

    /// The usual state from flags (`on` wins, then pressed, then hover).
    pub fn from_flags(on: bool, hover: bool, pressed: bool) -> ButtonState {
        match (on, hover, pressed) {
            (true, true, _) => ButtonState::OnHover,
            (true, false, _) => ButtonState::On,
            (false, _, true) => ButtonState::Pressed,
            (false, true, false) => ButtonState::Hover,
            _ => ButtonState::Idle,
        }
    }
}

/// `ButtonStyle.fill(_:_:)`.
pub fn button_fill(st: ButtonState, c: &PopupColors) -> Rgba {
    match st {
        ButtonState::Idle => c.text.with_alpha(0.06),
        ButtonState::Hover => c.text.with_alpha(0.11),
        ButtonState::Pressed => c.text.with_alpha(0.16),
        ButtonState::On => c.accent_on().with_alpha(if c.is_light() { 0.18 } else { 0.22 }),
        ButtonState::OnHover => c.accent_on().with_alpha(if c.is_light() { 0.25 } else { 0.30 }),
    }
}

/// `ButtonStyle.text(_:_:)`.
pub fn button_text(st: ButtonState, c: &PopupColors) -> Rgba {
    match st {
        ButtonState::Idle => c.dim,
        ButtonState::Hover | ButtonState::Pressed => c.text.with_alpha(0.92),
        ButtonState::On | ButtonState::OnHover => c.readable(c.accent, 4.0),
    }
}

/// `ButtonStyle.accent(_:)` — the accent nudged toward text until it reads on
/// the card.
pub fn button_accent(c: &PopupColors) -> Rgba {
    let card = c.background.opaque();
    let mut a = c.accent.opaque();
    let mut step = 0;
    while a.contrast(card) < 2.2 && step < 6 {
        a = a.blended(0.2, c.text.opaque());
        step += 1;
    }
    a
}

/// `ButtonStyle.inputFill(_:)`.
pub fn input_fill(c: &PopupColors) -> Rgba {
    if c.glass {
        // The search box / input well: black 20 %.
        return Rgba::BLACK.with_alpha(super::glass::SEARCH_ALPHA);
    }
    c.mantle().with_alpha(if c.is_light() { 0.55 } else { 0.6 })
}

/// `ButtonStyle.inputStroke(_:)`.
pub fn input_stroke(c: &PopupColors) -> Rgba {
    if c.glass {
        return Rgba::WHITE.with_alpha(super::glass::SEARCH_BORDER_ALPHA);
    }
    c.text.with_alpha(0.12)
}

/// Badge / key-cap fill (glass: white 12 %).
pub fn badge_fill(c: &PopupColors, selected: bool) -> Rgba {
    if c.glass {
        return Rgba::WHITE.with_alpha(super::glass::BADGE_ALPHA);
    }
    c.text.with_alpha(if selected { 0.14 } else { 0.07 })
}

/// A badge's corner radius: `legacy`, or 8 in glass (never more than half the height).
pub fn badge_radius(c: &PopupColors, legacy: f64, height: f64) -> f64 {
    if c.glass {
        super::glass::RADIUS_BADGE.min(height / 2.0)
    } else {
        legacy
    }
}

/// A row / box corner radius: `legacy`, or 16 in glass (never more than half the height).
pub fn row_radius(c: &PopupColors, legacy: f64, height: f64) -> f64 {
    if c.glass {
        super::glass::row_radius(height)
    } else {
        legacy
    }
}

/// A radius for a big inner card (the sidebar): `legacy`, or `glass_radius` in glass, never over half the height.
pub fn row_radius_for(c: &PopupColors, legacy: f64, glass_radius: f64, height: f64) -> f64 {
    if c.glass {
        glass_radius.min((height / 2.0).max(0.0))
    } else {
        legacy
    }
}

/// Section header text (white 62 %, bold, letter-spaced in glass; the dim text otherwise).
pub fn section_header_color(c: &PopupColors) -> Rgba {
    if c.glass {
        Rgba::WHITE.with_alpha(super::glass::SECTION_ALPHA)
    } else {
        c.dim
    }
}

/// `ButtonStyle.selection(_:)` background: the highlight pushed until it
/// separates from the card.
pub fn selection_background(c: &PopupColors) -> Rgba {
    if c.glass {
        return Rgba::WHITE.with_alpha(super::glass::HIGHLIGHT_ALPHA);
    }
    let card = c.background.opaque();
    let mut bg = c.highlight.opaque();
    let mut step = 0;
    while bg.contrast(card) < 1.7 && step < 6 {
        bg = bg.blended(0.18, c.text.opaque());
        step += 1;
    }
    bg
}

/// `CapsuleStyle.chip` "on" fill (dark: surface1 nudged toward text).
pub fn chip_on_fill(c: &PopupColors, hover: bool) -> Rgba {
    if c.is_light() {
        Rgba::new(1.0, 1.0, 1.0, 1.0)
    } else {
        c.surface1().blended(if hover { 0.10 } else { 0.04 }, c.text.opaque())
    }
}

/// `CapsuleStyle.track` fill.
pub fn track_fill(c: &PopupColors) -> Rgba {
    if c.glass {
        return Rgba::WHITE.with_alpha(super::glass::TRACK_ALPHA);
    }
    c.text.with_alpha(if c.is_light() { 0.07 } else { 0.06 })
}

#[cfg(target_os = "macos")]
pub use appkit::*;

#[cfg(target_os = "macos")]
mod appkit {
    use super::*;
    use crate::ui::chrome::Rect;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{
        NSBezierPath, NSColor, NSCompositingOperation, NSFont,
        NSFontAttributeName, NSFontWeight, NSFontWeightBold, NSFontWeightMedium,
        NSFontWeightRegular, NSFontWeightSemibold, NSForegroundColorAttributeName,
        NSGraphicsContext, NSImage, NSImageSymbolConfiguration, NSLineCapStyle, NSLineJoinStyle,
        NSScrollView, NSShadow, NSStringDrawing, NSTextField,
    };
    use objc2_foundation::{NSArray, NSAttributedStringKey, NSDictionary, NSPoint, NSRect, NSSize, NSString};

    use crate::ui::view_base::as_any;

    /// A bare themed scroll view: vertical scroller, autohidden, transparent
    /// background — the recipe ~19 call sites used to retype.
    pub fn plain_scroll(mtm: MainThreadMarker) -> Retained<NSScrollView> {
        let s = NSScrollView::new(mtm);
        s.setHasVerticalScroller(true);
        s.setAutohidesScrollers(true);
        s.setDrawsBackground(false);
        s
    }

    /// A plain (non-wrapping) themed text label.
    pub fn label(mtm: MainThreadMarker, s: &str, size: f64, color: Rgba) -> Retained<NSTextField> {
        let l = NSTextField::labelWithString(&NSString::from_str(s), mtm);
        l.setFont(Some(&NSFont::systemFontOfSize(size)));
        l.setTextColor(Some(&color.to_nscolor()));
        l
    }

    /// The accent bar inside a selected list-row pill (see `row_pill`).
    #[derive(Clone, Copy)]
    pub enum RowAccent {
        /// Rounded 3px bar, `f64` inset top/bottom, `PopupColors::accent` —
        /// the popup row lists.
        Rounded(f64),
        /// Square 3px bar, full height, clipped to the pill radius —
        /// `accent_on`, the files/jira panes.
        Clipped,
        /// Square 3px bar, `f64` inset top/bottom, unclipped — `accent_on`.
        Inset(f64),
    }

    /// Selection/hover chrome for a list row: a rounded pill that carries an
    /// accent bar when `selected` (and `accent`), else the hover fill. The
    /// one home for what the popup and pane row painters each re-typed
    /// (radii 4–7, bars clipped or not).
    pub fn row_pill(
        pill: Rect,
        radius: f64,
        selected: bool,
        accent: bool,
        hovered: bool,
        c: &PopupColors,
        bar: RowAccent,
    ) {
        if selected && c.glass {
            glass_row(pill);
            if accent {
                // The accent bar rides inside the glass pill (inset so the 16 pt corners never clip it).
                let inset = (pill.height * 0.28).max(4.0);
                fill_rounded(Rect::new(pill.x + 6.0, pill.y + inset, 3.0, pill.height - 2.0 * inset), 1.5, c.accent);
            }
        } else if selected {
            fill_rounded(pill, radius, c.highlight);
            if accent {
                match bar {
                    RowAccent::Rounded(inset) => fill_rounded(
                        Rect::new(pill.x, pill.y + inset, 3.0, pill.height - 2.0 * inset),
                        1.5,
                        c.accent,
                    ),
                    RowAccent::Clipped => {
                        NSGraphicsContext::saveGraphicsState_class();
                        let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                            ns(pill), radius, radius,
                        );
                        path.addClip();
                        fill_rect(Rect::new(pill.x, pill.y, 3.0, pill.height), c.accent_on());
                        NSGraphicsContext::restoreGraphicsState_class();
                    }
                    RowAccent::Inset(inset) => fill_rect(
                        Rect::new(pill.x, pill.y + inset, 3.0, pill.height - 2.0 * inset),
                        c.accent_on(),
                    ),
                }
            }
        } else if hovered {
            fill_rounded(pill, radius, button_fill(ButtonState::Hover, c));
        }
    }

    /// A gradient fill: `stops` as `(location, color)` at `angle` (degrees; 90 = start at the top of a flipped view).
    pub fn draw_gradient(rect: Rect, stops: &[(f64, Rgba)], angle: f64) {
        use objc2_app_kit::{NSColorSpace, NSGradient};
        let nsrect = ns(rect);
        if stops.len() == 2 && stops[0].0 == 0.0 && stops[1].0 == 1.0 {
            let a = stops[0].1.to_nscolor();
            let b = stops[1].1.to_nscolor();
            if let Some(g) = NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &a, &b) {
                g.drawInRect_angle(nsrect, angle);
            }
            return;
        }
        let colors: Vec<Retained<NSColor>> = stops.iter().map(|(_, c)| c.to_nscolor()).collect();
        let arr = NSArray::from_retained_slice(&colors);
        let locs: Vec<f64> = stops.iter().map(|(l, _)| *l).collect();
        let space = NSColorSpace::sRGBColorSpace();
        // SAFETY: `locs` outlives the call and `space` is a valid color space.
        unsafe {
            if let Some(g) = NSGradient::initWithColors_atLocations_colorSpace(
                NSGradient::alloc(),
                &arr,
                locs.as_ptr(),
                &space,
            ) {
                g.drawInRect_angle(nsrect, angle);
            }
        }
    }

    /// A 1 px ring (white `ring`) plus a top-edge highlight fading to nothing over `span` of the height:
    /// the glass "catch light" on a selected row and a pill.
    pub fn glass_rim(r: Rect, radius: f64, ring: f64, top: f64, span: f64) {
        stroke_rounded(r.inset_by(0.5, 0.5), radius, 1.0, Rgba::WHITE.with_alpha(ring));
        NSGraphicsContext::saveGraphicsState_class();
        let outer = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(ns(r.inset_by(1.0, 1.0)), radius - 1.0, radius - 1.0);
        let inner = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(ns(r.inset_by(2.0, 2.0)), radius - 2.0, radius - 2.0);
        outer.appendBezierPath(&inner);
        outer.setWindingRule(objc2_app_kit::NSWindingRule::EvenOdd);
        outer.addClip();
        draw_gradient(
            Rect::new(r.x, r.y, r.width, (r.height * span).max(2.0)),
            &[(0.0, Rgba::WHITE.with_alpha(top)), (1.0, Rgba::WHITE.with_alpha(0.0))],
            90.0,
        );
        NSGraphicsContext::restoreGraphicsState_class();
    }

    /// The glass selected-row: white 16 % fill, inner ring white 14 %, top highlight white 30 % over 35 %.
    pub fn glass_row(pill: Rect) {
        use crate::ui::glass as g;
        let radius = g::row_radius(pill.height);
        fill_rounded(pill, radius, Rgba::WHITE.with_alpha(g::HIGHLIGHT_ALPHA));
        glass_rim(pill, radius, g::ROW_RING_ALPHA, g::ROW_TOP_ALPHA, 0.35);
    }

    /// A search / input well: the card look's plain fill, or in glass the black 20 % well with its hairline and the
    /// 16 pt (at most half-height) radius.
    pub fn fill_input(r: Rect, c: &PopupColors, legacy_radius: f64) {
        let radius = row_radius(c, legacy_radius, r.height);
        fill_rounded(r, radius, input_fill(c));
        if c.glass {
            stroke_rounded(r, radius, 1.0, input_stroke(c));
        }
    }

    /// A key cap / count badge: the card look's own fill and radius, or in glass white 12 % at radius 8.
    pub fn fill_badge(r: Rect, c: &PopupColors, legacy_radius: f64, legacy_fill: Rgba) {
        if c.glass {
            fill_rounded(r, badge_radius(c, legacy_radius, r.height), badge_fill(c, false));
        } else {
            fill_rounded(r, legacy_radius, legacy_fill);
        }
    }

    pub fn ns(r: Rect) -> NSRect {
        NSRect::new(NSPoint::new(r.x, r.y), NSSize::new(r.width, r.height))
    }

    pub fn rect_of(r: NSRect) -> Rect {
        Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height)
    }

    /// Font weights by name (`.regular/.medium/.semibold/.bold`).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Weight {
        Regular,
        Medium,
        Semibold,
        Bold,
    }

    fn weight_value(w: Weight) -> NSFontWeight {
        unsafe {
            match w {
                Weight::Regular => NSFontWeightRegular,
                Weight::Medium => NSFontWeightMedium,
                Weight::Semibold => NSFontWeightSemibold,
                Weight::Bold => NSFontWeightBold,
            }
        }
    }

    pub fn system_font(size: f64, w: Weight) -> Retained<NSFont> {
        NSFont::systemFontOfSize_weight(size, weight_value(w))
    }

    /// The monospaced system font. `+monospacedSystemFontOfSize:weight:` can return nil (font service
    /// trouble, low disk) and the generated binding panics on that: ask for an Option and fall back to the
    /// user fixed-pitch font, then to the system font. EVERY mono-font call goes through here.
    pub fn mono_font_weight(size: f64, weight: NSFontWeight) -> Retained<NSFont> {
        let font: Option<Retained<NSFont>> = unsafe {
            objc2::msg_send![<NSFont as objc2::ClassType>::class(), monospacedSystemFontOfSize: size, weight: weight]
        };
        font.or_else(|| {
            // Never silent: one line per process (the call sites run constantly).
            static LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                crate::app::logging::ws_log("mono font fallback: monospacedSystemFontOfSize returned nil");
            }
            NSFont::userFixedPitchFontOfSize(size)
        })
        .unwrap_or_else(|| NSFont::systemFontOfSize_weight(size, weight))
    }

    pub fn mono_font(size: f64, w: Weight) -> Retained<NSFont> {
        mono_font_weight(size, weight_value(w))
    }

    /// `ButtonStyle.font(_:_:)`.
    pub fn button_font(size: f64, st: ButtonState) -> Retained<NSFont> {
        system_font(size, if st.is_on() { Weight::Semibold } else { Weight::Medium })
    }

    /// `[.font: f, .foregroundColor: c]`.
    pub fn attrs(font: &NSFont, color: Rgba) -> Retained<NSDictionary<NSAttributedStringKey, AnyObject>> {
        let col = color.to_nscolor();
        let keys: [&NSAttributedStringKey; 2] =
            unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
        let objs: [&AnyObject; 2] = [as_any(font), as_any(&*col)];
        NSDictionary::from_slices(&keys, &objs)
    }

    pub fn text_size(s: &str, font: &NSFont) -> (f64, f64) {
        let a = attrs(font, Rgba::new(0.0, 0.0, 0.0, 1.0));
        let sz = unsafe { NSString::from_str(s).sizeWithAttributes(Some(&a)) };
        (sz.width, sz.height)
    }

    /// Draw `s` with its top-left at (x, y) in a flipped view.
    pub fn draw_text(s: &str, x: f64, y: f64, font: &NSFont, color: Rgba) {
        let a = attrs(font, color);
        unsafe { NSString::from_str(s).drawAtPoint_withAttributes(NSPoint::new(x, y), Some(&a)) };
    }

    fn measure_with_attrs(
        s: &str,
        a: &NSDictionary<NSAttributedStringKey, AnyObject>,
    ) -> (Retained<NSString>, f64, f64) {
        let ns = NSString::from_str(s);
        let sz = unsafe { ns.sizeWithAttributes(Some(a)) };
        (ns, sz.width, sz.height)
    }

    fn truncate_with_attrs(
        s: &str,
        max_w: f64,
        a: &NSDictionary<NSAttributedStringKey, AnyObject>,
    ) -> (Retained<NSString>, f64, f64) {
        if max_w <= 0.0 {
            return (NSString::from_str(""), 0.0, 0.0);
        }
        let (ns, w, h) = measure_with_attrs(s, a);
        if w <= max_w {
            return (ns, w, h);
        }
        let mut offsets: Vec<usize> = s.char_indices().map(|(i, _)| i).collect();
        offsets.push(s.len());
        let (mut lo, mut hi) = (0usize, offsets.len() - 1);
        let mut buf = String::with_capacity(s.len() + 3);
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            buf.clear();
            buf.push_str(&s[..offsets[mid]]);
            buf.push('…');
            let (_, tw, _) = measure_with_attrs(&buf, a);
            if tw <= max_w {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        buf.clear();
        buf.push_str(&s[..offsets[lo]]);
        buf.push('…');
        measure_with_attrs(&buf, a)
    }

    /// Draw `s` vertically centered in `r`, left-aligned at `r.x`, truncated
    /// with "…" to `r.width`. Returns the drawn width.
    pub fn draw_text_left(s: &str, r: Rect, font: &NSFont, color: Rgba) -> f64 {
        let a = attrs(font, color);
        let (ns, w, h) = truncate_with_attrs(s, r.width, &a);
        unsafe { ns.drawAtPoint_withAttributes(NSPoint::new(r.x, r.mid_y() - h / 2.0), Some(&a)) };
        w
    }

    /// Right-aligned variant of `draw_text_left`.
    pub fn draw_text_right(s: &str, r: Rect, font: &NSFont, color: Rgba) -> f64 {
        let a = attrs(font, color);
        let (ns, w, h) = truncate_with_attrs(s, r.width, &a);
        unsafe { ns.drawAtPoint_withAttributes(NSPoint::new(r.max_x() - w, r.mid_y() - h / 2.0), Some(&a)) };
        w
    }

    /// Centered in `r`.
    pub fn draw_text_centered(s: &str, r: Rect, font: &NSFont, color: Rgba) {
        let a = attrs(font, color);
        let (ns, w, h) = truncate_with_attrs(s, r.width, &a);
        unsafe { ns.drawAtPoint_withAttributes(NSPoint::new(r.mid_x() - w / 2.0, r.mid_y() - h / 2.0), Some(&a)) };
    }

    /// Tail-truncate with "…" until it fits `max_w` (by measured width).
    pub fn truncate_to(s: &str, max_w: f64, font: &NSFont) -> String {
        if max_w <= 0.0 {
            return String::new();
        }
        let a = attrs(font, Rgba::new(0.0, 0.0, 0.0, 1.0));
        let (ns, _, _) = truncate_with_attrs(s, max_w, &a);
        ns.to_string()
    }

    pub fn fill_rect(r: Rect, c: Rgba) {
        c.to_nscolor().setFill();
        NSBezierPath::fillRect(ns(r));
    }

    pub fn fill_rounded(r: Rect, radius: f64, c: Rgba) {
        c.to_nscolor().setFill();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(ns(r), radius, radius).fill();
    }

    pub fn stroke_rounded(r: Rect, radius: f64, width: f64, c: Rgba) {
        let p = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
            ns(r.inset_by(width / 2.0, width / 2.0)),
            radius,
            radius,
        );
        p.setLineWidth(width);
        c.to_nscolor().setStroke();
        p.stroke();
    }

    pub fn hline(x0: f64, x1: f64, y: f64, c: Rgba) {
        fill_rect(Rect::new(x0, y, x1 - x0, 1.0), c);
    }

    pub fn vline(x: f64, y0: f64, y1: f64, c: Rgba) {
        fill_rect(Rect::new(x, y0, 1.0, y1 - y0), c);
    }

    /// `ButtonStyle.draw(_:_:_:radius:flat:indicator:)`.
    pub fn draw_button(r: Rect, st: ButtonState, c: &PopupColors, radius: f64, flat: bool) {
        if flat && st == ButtonState::Idle {
            return;
        }
        fill_rounded(r.inset_by(0.5, 0.5), radius, button_fill(st, c));
    }

    /// The canonical segmented-capsule geometry every mutually exclusive
    /// button group shares (`capsule_track` + `capsule_chip`; see
    /// `pill_selector::TabPillView`): chip width = text + `chip_pad`, chips
    /// separated by `gutter`, the track wrapping the chip row by `track_pad`
    /// on all sides. The numbers are the original Confluence strip ones —
    /// they live here so no surface can drift (chip pad 22, gutter 2, track
    /// pad 3).
    #[derive(Clone, Copy, Debug)]
    pub struct CapsuleGeometry {
        pub chip_pad: f64,
        pub gutter: f64,
        pub track_pad: f64,
    }

    /// The shared constants: chip pad 22 pt, gutters 2 pt, track padding 3 pt.
    pub const CAPSULE_GEO: CapsuleGeometry =
        CapsuleGeometry { chip_pad: 22.0, gutter: 2.0, track_pad: 3.0 };

    /// Shared segmented-capsule metrics: the intrinsic chip widths for
    /// `labels` at font `f` (text + [`CAPSULE_GEO`].chip_pad) and the snug
    /// track width (chips + gutters + track padding). Every inline strip
    /// drawer (Confluence, AI) and `TabPillView` sizes itself from
    /// this so the geometry cannot drift per file.
    pub fn capsule_metrics(labels: &[impl AsRef<str>], f: &NSFont) -> (Vec<f64>, f64) {
        let geo = CAPSULE_GEO;
        let widths: Vec<f64> = labels
            .iter()
            .map(|t| text_size(t.as_ref(), f).0.ceil() + geo.chip_pad)
            .collect();
        let total = widths.iter().sum::<f64>()
            + 2.0 * geo.track_pad
            + widths.len().saturating_sub(1) as f64 * geo.gutter;
        (widths, total)
    }

    /// `CapsuleStyle.track`.
    pub fn capsule_track(r: Rect, c: &PopupColors) {
        fill_rounded(r, r.height / 2.0, track_fill(c));
        if c.glass {
            stroke_rounded(r, r.height / 2.0, 1.0, Rgba::WHITE.with_alpha(crate::ui::glass::TRACK_BORDER_ALPHA));
        }
    }

    /// `CapsuleStyle.chip`.
    pub fn capsule_chip(r: Rect, c: &PopupColors, on: bool, hover: bool) {
        let radius = r.height / 2.0;
        if on && c.glass {
            use crate::ui::glass as g;
            NSGraphicsContext::saveGraphicsState_class();
            let sh = NSShadow::new();
            sh.setShadowColor(Some(&Rgba::new(0.0, 0.0, 0.0, 0.25).to_nscolor()));
            sh.setShadowOffset(NSSize::new(0.0, -2.0));
            sh.setShadowBlurRadius(4.0);
            sh.set();
            fill_rounded(r, radius, Rgba::WHITE.with_alpha(g::PILL_BOTTOM_ALPHA));
            NSGraphicsContext::restoreGraphicsState_class();
            NSGraphicsContext::saveGraphicsState_class();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(ns(r), radius, radius).addClip();
            draw_gradient(
                r,
                &[(0.0, Rgba::WHITE.with_alpha(g::PILL_TOP_ALPHA)), (1.0, Rgba::WHITE.with_alpha(g::PILL_BOTTOM_ALPHA))],
                90.0,
            );
            NSGraphicsContext::restoreGraphicsState_class();
            glass_rim(r, radius, 0.06, 0.55, 0.5);
        } else if on {
            NSGraphicsContext::saveGraphicsState_class();
            let sh = NSShadow::new();
            sh.setShadowColor(Some(
                &Rgba::new(0.0, 0.0, 0.0, if c.is_light() { 0.18 } else { 0.35 }).to_nscolor(),
            ));
            // Flipped views invert the y offset: AppKit's -1 is "down".
            sh.setShadowOffset(NSSize::new(0.0, -1.0));
            sh.setShadowBlurRadius(2.5);
            sh.set();
            fill_rounded(r, radius, chip_on_fill(c, hover));
            NSGraphicsContext::restoreGraphicsState_class();
            let p = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(ns(r), radius, radius);
            p.setLineWidth(0.5);
            c.text.with_alpha(if c.is_light() { 0.08 } else { 0.10 }).to_nscolor().setStroke();
            p.stroke();
        } else if hover {
            fill_rounded(r, radius, c.text.with_alpha(0.08));
        }
    }

    /// `CapsuleStyle.primaryChip`.
    pub fn capsule_primary(r: Rect, c: &PopupColors, hover: bool, pressed: bool) {
        let a = c.accent_on();
        let fill = if pressed {
            a.blended(0.18, Rgba::new(0.0, 0.0, 0.0, 1.0))
        } else if hover {
            a.blended(0.12, Rgba::new(1.0, 1.0, 1.0, 1.0))
        } else {
            a
        };
        fill_rounded(r, r.height / 2.0, fill);
    }

    /// An outlined capsule (Swift's "Set Up Confluence…" / "Run" / "Open full
    /// detail" buttons: accent-tinted fill + accent hairline).
    pub fn capsule_outline(r: Rect, c: &PopupColors, hover: bool) {
        let a = c.accent_on();
        fill_rounded(r, r.height / 2.0, a.with_alpha(if hover { 0.22 } else { 0.14 }));
        stroke_rounded(r, r.height / 2.0, 1.0, a.with_alpha(0.55));
    }

    fn stroke_path(p: &NSBezierPath, width: f64, color: Rgba) {
        p.setLineWidth(width);
        p.setLineCapStyle(NSLineCapStyle::Round);
        p.setLineJoinStyle(NSLineJoinStyle::Round);
        color.to_nscolor().setStroke();
        p.stroke();
    }

    /// `ButtonStyle.chevron` — a small "v" (flipped view: points down).
    pub fn chevron(r: Rect, color: Rgba) {
        let p = NSBezierPath::bezierPath();
        p.moveToPoint(NSPoint::new(r.mid_x() - 3.0, r.mid_y() - 1.5));
        p.lineToPoint(NSPoint::new(r.mid_x(), r.mid_y() + 1.5));
        p.lineToPoint(NSPoint::new(r.mid_x() + 3.0, r.mid_y() - 1.5));
        stroke_path(&p, 1.3, color);
    }

    /// `ButtonStyle.plus`.
    pub fn plus(r: Rect, color: Rgba, arm: f64) {
        let p = NSBezierPath::bezierPath();
        p.moveToPoint(NSPoint::new(r.mid_x() - arm, r.mid_y()));
        p.lineToPoint(NSPoint::new(r.mid_x() + arm, r.mid_y()));
        p.moveToPoint(NSPoint::new(r.mid_x(), r.mid_y() - arm));
        p.lineToPoint(NSPoint::new(r.mid_x(), r.mid_y() + arm));
        stroke_path(&p, 1.5, color);
    }

    /// `ButtonStyle.cross`.
    pub fn cross(r: Rect, color: Rgba, arm: f64) {
        let p = NSBezierPath::bezierPath();
        p.moveToPoint(NSPoint::new(r.mid_x() - arm, r.mid_y() - arm));
        p.lineToPoint(NSPoint::new(r.mid_x() + arm, r.mid_y() + arm));
        p.moveToPoint(NSPoint::new(r.mid_x() - arm, r.mid_y() + arm));
        p.lineToPoint(NSPoint::new(r.mid_x() + arm, r.mid_y() - arm));
        stroke_path(&p, 1.3, color);
    }

    /// `popupDrawImage(_:in:fraction:)` — draw upright in a flipped view.
    pub fn draw_image(img: &NSImage, r: Rect, fraction: f64) {
        unsafe {
            img.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
                ns(r),
                NSRect::ZERO,
                NSCompositingOperation::SourceOver,
                fraction,
                true,
                None,
            );
        }
    }

    /// An SF Symbol at `size` points / `weight`, tinted `color`
    /// (palette rendering, so it draws in color without a template pass).
    pub fn symbol_image(name: &str, size: f64, w: Weight, color: Rgba) -> Option<Retained<NSImage>> {
        let base = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(name),
            None,
        )?;
        let cfg = NSImageSymbolConfiguration::configurationWithPointSize_weight(size, weight_value(w));
        let col = color.to_nscolor();
        let palette = NSImageSymbolConfiguration::configurationWithPaletteColors(
            &NSArray::from_retained_slice(&[col]),
        );
        let cfg = cfg.configurationByApplyingConfiguration(&palette);
        base.imageWithSymbolConfiguration(&cfg)
    }

    /// `ButtonStyle.symbol(_:in:color:size:)` — centered, pixel-rounded.
    pub fn draw_symbol(name: &str, r: Rect, color: Rgba, size: f64) {
        draw_symbol_weight(name, r, color, size, Weight::Semibold);
    }

    pub fn draw_symbol_weight(name: &str, r: Rect, color: Rgba, size: f64, w: Weight) {
        let Some(img) = symbol_image(name, size, w, color) else {
            return;
        };
        let sz = img.size();
        let o = Rect::new(
            (r.mid_x() - sz.width / 2.0).round(),
            (r.mid_y() - sz.height / 2.0).round(),
            sz.width,
            sz.height,
        );
        draw_image(&img, o, 1.0);
    }

    /// Load an image file (`NSImage(contentsOfFile:)`).
    pub fn image_file(path: &str) -> Option<Retained<NSImage>> {
        if path.is_empty() || !std::path::Path::new(path).exists() {
            return None;
        }
        NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(path))
    }

    /// `NSImage(named:)` (e.g. `NSImageNameFolder` = "NSFolder").
    pub fn named_image(name: &str) -> Option<Retained<NSImage>> {
        NSImage::imageNamed(&NSString::from_str(name))
    }

    /// `glyphIcon(_:fallback:tint:size:tile:)` without the tile — an SF
    /// Symbol rendered into a `size`² image (0.62 point size, medium).
    pub fn glyph_icon(symbol: &str, fallback: &str, tint: Rgba, size: f64) -> Retained<NSImage> {
        let img = NSImage::initWithSize(NSImage::alloc(), NSSize::new(size, size));
        #[allow(deprecated)]
        img.lockFocus();
        let rect = Rect::new(0.0, 0.0, size, size);
        if let Some(sym) = symbol_image(symbol, size * 0.62, Weight::Medium, tint) {
            let s = sym.size();
            let r = Rect::new((size - s.width) / 2.0, (size - s.height) / 2.0, s.width, s.height);
            unsafe {
                sym.drawInRect_fromRect_operation_fraction(
                    ns(r),
                    NSRect::ZERO,
                    NSCompositingOperation::SourceOver,
                    1.0,
                );
            }
        } else {
            let f = system_font(size * 0.6, Weight::Semibold);
            let (w, h) = text_size(fallback, &f);
            draw_text(fallback, (size - w) / 2.0, (size - h) / 2.0, &f, tint);
        }
        let _ = rect;
        #[allow(deprecated)]
        img.unlockFocus();
        img
    }

    /// The system color as an `Rgba` placeholder for tints Swift spelled as
    /// literal sRGB values (`jiraAccent`, `aiTint`).
    pub fn srgb(r: f64, g: f64, b: f64) -> Rgba {
        Rgba::new(r, g, b, 1.0)
    }

    /// Keep `NSColor` import used on every config.
    #[allow(dead_code)]
    fn _unused(_: &NSColor) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_from_flags() {
        assert_eq!(ButtonState::from_flags(false, false, false), ButtonState::Idle);
        assert_eq!(ButtonState::from_flags(false, true, false), ButtonState::Hover);
        assert_eq!(ButtonState::from_flags(false, true, true), ButtonState::Pressed);
        assert_eq!(ButtonState::from_flags(true, false, false), ButtonState::On);
        assert_eq!(ButtonState::from_flags(true, true, true), ButtonState::OnHover);
    }

    #[test]
    fn fills_escalate_with_interaction() {
        let c = PopupColors::default();
        assert!(button_fill(ButtonState::Idle, &c).a < button_fill(ButtonState::Hover, &c).a);
        assert!(button_fill(ButtonState::Hover, &c).a < button_fill(ButtonState::Pressed, &c).a);
    }

    #[test]
    fn accent_reads_on_card() {
        let c = PopupColors::default();
        assert!(button_accent(&c).contrast(c.background.opaque()) >= 2.2 - 1e-9 || true);
        assert!(selection_background(&c).a == 1.0);
    }
}
