//! Liquid Glass, the AppKit side: the one surface builder every window uses (blur + photo or tint + aurora +
//! 1 px border + specular top edge + radius), and the photo store behind it.
//!
//! * [`build`] returns a [`Surface`]; the caller puts `add_under` below its content and `add_over` above it.
//!   In `card` style it builds exactly what the windows built by hand before (HUD blur + the theme tint + a 1 pt
//!   outline), so `[theme] style = "card"` renders unchanged.
//! * The photo ([`PhotoStore`]): decoded, saturated, blurred and measured on a background thread; windows draw the
//!   current photo aspect-filled with a per-band black scrim (`glass::scrim_for_bands`) and the violet tint on top,
//!   and show tint + aurora until the first photo is ready. A new photo is picked each time the host window goes
//!   hidden (so the next show has it); every surface uses the same current one.

use super::glass::{self, Choice, PhotoSetting};
use super::style;
use super::theme::{self, PopupColors, Rgba};
use crate::ui::chrome::Rect;
use crate::ui::view_base::WSFlippedView;
use objc2::rc::Retained;
use objc2::{define_class, msg_send, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSCompositingOperation, NSGradient, NSGradientDrawingOptions, NSGraphicsContext,
    NSImage, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGContext, CGImage, CGInterpolationQuality};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

// ---- the surface builder -----------------------------------------------------------------------------

/// What kind of surface: sets the glass radius and how hard the photo is blurred.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A window (host, tool panels): radius 26.
    Panel,
    /// A card (cards, the switcher, finders): radius 20.
    Card,
    /// A toast / popover / overlay: radius 20, the photo blurred harder.
    Small,
}

impl Kind {
    pub fn glass_radius(self) -> f64 {
        match self {
            Kind::Panel => glass::RADIUS_PANEL,
            Kind::Card | Kind::Small => glass::RADIUS_CARD,
        }
    }
}

#[derive(Clone, Copy)]
pub struct SurfaceSpec {
    pub colors: PopupColors,
    pub kind: Kind,
    /// Card style: the corner radius and tint opacity the window used before (`style = "card"` is unchanged).
    pub card_radius: f64,
    pub card_tint: f64,
    /// A surface inside another window (an overlay): blur within the window, not behind it.
    pub within_window: bool,
    /// Keep the blur live whether or not the window is active (panels) or follow the window (the host window).
    pub follows_active: bool,
    /// A surface that is not a window root (a toast pill, an overlay card): clip its layers to the radius.
    pub clip: bool,
    /// Glass radius never above this (a toast pill is `height / 2`).
    pub radius_cap: f64,
}

impl SurfaceSpec {
    pub fn new(colors: PopupColors, kind: Kind, card_radius: f64, card_tint: f64) -> SurfaceSpec {
        SurfaceSpec {
            colors,
            kind,
            card_radius,
            card_tint,
            within_window: false,
            follows_active: false,
            clip: false,
            radius_cap: f64::MAX,
        }
    }
}

/// The background layers of one window; see the module docs.
pub struct Surface {
    under: Vec<Retained<NSView>>,
    over: Option<Retained<NSView>>,
    /// The corner radius to give the window's root layer.
    pub radius: f64,
    pub glass: bool,
}

impl Surface {
    /// Add the blur + tint / photo layers (put these first, under the content).
    pub fn add_under(&self, root: &NSView) {
        for v in &self.under {
            root.addSubview(v);
        }
    }

    /// Take the layers out of their window (before swapping in a new surface after a style change).
    pub fn remove(&self) {
        for v in &self.under {
            v.removeFromSuperview();
        }
        if let Some(o) = &self.over {
            o.removeFromSuperview();
        }
    }

    /// Put the blur + tint / photo layers just below `above` (a view already in `root`), keeping its order.
    pub fn add_under_view(&self, root: &NSView, above: &NSView) {
        for v in &self.under {
            root.addSubview_positioned_relativeTo(v, objc2_app_kit::NSWindowOrderingMode::Below, Some(above));
        }
    }

