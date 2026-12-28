//! Live pictures of other windows, drawn by the window manager on top of everything else in ours.
use smooth_shapes::{rect, Rect};
use std::ffi::c_void;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;

/// One requested live window thumbnail in back-to-front Z-order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThumbItem {
    pub source: isize,
    pub rect: Rect,
    pub opacity: f32,
}

impl ThumbItem {
    pub fn new(source: isize, rect: Rect) -> Self {
        Self { source, rect, opacity: 1.0 }
    }
    pub fn with_opacity(source: isize, rect: Rect, opacity: f32) -> Self {
        Self { source, rect, opacity: opacity.clamp(0.0, 1.0) }
    }
}

type Shared = unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;

/// Not in the documentation, but what the system's own window switcher is made of. Without it
/// the pictures still work, only their corners are square.
fn shared() -> Option<Shared> {
    unsafe {
        let f = GetProcAddress(GetModuleHandleW(w!("dwmapi.dll")).ok()?, PCSTR(147 as _))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Shared>(f))
    }
}

struct Tree {
    dev: IDCompositionDesktopDevice,
    host: IDCompositionVisual2,
    _target: IDCompositionTarget,
}

impl Tree {
    fn new(win: HWND) -> Option<Tree> {
        unsafe {
            (|| -> Result<Tree> {
                let dev: IDCompositionDesktopDevice = DCompositionCreateDevice2(None)?;
                let _target = dev.CreateTargetForHwnd(win, true)?;
                let host = dev.CreateVisual()?;
                _target.SetRoot(&host)?;
                Ok(Tree { dev, host, _target })
            })()
            .ok()
        }
    }
    fn valid(&self) -> bool {
        unsafe {
            match self.dev.cast::<IDCompositionDevice>() {
                Ok(d) => d.CheckDeviceState().is_ok_and(|ok| ok.as_bool()),
                Err(_) => true,
            }
        }
    }
}

pub struct Thumbs {
    win: HWND,
    tree: Option<Tree>,
    shown: Vec<Pic>,
    /// The last list applied on the current tree, including windows DWM refused to register.
    wanted: Vec<ThumbItem>,
}

struct Rounded {
    page: IDCompositionVisual2,
    clip: IDCompositionRectangleClip,
    fx: IDCompositionEffectGroup,
    scale: IDCompositionScaleTransform,
    translate: IDCompositionTranslateTransform,
}

struct Pic {
    source: isize,
    src_size: (f32, f32),
    /// The place it was given, and the part of it that it fills.
    at: Rect,
    fills: Rect,
    k: f32,
    opacity: f32,
    id: isize,
    /// Only with rounded corners.
    rounded: Option<Rounded>,
}

#[derive(Debug, PartialEq)]
enum Recovery {
    /// Committed cleanly, or nothing needed DirectComposition.
    Done,
    /// Device failed on first try: drop it, build a fresh one, and try rounded thumbnails again.
    Rebuild,
    /// Still failing after a rebuild: drop it and fall back to plain DWM thumbnails.
    Plain,
}

fn after_commit(ok: bool, rebuilt: bool) -> Recovery {
    if ok {
        Recovery::Done
    } else if !rebuilt {
        Recovery::Rebuild
    } else {
        Recovery::Plain
    }
}

fn settled(tree_valid: bool, wanted: &[ThumbItem], list: &[ThumbItem]) -> bool {
    tree_valid && wanted == list
}

fn fit_rect(at: Rect, src: (f32, f32)) -> (Rect, f32) {
    let k = (at.w / src.0).min(at.h / src.1).clamp(0.01, 1.0);
    let q = at.center((src.0 * k).round(), (src.1 * k).round());
    (rect(q.x.round(), q.y.round(), q.w, q.h), k)
}

