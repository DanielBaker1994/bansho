//! `window-shot` (the MCP bridge's `ks_raw window-shot`): the daemon draws its OWN shared window into a
//! PNG. It never captures the screen, so it needs no Screen Recording grant; views that draw outside
//! AppKit's cache path (a Metal/GL layer) may come out blank.

pub const WINDOW_SHOT_USAGE: &str = "window-shot [--view VIEW] [--out PATH.png]";

/// `window-shot` arguments, tab-separated: `--view <view>` (open it first), `--out <path.png>`
/// (default a temp file). Pure, so the parser is unit-testable.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowShotArgs {
    pub view: Option<String>,
    pub out: Option<String>,
}

impl WindowShotArgs {
    pub fn parse(words: &[String]) -> Result<WindowShotArgs, String> {
        let mut a = WindowShotArgs::default();
        let mut i = 0usize;
        while i < words.len() {
            let w = words[i].as_str();
            match w {
                "--view" | "-v" => a.view = Some(value(words, &mut i, w)?),
                "--out" | "-o" => a.out = Some(value(words, &mut i, w)?),
                "-h" | "--help" => return Err(format!("usage: bansho {WINDOW_SHOT_USAGE}")),
                _ => return Err(format!("unknown argument {w}\nusage: bansho {WINDOW_SHOT_USAGE}")),
            }
            i += 1;
        }
        Ok(a)
    }
}

fn value(words: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    *i += 1;
    if *i >= words.len() || words[*i].is_empty() {
        return Err(format!("{flag} needs a value"));
    }
    Ok(words[*i].clone())
}

/// Expand a leading `~/` (the one path rule `--out` needs).
pub fn expand_tilde(p: &str) -> String {
    match (p.strip_prefix("~/"), std::env::var("HOME")) {
        (Some(rest), Ok(home)) => format!("{home}/{rest}"),
        _ => p.to_string(),
    }
}

/// The app draws its own window — the frame view, so the title bar is included — into a bitmap and
/// encodes it as PNG. Main thread only.
#[cfg(target_os = "macos")]
pub fn window_self_render_png(window_id: u32) -> Result<Vec<u8>, String> {
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{NSApplication, NSBitmapImageFileType, NSBitmapImageRepPropertyKey};
    use objc2_foundation::NSDictionary;
    let mtm = objc2::MainThreadMarker::new().ok_or("window self-render needs the main thread")?;
    let app = NSApplication::sharedApplication(mtm);
    let window = app
        .windowWithWindowNumber(window_id as isize)
        .ok_or_else(|| format!("no window {window_id}"))?;
    let content = window.contentView().ok_or("window has no content view")?;
    let view = unsafe { content.superview() }.unwrap_or(content.clone());
    // Layer-backed views paint backgrounds and some content straight into their CALayers, which
    // `cacheDisplayInRect` skips (it only replays drawRect:), so render the layer tree when there is one.
    if let Some(png) = render_layer_png(&view).or_else(|| render_layer_png(&content)) {
        return Ok(png);
    }
    let rect = view.bounds();
    let rep = view
        .bitmapImageRepForCachingDisplayInRect(rect)
        .ok_or("could not allocate a bitmap for the window")?;
    view.cacheDisplayInRect_toBitmapImageRep(rect, &rep);
    let props: objc2::rc::Retained<NSDictionary<NSBitmapImageRepPropertyKey, AnyObject>> = NSDictionary::new();
    let png = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &props) }
        .ok_or("could not encode PNG")?;
    Ok(png.to_vec())
}

/// `view.layer` rendered into a 2x sRGB bitmap and encoded as PNG; `None` when the view has no layer or
/// the bitmap cannot be made.
#[cfg(target_os = "macos")]
fn render_layer_png(view: &objc2_app_kit::NSView) -> Option<Vec<u8>> {
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSBitmapImageRepPropertyKey};
    use objc2_core_graphics::{
        kCGColorSpaceSRGB, CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGContext,
        CGImageAlphaInfo,
    };
    use objc2_foundation::NSDictionary;
    let layer = view.layer()?;
    let b = view.bounds();
    let scale = 2.0;
    let (w, h) = ((b.size.width * scale) as usize, (b.size.height * scale) as usize);
    if w == 0 || h == 0 {
        return None;
    }
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    let ctx = unsafe {
        CGBitmapContextCreate(std::ptr::null_mut(), w, h, 8, 0, Some(&*space), CGImageAlphaInfo::PremultipliedLast.0)
    }?;
    // CALayer draws in its own geometry; a flipped root layer needs a flipped context.
    if layer.isGeometryFlipped() {
        CGContext::translate_ctm(Some(&*ctx), 0.0, h as f64);
        CGContext::scale_ctm(Some(&*ctx), scale, -scale);
    } else {
        CGContext::scale_ctm(Some(&*ctx), scale, scale);
    }
    layer.renderInContext(&ctx);
    let img = CGBitmapContextCreateImage(Some(&*ctx))?;
    let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &img);
    let props: objc2::rc::Retained<NSDictionary<NSBitmapImageRepPropertyKey, AnyObject>> = NSDictionary::new();
    let data = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &props) }?;
    Some(data.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(words: &[&str]) -> Vec<String> {
        words.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_view_and_out() {
        let a = WindowShotArgs::parse(&w(&["--view", "jira", "-o", "/tmp/x.png"])).unwrap();
        assert_eq!(a.view.as_deref(), Some("jira"));
        assert_eq!(a.out.as_deref(), Some("/tmp/x.png"));
        assert_eq!(WindowShotArgs::parse(&[]).unwrap(), WindowShotArgs::default());
    }

    #[test]
    fn rejects_unknown_and_missing_values() {
        assert!(WindowShotArgs::parse(&w(&["--scale", "2"])).unwrap_err().contains("unknown argument"));
        assert!(WindowShotArgs::parse(&w(&["--out"])).unwrap_err().contains("needs a value"));
    }
}