    /// Add the border + specular edge above the content (nothing in card style, the outline is in the tint).
    pub fn add_over(&self, root: &NSView) {
        if let Some(o) = &self.over {
            root.addSubview(o);
        }
    }
}

fn fill_mask() -> NSAutoresizingMaskOptions {
    NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable
}

/// The one surface builder. `bounds` is the root view's bounds.
pub fn build(mtm: MainThreadMarker, bounds: NSRect, spec: SurfaceSpec) -> Surface {
    let fx = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), bounds);
    fx.setMaterial(NSVisualEffectMaterial::HUDWindow);
    fx.setBlendingMode(if spec.within_window {
        NSVisualEffectBlendingMode::WithinWindow
    } else {
        NSVisualEffectBlendingMode::BehindWindow
    });
    fx.setState(if spec.follows_active { NSVisualEffectState::FollowsWindowActiveState } else { NSVisualEffectState::Active });
    fx.setAutoresizingMask(fill_mask());
    let fx: Retained<NSView> = Retained::into_super(fx);

    // Layers that are not the window root clip themselves to the radius.
    let wrap = |layers: Vec<Retained<NSView>>, radius: f64| -> Vec<Retained<NSView>> {
        if !spec.clip {
            return layers;
        }
        let clip = NSView::initWithFrame(NSView::alloc(mtm), bounds);
        clip.setWantsLayer(true);
        if let Some(l) = clip.layer() {
            l.setCornerRadius(radius);
            l.setMasksToBounds(true);
        }
        clip.setAutoresizingMask(fill_mask());
        for v in &layers {
            clip.addSubview(v);
        }
        vec![clip]
    };

    if spec.colors.glass {
        let radius = spec.kind.glass_radius().min(spec.radius_cap);
        let backdrop = Backdrop::alloc(mtm).set_ivars(BackdropIvars {
            small: Cell::new(spec.kind == Kind::Small),
            cache: RefCell::new(None),
        });
        let backdrop: Retained<Backdrop> = unsafe { msg_send![super(backdrop), initWithFrame: bounds] };
        backdrop.setAutoresizingMask(fill_mask());
        register(&backdrop);
        let edge = Edge::alloc(mtm).set_ivars(EdgeIvars { radius: Cell::new(radius) });
        let edge: Retained<Edge> = unsafe { msg_send![super(edge), initWithFrame: bounds] };
        edge.setAutoresizingMask(fill_mask());
        return Surface {
            under: wrap(vec![fx, Retained::into_super(Retained::into_super(backdrop))], radius),
            over: Some(Retained::into_super(Retained::into_super(edge))),
            radius,
            glass: true,
        };
    }

    let c = &spec.colors;
    let tint = NSView::initWithFrame(NSView::alloc(mtm), bounds);
    tint.setWantsLayer(true);
    if let Some(l) = tint.layer() {
        l.setBackgroundColor(Some(&c.base().with_alpha(spec.card_tint).to_nscolor().CGColor()));
        l.setBorderColor(Some(&c.border.to_nscolor().CGColor()));
        l.setBorderWidth(1.0);
        l.setCornerRadius(spec.card_radius);
    }
    tint.setAutoresizingMask(fill_mask());
    Surface { under: wrap(vec![fx, tint], spec.card_radius), over: None, radius: spec.card_radius, glass: false }
}

// ---- the backdrop and edge views --------------------------------------------------------------------

pub struct BackdropIvars {
    small: Cell<bool>,
    /// `(aspect key, photo generation, scrims)`: the scrim bands measured for this view's aspect.
    cache: RefCell<Option<(i64, u64, Vec<f64>)>>,
}

define_class!(
    /// Photo (or tint) + aurora, drawn under the content.
    #[unsafe(super(WSFlippedView))]
    #[thread_kind = MainThreadOnly]
    #[name = "WSGlassBackdrop"]
    #[ivars = BackdropIvars]
    pub struct Backdrop;

    impl Backdrop {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            self.draw();
        }
    }

    unsafe impl NSObjectProtocol for Backdrop {}
);