/// Smooth GPU cubic ease-out `f(t) = a + (b - a)*(3u - 3u^2 + u^3)` (`u = t / dur`).
fn ease_out_anim(dev: &IDCompositionDesktopDevice, from: f32, to: f32, dur: Duration) -> Result<IDCompositionAnimation> {
    let t = dur.as_secs_f32().max(0.001);
    let d = to - from;
    unsafe {
        let anim = dev.CreateAnimation()?;
        anim.AddCubic(0.0, from, 3.0 * d / t, -3.0 * d / (t * t), d / (t * t * t))?;
        anim.End(t as f64, to)?;
        Ok(anim)
    }
}

impl Thumbs {
    pub fn new(win: isize) -> Thumbs {
        Thumbs { win: HWND(win as _), tree: None, shown: vec![], wanted: vec![] }
    }
    /// Whether the composition device, if created, is still valid.
    pub fn healthy(&self) -> bool {
        self.tree.as_ref().is_none_or(Tree::valid)
    }
    fn tree(&mut self) -> Option<&Tree> {
        if !self.healthy() {
            self.tree = None;
        }
        if self.tree.is_none() {
            self.tree = Tree::new(self.win);
        }
        self.tree.as_ref()
    }
    /// Whether this exact list has already been applied on a healthy device.
    pub fn shows(&self, list: &[ThumbItem]) -> bool {
        settled(self.healthy(), &self.wanted, list)
    }
    /// Drop the composition device so the next preview builds a fresh one after a display or DWM reset.
    pub fn recover(&mut self) {
        self.clear();
        self.tree = None;
    }
    /// Show exactly these windows at these places (opaque, instant), in pixels of our window.
    pub fn show(&mut self, list: &[(isize, Rect)], radius: f32) {
        let items: Vec<ThumbItem> = list.iter().map(|&(h, r)| ThumbItem::new(h, r)).collect();
        self.show_styled(&items, radius, None);
    }
    /// Show live window thumbnails in back-to-front Z-order with per-item opacity and optional GPU motion.
    pub fn show_styled(&mut self, list: &[ThumbItem], radius: f32, animate: Option<Duration>) {
        if !self.healthy() {
            self.recover();
        }
        if self.wanted == list {
            return;
        }
        self.apply(list, radius, true, animate);
        let mut rebuilt = false;
        loop {
            let ok = self.tree.as_ref().is_none_or(|t| unsafe { t.dev.Commit() }.is_ok());
            match after_commit(ok, rebuilt) {
                Recovery::Done => break,
                Recovery::Rebuild => {
                    rebuilt = true;
                    self.recover();
                    self.apply(list, radius, true, None);
                }
                Recovery::Plain => {
                    self.recover();
                    self.apply(list, radius, false, None);
                    break;
                }
            }
        }
        self.wanted.clear();
        self.wanted.extend_from_slice(list);
    }
    fn apply(&mut self, list: &[ThumbItem], radius: f32, rounded: bool, animate: Option<Duration>) {
        let mut old = std::mem::take(&mut self.shown);
        // Remove kept visuals from host first so we can re-insert in exact back-to-front Z-order.
        if let Some(t) = &self.tree {
            for p in &old {
                if let Some(r) = &p.rounded {
                    unsafe {
                        let _ = t.host.RemoveVisual(&r.page);
                    }
                }
            }
        }
        for item in list {
            let pic = match old.iter().position(|p| p.source == item.source) {
                Some(i) => {
                    let mut p = old.remove(i);
                    if let Some(t) = &self.tree {
                        if let Some(r) = &p.rounded {
                            unsafe {
                                let _ = t.host.AddVisual(&r.page, false, None);
                            }
                        }
                    }
                    p.retarget(self.tree.as_ref(), item.rect, item.opacity, radius, animate);
                    Some(p)
                }
                None => self.add(*item, radius, rounded),
            };
            self.shown.extend(pic);
        }
        for p in old {
            self.drop_pic(p);
        }
    }
    /// Whether any of these windows is on show.
    pub fn any(&self, list: &[ThumbItem]) -> bool {
        self.shown.iter().any(|p| list.iter().any(|l| l.source == p.source))
    }
    pub fn clear(&mut self) {
        self.wanted.clear();
        if self.shown.is_empty() {
            if !self.healthy() {
                self.tree = None;
            }
            return;
        }
        for p in std::mem::take(&mut self.shown) {
            self.drop_pic(p);
        }
        if let Some(t) = &self.tree {
            if !t.valid() || unsafe { t.dev.Commit() }.is_err() {
                self.tree = None;
            }
        }
    }
    fn drop_pic(&self, p: Pic) {
        unsafe {
            let _ = DwmUnregisterThumbnail(p.id);
            if let (Some(r), Some(t)) = (p.rounded, &self.tree) {
                let _ = t.host.RemoveVisual(&r.page);
            }
        }
    }
    fn add(&mut self, item: ThumbItem, radius: f32, rounded: bool) -> Option<Pic> {
        let win = self.win;
        let source = HWND(item.source as _);
        unsafe {
            let plain = DwmRegisterThumbnail(win, source).ok()?;
            let size = DwmQueryThumbnailSourceSize(plain).unwrap_or_default();
            if size.cx <= 0 || size.cy <= 0 {
                let _ = DwmUnregisterThumbnail(plain);
                return None;
            }
            let src_size = (size.cx as f32, size.cy as f32);
            let (q, k) = fit_rect(item.rect, src_size);
            let whole = RECT { left: 0, top: 0, right: size.cx, bottom: size.cy };
            if rounded {
                if let (Some(f), Some(t)) = (shared(), self.tree()) {
                    const ENABLE_3D: u32 = 0x400_0000;
                    let p = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D,
                        rcDestination: whole,
                        rcSource: whole,
                        opacity: 255,
                        fVisible: true.into(),
                        ..Default::default()
                    };
                    let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
                    if f(win, source, 2, &p, t.dev.as_raw(), &mut v, &mut id).is_ok() && !v.is_null() {
                        let v = IUnknown::from_raw(v);
                        if let Ok(rnd) = place(t, &v, q, k, src_size, radius, item.opacity) {
                            let _ = DwmUnregisterThumbnail(plain);
                            return Some(Pic { source: item.source, src_size, at: item.rect, fills: q, k, opacity: item.opacity, id, rounded: Some(rnd) });
                        }
                        let _ = DwmUnregisterThumbnail(id);
                    }
                }
            }
            let p = Pic { source: item.source, src_size, at: item.rect, fills: q, k, opacity: item.opacity, id: plain, rounded: None };
            p.put_plain();
            Some(p)
        }
    }
}

impl Pic {
    fn retarget(&mut self, tree: Option<&Tree>, at: Rect, opacity: f32, radius: f32, animate: Option<Duration>) {
        let (prev_q, prev_k, prev_op) = (self.fills, self.k, self.opacity);
        let (q, k) = fit_rect(at, self.src_size);
        self.at = at;
        self.fills = q;
        self.k = k;
        self.opacity = opacity;
        match (&self.rounded, tree) {
            (Some(r), Some(t)) => unsafe {
                let rad = radius / k;
                let _ = r.clip.SetTopLeftRadiusX2(rad);
                let _ = r.clip.SetTopLeftRadiusY2(rad);
                let _ = r.clip.SetTopRightRadiusX2(rad);
                let _ = r.clip.SetTopRightRadiusY2(rad);
                let _ = r.clip.SetBottomLeftRadiusX2(rad);
                let _ = r.clip.SetBottomLeftRadiusY2(rad);
                let _ = r.clip.SetBottomRightRadiusX2(rad);
                let _ = r.clip.SetBottomRightRadiusY2(rad);
                if let Some(dur) = animate.filter(|d| !d.is_zero()) {
                    if let Ok(ax) = ease_out_anim(&t.dev, prev_q.x, q.x, dur) {
                        let _ = r.translate.SetOffsetX(&ax);
                    }
                    if let Ok(ay) = ease_out_anim(&t.dev, prev_q.y, q.y, dur) {
                        let _ = r.translate.SetOffsetY(&ay);
                    }
                    if let Ok(ak) = ease_out_anim(&t.dev, prev_k, k, dur) {
                        let _ = r.scale.SetScaleX(&ak);
                        let _ = r.scale.SetScaleY(&ak);
                    }
                    if (prev_op - opacity).abs() > 0.005 {
                        if let Ok(ao) = ease_out_anim(&t.dev, prev_op, opacity, dur) {
                            let _ = r.fx.SetOpacity(&ao);
                        }
                    } else {
                        let _ = r.fx.SetOpacity2(opacity);
                    }
                } else {
                    let _ = r.translate.SetOffsetX2(q.x);
                    let _ = r.translate.SetOffsetY2(q.y);
                    let _ = r.scale.SetScaleX2(k);
                    let _ = r.scale.SetScaleY2(k);
                    let _ = r.fx.SetOpacity2(opacity);
                }
            },
            _ => self.put_plain(),
        }
    }
    fn put_plain(&self) {
        let q = self.fills;
        let to = RECT { left: q.x as i32, top: q.y as i32, right: q.right() as i32, bottom: q.bottom() as i32 };
        let p = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY,
            rcDestination: to,
            opacity: (self.opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
            fVisible: true.into(),
            ..Default::default()
        };
        unsafe {
            let _ = DwmUpdateThumbnailProperties(self.id, &p);
        }
    }
}