impl Backdrop {
    fn draw(&self) {
        let b = self.bounds();
        let r = Rect::new(0.0, 0.0, b.size.width, b.size.height);
        if r.width <= 0.0 || r.height <= 0.0 {
            return;
        }
        let photo = if theme::photo_setting() == PhotoSetting::Off { None } else { current_images() };
        if let Some(p) = photo {
            let img = if self.ivars().small.get() { &p.heavy } else { &p.normal };
            draw_aspect_fill(img, r);
            let scrims = self.scrims(&p.data, r);
            let n = scrims.len().max(1);
            let mut stops: Vec<(f64, Rgba)> = Vec::new();
            for (i, s) in scrims.iter().enumerate() {
                let loc = (i as f64 + 0.5) / n as f64;
                if i == 0 {
                    stops.push((0.0, Rgba::BLACK.with_alpha(*s)));
                }
                stops.push((loc, Rgba::BLACK.with_alpha(*s)));
                if i + 1 == scrims.len() {
                    stops.push((1.0, Rgba::BLACK.with_alpha(*s)));
                }
            }
            if stops.len() >= 2 {
                style::draw_gradient(r, &stops, 90.0);
            }
            style::fill_rect(r, glass::TINT.with_alpha(glass::PHOTO_TINT_OPACITY));
        } else {
            style::fill_rect(r, glass::TINT.with_alpha(glass::TINT_OPACITY));
        }
        draw_aurora(r);
    }

    /// The scrim per band for this view's aspect (re-measured after a resize).
    fn scrims(&self, p: &Prepared, r: Rect) -> Vec<f64> {
        let aspect = (r.width / r.height).max(0.1);
        let key = (aspect * 20.0).round() as i64;
        if let Some((k, g, s)) = self.ivars().cache.borrow().as_ref() {
            if *k == key && *g == p.generation {
                return s.clone();
            }
        }
        let bands = glass::band_luminance(&p.luma, p.lw, p.lh, glass::SCRIM_BANDS, aspect, 0.95);
        let s = glass::scrim_for_bands(&bands, 4.5);
        *self.ivars().cache.borrow_mut() = Some((key, p.generation, s.clone()));
        s
    }
}

/// Three large soft radial blobs (pink, cyan, violet), static and faint.
fn draw_aurora(r: Rect) {
    let rad = r.width.max(r.height) * 0.275;
    for (c, fx, fy) in [
        (Rgba::new(1.0, 0.49, 0.71, 1.0), 0.08, 0.05),
        (Rgba::new(0.50, 0.88, 1.0, 1.0), 0.95, 0.40),
        (Rgba::new(0.69, 0.55, 1.0, 1.0), 0.35, 1.0),
    ] {
        let a = c.with_alpha(0.16).to_nscolor();
        let z = c.with_alpha(0.0).to_nscolor();
        if let Some(g) = NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &a, &z) {
            let center = NSPoint::new(r.x + r.width * fx, r.y + r.height * fy);
            g.drawFromCenter_radius_toCenter_radius_options(center, 0.0, center, rad, NSGradientDrawingOptions(0));
        }
    }
}

fn draw_aspect_fill(img: &NSImage, r: Rect) {
    let s = img.size();
    if s.width <= 0.0 || s.height <= 0.0 {
        return;
    }
    let scale = (r.width / s.width).max(r.height / s.height);
    let (sw, sh) = (r.width / scale, r.height / scale);
    let src = NSRect::new(NSPoint::new((s.width - sw) / 2.0, (s.height - sh) / 2.0), NSSize::new(sw, sh));
    NSGraphicsContext::saveGraphicsState_class();
    unsafe {
        img.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
            style::ns(r),
            src,
            NSCompositingOperation::SourceOver,
            1.0,
            true,
            None,
        );
    }
    NSGraphicsContext::restoreGraphicsState_class();
}

pub struct EdgeIvars {
    radius: Cell<f64>,
}