fn place(t: &Tree, v: &IUnknown, at: Rect, k: f32, size: (f32, f32), radius: f32, opacity: f32) -> Result<Rounded> {
    unsafe {
        let v: IDCompositionVisual2 = v.cast()?;
        let clip = t.dev.CreateRectangleClip()?;
        clip.SetLeft2(0.0)?;
        clip.SetTop2(0.0)?;
        clip.SetRight2(size.0)?;
        clip.SetBottom2(size.1)?;
        let q = radius / k;
        clip.SetTopLeftRadiusX2(q)?;
        clip.SetTopLeftRadiusY2(q)?;
        clip.SetTopRightRadiusX2(q)?;
        clip.SetTopRightRadiusY2(q)?;
        clip.SetBottomLeftRadiusX2(q)?;
        clip.SetBottomLeftRadiusY2(q)?;
        clip.SetBottomRightRadiusX2(q)?;
        clip.SetBottomRightRadiusY2(q)?;

        let scale = t.dev.CreateScaleTransform()?;
        scale.SetScaleX2(k)?;
        scale.SetScaleY2(k)?;
        let translate = t.dev.CreateTranslateTransform()?;
        translate.SetOffsetX2(at.x)?;
        translate.SetOffsetY2(at.y)?;
        let group = t.dev.CreateTransformGroup(&[Some(scale.cast::<IDCompositionTransform>()?), Some(translate.cast::<IDCompositionTransform>()?)])?;

        let fx = t.dev.CreateEffectGroup()?;
        fx.SetOpacity2(opacity)?;

        let page = t.dev.CreateVisual()?;
        page.SetTransform(&group)?;
        page.SetClip(&clip)?;
        page.SetEffect(&fx)?;
        page.AddVisual(&v, false, None)?;
        t.host.AddVisual(&page, false, None)?;
        Ok(Rounded { page, clip, fx, scale, translate })
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_failure_rebuilds_once_then_falls_back_to_plain() {
        assert_eq!(after_commit(true, false), Recovery::Done);
        assert_eq!(after_commit(true, true), Recovery::Done);
        assert_eq!(after_commit(false, false), Recovery::Rebuild);
        assert_eq!(after_commit(false, true), Recovery::Plain);
    }

    #[test]
    fn settled_list_requires_a_healthy_device_and_matching_targets() {
        let a = [ThumbItem::new(1, rect(0.0, 0.0, 100.0, 60.0))];
        let b = [ThumbItem::new(2, rect(0.0, 0.0, 100.0, 60.0))];
        assert!(settled(true, &a, &a));
        assert!(!settled(false, &a, &a), "a lost device must rebuild even for the same list");
        assert!(!settled(true, &a, &b));
        assert!(!settled(true, &[], &a));
    }
}