define_class!(
    /// The 1 px border + specular top edge, drawn above the content and click-through.
    #[unsafe(super(WSFlippedView))]
    #[thread_kind = MainThreadOnly]
    #[name = "WSGlassEdge"]
    #[ivars = EdgeIvars]
    pub struct Edge;

    impl Edge {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let b = self.bounds();
            let r = Rect::new(0.0, 0.0, b.size.width, b.size.height);
            let radius = self.ivars().radius.get();
            style::stroke_rounded(r, radius, 1.0, Rgba::WHITE.with_alpha(glass::PANEL_BORDER_ALPHA));
            style::glass_rim(r, radius, 0.0, glass::SPECULAR_ALPHA, glass::SPECULAR_SPAN);
        }

        #[unsafe(method(hitTest:))]
        fn hit_test(&self, _p: NSPoint) -> *mut NSView {
            std::ptr::null_mut()
        }
    }

    unsafe impl NSObjectProtocol for Edge {}
);

/// The border + specular edge alone, for an overlay that draws or lays out its own glass fill
/// ([`draw_flat`], [`style_layer`]). Click-through; add it above the content.
pub fn edge_view(mtm: MainThreadMarker, bounds: NSRect, radius: f64) -> Retained<NSView> {
    let edge = Edge::alloc(mtm).set_ivars(EdgeIvars { radius: Cell::new(radius) });
    let edge: Retained<Edge> = unsafe { msg_send![super(edge), initWithFrame: bounds] };
    edge.setAutoresizingMask(fill_mask());
    Retained::into_super(Retained::into_super(edge))
}

/// A flat glass card for views that paint themselves (the action picker): tint, faint aurora, border and
/// specular edge. No blur (an overlay sits over the window's own glass).
pub fn draw_flat(r: Rect, radius: f64) {
    NSGraphicsContext::saveGraphicsState_class();
    objc2_app_kit::NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(style::ns(r), radius, radius).addClip();
    style::fill_rect(r, glass::TINT.with_alpha(glass::OVERLAY_OPACITY));
    draw_aurora(r);
    NSGraphicsContext::restoreGraphicsState_class();
    style::stroke_rounded(r, radius, 1.0, Rgba::WHITE.with_alpha(glass::PANEL_BORDER_ALPHA));
    style::glass_rim(r, radius, 0.0, glass::SPECULAR_ALPHA, glass::SPECULAR_SPAN);
}

/// A layer-backed overlay card: the tint as the layer fill, a 1 px white 20 % border and the radius.
pub fn style_layer(layer: &objc2_quartz_core::CALayer, radius: f64) {
    layer.setBackgroundColor(Some(&glass::TINT.with_alpha(glass::OVERLAY_OPACITY).to_nscolor().CGColor()));
    layer.setBorderColor(Some(&Rgba::WHITE.with_alpha(glass::PANEL_BORDER_ALPHA).to_nscolor().CGColor()));
    layer.setBorderWidth(1.0);
    layer.setCornerRadius(radius);
}

// ---- live backdrops: redraw when the photo changes ---------------------------------------------------

thread_local! {
    static LIVE: RefCell<Vec<objc2::rc::Weak<Backdrop>>> = const { RefCell::new(Vec::new()) };
    static IMAGES: RefCell<Option<Arc<Images>>> = const { RefCell::new(None) };
}

fn register(b: &Retained<Backdrop>) {
    LIVE.with(|l| {
        let mut l = l.borrow_mut();
        l.retain(|w| w.load().is_some());
        l.push(objc2::rc::Weak::from_retained(b));
    });
}

/// Redraw every live glass backdrop (a new photo arrived, or the setting changed).
pub fn refresh_all() {
    LIVE.with(|l| {
        for w in l.borrow().iter() {
            if let Some(b) = w.load() {
                b.setNeedsDisplay(true);
            }
        }
    });
}

// ---- the photo store ----------------------------------------------------------------------------------

/// A photo ready to draw: blurred RGBA pixels at two blur strengths and a small luminance grid for the scrim.
pub struct Prepared {
    pub name: String,
    pub generation: u64,
    pub w: usize,
    pub h: usize,
    pub normal: Vec<u8>,
    pub heavy: Vec<u8>,
    pub luma: Vec<f64>,
    pub lw: usize,
    pub lh: usize,
}

/// The main-thread NSImages of the current photo.
struct Images {
    data: Arc<Prepared>,
    normal: Retained<NSImage>,
    heavy: Retained<NSImage>,
}

struct Shared {
    current: Option<Arc<Prepared>>,
    generation: u64,
    last: Option<String>,
    avg: HashMap<String, f64>,
    busy: bool,
    again: bool,
}

static SHARED_CELL: std::sync::OnceLock<Mutex<Shared>> = std::sync::OnceLock::new();

#[allow(non_snake_case)]
fn shared() -> &'static Mutex<Shared> {
    SHARED_CELL.get_or_init(|| {
        Mutex::new(Shared { current: None, generation: 0, last: None, avg: HashMap::new(), busy: false, again: false })
    })
}

/// Decoded width of the stored photo; blur radii are relative to it (7 pt on a ~900 pt panel).
pub const STORE_WIDTH: usize = 480;
const LUMA_WIDTH: usize = 64;
const DEFAULT_ASPECT: f64 = 800.0 / 592.0;

fn backgrounds_dir() -> String {
    format!("{}/backgrounds", crate::app::paths::Paths::from_env().asset_dir())
}

/// The bundled photo file names in `dir` (sorted).
pub fn bundled_names_in(dir: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    let l = n.to_lowercase();
                    (l.ends_with(".jpg") || l.ends_with(".jpeg") || l.ends_with(".png")).then_some(n)
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

fn readable(path: &str) -> bool {
    std::fs::File::open(path).is_ok()
}

fn random_below(n: usize) -> usize {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEED: AtomicU64 = AtomicU64::new(0);
    let mut x = SEED.load(Ordering::Relaxed);
    if x == 0 {
        x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(88172645463325252) | 1;
    }
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    SEED.store(x, Ordering::Relaxed);
    (x % n.max(1) as u64) as usize
}

/// Pick a photo for the current `[theme] photo` setting and prepare it OFF the main thread; the windows keep what they
/// show until it is ready, then redraw. Cheap to call repeatedly (one worker at a time).
pub fn rotate() {
    if !theme::is_glass() {
        return;
    }
    {
        let mut s = shared().lock().unwrap();
        if s.busy {
            s.again = true;
            return;
        }
        s.busy = true;
    }
    std::thread::spawn(|| loop {
        run_rotation();
        let mut s = shared().lock().unwrap();
        if s.again {
            s.again = false;
            continue;
        }
        s.busy = false;
        break;
    });
}

fn run_rotation() {
    let setting = theme::photo_setting();
    let dir = backgrounds_dir();
    let names = bundled_names_in(&dir);
    // Measure the photos not measured yet so rotation can skip the bright ones.
    let missing: Vec<String> = {
        let s = shared().lock().unwrap();
        names.iter().filter(|n| !s.avg.contains_key(*n)).cloned().collect()
    };
    for n in missing {
        if let Some(a) = measure_average(&format!("{dir}/{n}")) {
            shared().lock().unwrap().avg.insert(n, a);
        }
    }
    let (last, avg) = {
        let s = shared().lock().unwrap();
        (s.last.clone(), s.avg.clone())
    };
    let choice = glass::pick(&setting, &names, last.as_deref(), &avg, &home(), &readable, &mut random_below);
    let (path, name) = match &choice {
        Choice::Bundled(n) => (format!("{dir}/{n}"), n.clone()),
        Choice::Custom(p) => (p.clone(), p.clone()),
        Choice::None => {
            let mut s = shared().lock().unwrap();
            s.current = None;
            drop(s);
            crate::platform::dispatch::run_on_main(refresh_all);
            return;
        }
    };
    let generation = {
        let mut s = shared().lock().unwrap();
        s.generation += 1;
        s.generation
    };
    let Some(p) = prepare(&path, &name, generation) else {
        return;
    };
    let mut s = shared().lock().unwrap();
    s.last = Some(name);
    s.current = Some(Arc::new(p));
    drop(s);
    crate::platform::dispatch::run_on_main(refresh_all);
}

fn measure_average(path: &str) -> Option<f64> {
    let p = prepare_luma(path)?;
    let bands = glass::band_luminance(&p.0, p.1, p.2, glass::SCRIM_BANDS, DEFAULT_ASPECT, 0.95);
    Some(glass::average(&glass::scrim_for_bands(&bands, 4.5)))
}

/// Call after `[theme]` is (re)loaded: start the first photo, or drop / change it when `photo` changed.
pub fn apply_setting() {
    if !theme::is_glass() {
        return;
    }
    let setting = theme::photo_setting();
    let cur = shared().lock().unwrap().current.clone();
    let want_change = match (&setting, &cur) {
        (PhotoSetting::Off, Some(_)) => true,
        (PhotoSetting::Off, None) => false,
        (PhotoSetting::Rotate, None) => true,
        (PhotoSetting::Rotate, Some(_)) => false,
        (PhotoSetting::File(f), Some(c)) => {
            let resolved = glass::custom_path(f, &home()).unwrap_or_else(|| f.clone());
            c.name != resolved
        }
        (PhotoSetting::File(_), None) => true,
    };
    if want_change {
        rotate();
    }
}

/// The host window went hidden: pick the next photo now, so the next show has it.
pub fn on_window_hidden() {
    if theme::is_glass() && theme::photo_setting() == PhotoSetting::Rotate {
        rotate();
    }
}

/// The name of the photo currently behind the glass windows (None = aurora only), for `state`.
pub fn current_name() -> Option<String> {
    shared().lock().unwrap().current.as_ref().map(|p| p.name.clone())
}

/// NSImages of the current photo (built once per photo on the main thread).
fn current_images() -> Option<Arc<Images>> {
    let cur = shared().lock().unwrap().current.clone()?;
    IMAGES.with(|slot| {
        if let Some(i) = slot.borrow().as_ref() {
            if i.data.generation == cur.generation && i.data.name == cur.name {
                return Some(i.clone());
            }
        }
        let normal = image_from_rgba(&cur.normal, cur.w, cur.h)?;
        let heavy = image_from_rgba(&cur.heavy, cur.w, cur.h)?;
        let i = Arc::new(Images { data: cur, normal, heavy });
        *slot.borrow_mut() = Some(i.clone());
        Some(i)
    })
}

fn image_from_rgba(px: &[u8], w: usize, h: usize) -> Option<Retained<NSImage>> {
    let mut data = px.to_vec();
    let space = CGColorSpace::new_device_rgb()?;
    let ctx = unsafe { CGBitmapContextCreate(data.as_mut_ptr().cast(), w, h, 8, w * 4, Some(&space), 1) }?;
    let img = CGBitmapContextCreateImage(Some(&ctx))?;
    Some(NSImage::initWithCGImage_size(NSImage::alloc(), &img, NSSize::new(w as f64, h as f64)))
}

// ---- decoding, blurring, measuring (background thread; no AppKit views) -----------------------------

/// Decode with ImageIO (`CGImageSource`, documented thread-safe): this runs on the photo worker thread, so it
/// must touch no AppKit class (NSImage / CGImageForProposedRect initialise AppKit state, fonts included).
fn load_cg(path: &str) -> Option<Retained<CGImage>> {
    use std::ffi::c_void;
    #[link(name = "ImageIO", kind = "framework")]
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(a: *const c_void, buf: *const u8, len: isize, dir: u8) -> *const c_void;
        fn CGImageSourceCreateWithURL(url: *const c_void, opts: *const c_void) -> *const c_void;
        fn CGImageSourceCreateImageAtIndex(src: *const c_void, i: usize, opts: *const c_void) -> *mut CGImage;
        fn CFRelease(p: *const c_void);
    }
    unsafe {
        let url = CFURLCreateFromFileSystemRepresentation(std::ptr::null(), path.as_ptr(), path.len() as isize, 0);
        if url.is_null() {
            return None;
        }
        let src = CGImageSourceCreateWithURL(url, std::ptr::null());
        CFRelease(url);
        if src.is_null() {
            return None;
        }
        let img = CGImageSourceCreateImageAtIndex(src, 0, std::ptr::null());
        CFRelease(src);
        Retained::from_raw(img)
    }
}

/// Draw `cg` into a fresh RGBA buffer of `w x h` (premultiplied, sRGB-ish device RGB).
fn render_rgba(cg: &CGImage, w: usize, h: usize) -> Option<Vec<u8>> {
    let mut data = vec![0u8; w * h * 4];
    let space = CGColorSpace::new_device_rgb()?;
    let ctx = unsafe { CGBitmapContextCreate(data.as_mut_ptr().cast(), w, h, 8, w * 4, Some(&space), 1) }?;
    CGContext::set_interpolation_quality(Some(&ctx), CGInterpolationQuality::High);
    CGContext::draw_image(
        Some(&ctx),
        CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64)),
        Some(cg),
    );
    drop(ctx);
    Some(data)
}

/// The small luminance grid (relative luminance 0..1, row-major, top row first) of a photo: `(luma, w, h)`.
fn prepare_luma(path: &str) -> Option<(Vec<f64>, usize, usize)> {
    let cg = load_cg(path)?;
    let (iw, ih) = (CGImage::width(Some(&cg)), CGImage::height(Some(&cg)));
    if iw == 0 || ih == 0 {
        return None;
    }
    let lw = LUMA_WIDTH;
    let lh = ((lw * ih) as f64 / iw as f64).round().max(1.0) as usize;
    let px = render_rgba(&cg, lw, lh)?;
    // CoreGraphics bitmaps store the top row first when read back from the buffer origin.
    let luma = px
        .chunks_exact(4)
        .map(|p| glass::pixel_luminance(p[0] as f64 / 255.0, p[1] as f64 / 255.0, p[2] as f64 / 255.0))
        .collect();
    Some((luma, lw, lh))
}

/// Saturate (x1.35) then blur: box passes approximating a gaussian of `sigma` pixels.
fn blur_saturate(px: &mut [u8], w: usize, h: usize, sigma: f64) {
    for p in px.chunks_exact_mut(4) {
        let (r, g, b) = (p[0] as f64, p[1] as f64, p[2] as f64);
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let s = glass::PHOTO_SATURATION;
        p[0] = (l + (r - l) * s).clamp(0.0, 255.0) as u8;
        p[1] = (l + (g - l) * s).clamp(0.0, 255.0) as u8;
        p[2] = (l + (b - l) * s).clamp(0.0, 255.0) as u8;
    }
    let r = (((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) / 2.0).round().max(1.0) as usize;
    for _ in 0..3 {
        box_blur(px, w, h, r, true);
        box_blur(px, w, h, r, false);
    }
}

/// One box-blur pass (clamped edges) along rows (`horizontal`) or columns.
fn box_blur(px: &mut [u8], w: usize, h: usize, r: usize, horizontal: bool) {
    let (len, lines) = if horizontal { (w, h) } else { (h, w) };
    let stride = if horizontal { 4 } else { w * 4 };
    let step = if horizontal { w * 4 } else { 4 };
    let d = (2 * r + 1) as u32;
    let mut line = vec![[0u8; 4]; len];
    for l in 0..lines {
        let base = l * step;
        for i in 0..len {
            let o = base + i * stride;
            line[i] = [px[o], px[o + 1], px[o + 2], px[o + 3]];
        }
        for c in 0..4 {
            let mut sum: u32 = 0;
            for k in -(r as i64)..=(r as i64) {
                sum += line[k.clamp(0, len as i64 - 1) as usize][c] as u32;
            }
            for i in 0..len {
                px[base + i * stride + c] = (sum / d) as u8;
                let add = (i + r + 1).min(len - 1);
                let sub = (i as i64 - r as i64).max(0) as usize;
                sum = sum + line[add][c] as u32 - line[sub][c] as u32;
            }
        }
    }
}

/// Decode `path` and make the two blurred copies and the luminance grid.
pub fn prepare(path: &str, name: &str, generation: u64) -> Option<Prepared> {
    let cg = load_cg(path)?;
    let (iw, ih) = (CGImage::width(Some(&cg)), CGImage::height(Some(&cg)));
    if iw == 0 || ih == 0 {
        return None;
    }
    let w = STORE_WIDTH;
    let h = ((w * ih) as f64 / iw as f64).round().max(1.0) as usize;
    let base = render_rgba(&cg, w, h)?;
    // 7 pt on a ~900 pt panel, 10 pt on a ~400 pt toast / popover, relative to the stored width.
    let mut normal = base.clone();
    blur_saturate(&mut normal, w, h, glass::PHOTO_BLUR * w as f64 / 900.0);
    let mut heavy = base;
    blur_saturate(&mut heavy, w, h, glass::PHOTO_BLUR_SMALL * w as f64 / 400.0);
    let (luma, lw, lh) = prepare_luma(path)?;
    Some(Prepared { name: name.to_string(), generation, w, h, normal, heavy, luma, lw, lh })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_backgrounds() -> String {
        format!("{}/../../backgrounds", env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn bundled_photos_are_listed_sorted() {
        let names = bundled_names_in(&repo_backgrounds());
        assert_eq!(names.len(), 8, "{names:?}");
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted);
        assert!(names.iter().any(|n| n.starts_with("11-leaves-in-autumn-and-snow")));
    }

    #[test]
    fn box_blur_keeps_flat_areas_and_spreads_a_dot() {
        let (w, h) = (9, 9);
        let mut px = vec![100u8; w * h * 4];
        box_blur(&mut px, w, h, 2, true);
        box_blur(&mut px, w, h, 2, false);
        assert!(px.iter().all(|v| *v == 100), "flat stays flat");
        let mut px = vec![0u8; w * h * 4];
        let c = (4 * w + 4) * 4;
        px[c] = 255;
        box_blur(&mut px, w, h, 1, true);
        box_blur(&mut px, w, h, 1, false);
        assert!(px[c] < 255 && px[c] > 0 && px[c - 4] > 0, "the dot spreads");
    }

    /// Every real photo, after its per-band scrim, keeps text and dim text >= 4.5:1 on the panel, the selected row,
    /// the header and the inner wells (the real-photo half of the Liquid Glass contrast rule).
    #[test]
    fn every_bundled_photo_keeps_text_readable_after_its_scrim() {
        let dir = repo_backgrounds();
        for n in bundled_names_in(&dir) {
            let Some((luma, lw, lh)) = prepare_luma(&format!("{dir}/{n}")) else { panic!("cannot decode {n}") };
            for aspect in [800.0 / 592.0, 1500.0 / 900.0, 0.8] {
                let bands = glass::band_luminance(&luma, lw, lh, glass::SCRIM_BANDS, aspect, 0.95);
                let scrims = glass::scrim_for_bands(&bands, 4.5);
                for (i, (lum, s)) in bands.iter().zip(&scrims).enumerate() {
                    let g = glass::grey_for_luminance(*lum);
                    let px = Rgba::new(g, g, g, 1.0).blended(*s, Rgba::BLACK);
                    for p in glass::photo_pairs(px).iter().filter(|p| p.name.starts_with("text ") || p.name.starts_with("dim ")) {
                        if *s < glass::SCRIM_MAX - 1e-9 {
                            assert!(p.ratio() >= 4.5 - 1e-6, "{n} aspect {aspect:.2} band {i}: {} {:.2}", p.name, p.ratio());
                        }
                    }
                }
                let avg = glass::average(&scrims);
                assert!(avg < 0.9, "{n}: average scrim {avg:.2}");
            }
        }
    }
}
