//! Alt+Tab: 3D Carousel or Grid live window switcher, numbered (`1–9`), filtered by typing.
use crate::state::*;
use crate::ui::*;
use smooth_compose::ThumbItem;
use smooth_core::config::SwitcherStyle;
use smooth_core::i18n::tr;
use smooth_core::{rect, tokens, Rect};

const PAD: f32 = tokens::SPACE_4;
const HEAD: f32 = 32.0;
const FILTER_H: f32 = 40.0;
const PILL_H: f32 = 36.0;
const PILL_GAP: f32 = 16.0;
const DOTS_GAP: f32 = 10.0;
const DOTS_H: f32 = 10.0;
const VDESK_H: f32 = 54.0;
const FOOTER_H: f32 = PILL_GAP + PILL_H + DOTS_GAP + DOTS_H;
const MAX_DOTS: usize = 15;

/// Columns and tile size for `n` windows on this screen (Grid mode).
fn grid(n: usize, ctx: Ctx) -> (usize, f32, f32) {
    let n = n.max(1);
    let room = (ctx.w * 0.86 - 2.0 * PAD, ctx.h * 0.74 - 2.0 * PAD);
    let tile = |cols: usize| (room.0 / cols as f32).min(330.0).min((room.1 / n.div_ceil(cols) as f32 - HEAD) * 1.6);
    // As big as possible while everything fits. Several ways to do that: rather wide than tall, and full rows.
    let most = (1..=n.min(9)).map(tile).fold(0.0, f32::max);
    let shape = |cols: usize| {
        let rows = n.div_ceil(cols);
        let wide = cols as f32 * most / (rows as f32 * (most / 1.6 + HEAD));
        (wide / 2.2).ln().abs() + 0.3 * (cols * rows - n) as f32
    };
    let cols = (1..=n.min(9)).filter(|c| tile(*c) > most - 0.5).min_by(|a, b| shape(*a).total_cmp(&shape(*b))).unwrap_or(1);
    (cols, most, most / 1.6 + HEAD)
}

/// Column and row of the `i`th of `n` windows. A last row that is not full stands in the middle.
fn cell(i: usize, n: usize, cols: usize) -> (f32, f32) {
    let row = i / cols;
    let free = cols - (n - row * cols).min(cols);
    ((i % cols) as f32 + free as f32 / 2.0, row as f32)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CarouselCard {
    /// Index in `st.switch`.
    index: usize,
    /// Relative slot offset from selected: `-2..=2`.
    rel: i32,
    scale: f32,
    opacity: f32,
    /// Card outer rectangle inside the switcher surface.
    rect: Rect,
}

#[derive(Clone, Debug, PartialEq)]
struct CarouselLayout {
    w: f32,
    h: f32,
    /// Ordered back-to-front (`-2, +2, -1, +1, 0`) so Z-order is strictly frontmost at center.
    cards: Vec<CarouselCard>,
    pill_y: f32,
    dots_y: f32,
}

/// Relative slots shown in back-to-front Z-order without duplicating any window when `n < 5`.
fn carousel_slots(n: usize) -> &'static [i32] {
    match n {
        0 => &[],
        1 => &[0],
        2 => &[1, 0],
        3 => &[-1, 1, 0],
        4 => &[2, -1, 1, 0],
        _ => &[-2, 2, -1, 1, 0],
    }
}

fn carousel_scale(rel: i32) -> f32 {
    match rel.abs() {
        0 => 1.0,
        1 => 0.78,
        _ => 0.60,
    }
}

fn carousel_opacity(rel: i32) -> f32 {
    match rel.abs() {
        0 => 1.0,
        1 => 0.72,
        _ => 0.50,
    }
}

fn carousel_layout(n: usize, selected: usize, ctx: Ctx, has_filter: bool) -> CarouselLayout {
    let filter_h = if has_filter { FILTER_H } else { 0.0 };
    if n == 0 {
        let w = 380.0f32.min(ctx.w - 24.0).max(240.0);
        let h = 140.0 + filter_h;
        return CarouselLayout { w, h, cards: vec![], pill_y: h - FOOTER_H + PILL_GAP, dots_y: h - DOTS_H - PAD };
    }
    let slots = carousel_slots(n);
    let max_w = (ctx.w * 0.88 - 2.0 * PAD).max(220.0);
    let max_h = (ctx.h * 0.72 - 2.0 * PAD - filter_h - FOOTER_H).max(120.0);

    // Target 16:10 center card scaled gracefully to viewport width and height (1080p, 1440p, portrait).
    let mut cw = (ctx.w * 0.34).clamp(220.0, 520.0);
    let mut ch = cw / 1.6;
    if ch > max_h {
        ch = max_h;
        cw = ch * 1.6;
    }

    let offset_factor = |rel: i32| -> f32 {
        let s = rel.signum() as f32;
        match rel.abs() {
            0 => 0.0,
            1 => s * 0.44,
            _ => s * 0.74,
        }
    };

    let span_of = |w: f32| -> (f32, f32) {
        let mut lo = 0.0f32;
        let mut hi = 0.0f32;
        for &rel in slots {
            let half = w * carousel_scale(rel) * 0.5;
            let cx = w * offset_factor(rel);
            lo = lo.min(cx - half);
            hi = hi.max(cx + half);
        }
        (lo, hi)
    };

    let (mut lo, mut hi) = span_of(cw);
    let span = (hi - lo).max(cw);
    if span > max_w {
        let shrink = max_w / span;
        cw *= shrink;
        ch *= shrink;
        (lo, hi) = span_of(cw);
    }

    let stack_w = (hi - lo).max(cw);
    let w = (stack_w + 2.0 * PAD).max(320.0).min(ctx.w - 24.0).round();
    let h = (2.0 * PAD + filter_h + ch + FOOTER_H).min(ctx.h - 24.0).round();
    // Center the stack horizontally inside the container, keeping the center card balanced.
    let origin_x = (w - stack_w) * 0.5 - lo;
    let stack_cy = PAD + filter_h + ch * 0.5;
    let selected = selected.min(n - 1);

    let cards = slots
        .iter()
        .map(|&rel| {
            let scale = carousel_scale(rel);
            let card_w = (cw * scale).round();
            let card_h = (ch * scale).round();
            let cx = origin_x + cw * offset_factor(rel);
            let r = rect((cx - card_w * 0.5).round(), (stack_cy - card_h * 0.5).round(), card_w, card_h);
            let index = (selected as isize + rel as isize).rem_euclid(n as isize) as usize;
            CarouselCard { index, rel, scale, opacity: carousel_opacity(rel), rect: r }
        })
        .collect();

    let pill_y = (PAD + filter_h + ch + PILL_GAP).round();
    let dots_y = (pill_y + PILL_H + DOTS_GAP).round();
    CarouselLayout { w, h, cards, pill_y, dots_y }
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let n = st.switch.len();
    let has_filter = !st.draft(Field::Filter).is_empty();
    if !st.task_view && st.cfg.general.switcher_style == SwitcherStyle::Carousel {
        let l = carousel_layout(n, st.selected, ctx, has_filter);
        return (l.w, l.h);
    }
    let filter = if has_filter { FILTER_H } else { 0.0 };
    let vdesk = if st.task_view { VDESK_H } else { 0.0 };
    if n == 0 {
        return (420.0, 130.0 + filter + vdesk);
    }
    let (cols, w, h) = grid(n, ctx);
    let min_w = if st.task_view { 480.0 } else { 260.0 };
    ((cols as f32 * w + 2.0 * PAD).max(min_w), n.div_ceil(cols) as f32 * h + 2.0 * PAD + filter + vdesk)
}

pub fn draw(ui: &mut Ui) {
    if !ui.st.task_view && ui.st.cfg.general.switcher_style == SwitcherStyle::Carousel {
        draw_carousel(ui);
    } else {
        draw_grid(ui);
    }
}

fn draw_filter(ui: &mut Ui, a: &mut Rect) {
    if !ui.st.draft(Field::Filter).is_empty() {
        let mut f = a.cut_top(34.0);
        a.cut_top(6.0);
        ui.p.icon(g::SEARCH, f.cut_left(28.0), 14.0, ui.c.dim);
        ui.edit(f, Field::Filter, "", 14.0);
    }
}

fn draw_carousel(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let has_filter = !st.draft(Field::Filter).is_empty();
    let mut a = ui.p.area().inset(PAD, PAD);
    draw_filter(ui, &mut a);
    if st.switch.is_empty() {
        return ui.empty(a, g::WINDOW, tr("No windows"), if has_filter { tr("Nothing matches") } else { "" });
    }
    let layout = carousel_layout(st.switch.len(), st.selected, ui.ctx, has_filter);
    for card in &layout.cards {
        let Some(&hwnd) = st.switch.get(card.index) else { continue };
        let Some(win) = st.wins.iter().find(|x| x.hwnd == hwnd) else { continue };
        let id = st.owner.get(&hwnd).cloned().unwrap_or_default();
        let on = card.rel == 0;
        let rad = (tokens::RADIUS_MD * card.scale).max(tokens::RADIUS_XS);
        let frame_bg = if c.dark { c.solid.alpha(0.92) } else { c.card };
        ui.p.fill(card.rect, rad, frame_bg);
        let shot = card.rect.inset(4.0 * card.scale, 4.0 * card.scale);
        let inner_rad = (rad - 3.0).max(6.0);
        ui.p.fill(shot, inner_rad, c.card);
        if win.minimized {
            let icon_s = (48.0 * card.scale).round();
            ui.picture(&IconRef::App(id), shot.center(icon_s, icon_s));
        }
        ui.out.thumbs.push(ThumbItem::with_opacity(hwnd, shot, card.opacity));
        if on {
            ui.out.ring = Some((card.rect, rad));
        } else {
            ui.p.stroke(card.rect, rad, 1.0, c.line);
        }
        let s = ui.spot(card.rect, &win.title, rad, Act::Window(hwnd));
        s.role = Role::Radio(on);
        s.glow = None;
    }

    // Floating app-title pill below the center card.
    let sel_idx = st.selected.min(st.switch.len() - 1);
    if let Some(&hwnd) = st.switch.get(sel_idx) {
        if let Some(win) = st.wins.iter().find(|x| x.hwnd == hwnd) {
            let id = st.owner.get(&hwnd).cloned().unwrap_or_default();
            let app_label = st.app_name(&id);
            let title = if win.title.is_empty() { app_label } else { win.title.clone() };
            let text_w = ui.p.measure(&title, 13.0, 600);
            let max_pill_w = (layout.w - 2.0 * PAD).max(160.0);
            let pill_w = (text_w + 52.0).clamp(96.0, max_pill_w.min(360.0)).round();
            let pill_r = rect(((layout.w - pill_w) * 0.5).round(), layout.pill_y, pill_w, PILL_H);
            ui.p.fill(pill_r, PILL_H * 0.5, c.well);
            ui.p.stroke(pill_r, PILL_H * 0.5, 1.0, c.line);
            let mut inner = pill_r.inset(12.0, 0.0);
            ui.picture(&IconRef::App(id), inner.cut_left(20.0).center(18.0, 18.0));
            inner.cut_left(8.0);
            ui.text(&title, inner, 13.0, 600, c.text);
        }
    }

    // Pagination dots row (active dot is an elongated capsule).
    let n = st.switch.len();
    let count = n.min(MAX_DOTS);
    let start = if n <= MAX_DOTS { 0 } else { sel_idx.saturating_sub(MAX_DOTS / 2).min(n - MAX_DOTS) };
    let active_dot = sel_idx.saturating_sub(start).min(count.saturating_sub(1));
    let (dot_s, active_w, gap) = (6.0f32, 18.0f32, 6.0f32);
    let total_w = (count.saturating_sub(1) as f32) * (dot_s + gap) + active_w;
    let mut dx = ((layout.w - total_w) * 0.5).round();
    let dy = layout.dots_y + (DOTS_H - dot_s) * 0.5;
    for i in 0..count {
        let active = i == active_dot;
        let dw = if active { active_w } else { dot_s };
        let col = if active { c.text } else { c.faint };
        ui.p.fill(rect(dx, dy, dw, dot_s), dot_s * 0.5, col);
        dx += dw + gap;
    }
}

fn draw_grid(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    draw_filter(ui, &mut a);
    let vdesk_bar = st.task_view.then(|| a.cut_bottom(VDESK_H));
    if st.switch.is_empty() {
        ui.empty(a, g::WINDOW, tr("No windows"), if st.draft(Field::Filter).is_empty() { "" } else { tr("Nothing matches") });
    } else {
        let (cols, w, h) = grid(st.switch.len(), ui.ctx);
        let left = a.cx() - cols as f32 * w / 2.0;
        for (i, hwnd) in st.switch.iter().enumerate() {
            let Some(win) = st.wins.iter().find(|x| x.hwnd == *hwnd) else { continue };
            let id = st.owner.get(hwnd).cloned().unwrap_or_default();
            let (x, y) = cell(i, st.switch.len(), cols);
            let r = rect(left + x * w, a.y + y * h, w, h).inset(4.0, 4.0);
            let on = i == st.selected;
            if on {
                ui.out.ring = Some((r, 16.0));
            }
            let s = ui.spot(r, &win.title, 16.0, Act::Window(*hwnd));
            s.role = Role::Radio(on);
            s.glow = None;
            let mut t = rect(r.x + 10.0, r.y + 5.0, r.w - 14.0, 22.0);
            ui.picture(&IconRef::App(id.clone()), t.cut_left(18.0).center(17.0, 17.0));
            t.cut_left(7.0);
            if i < 9 {
                ui.center(&(i + 1).to_string(), t.cut_right(18.0), 11.0, 600, c.faint);
            }
            ui.text(&win.title, t, 12.0, if on { 600 } else { 400 }, if on { c.text } else { c.dim });
            let shot = rect(r.x + 7.0, r.y + 30.0, r.w - 14.0, r.h - 37.0);
            ui.p.fill(shot, 11.0, c.card);
            if win.minimized {
                // The window manager keeps the last picture of it, which covers this. One that was never open has none.
                ui.picture(&IconRef::App(id), shot.center(48.0, 48.0));
            }
            ui.out.thumbs.push(ThumbItem::new(*hwnd, shot));
        }
    }
    if let Some(mut bar) = vdesk_bar {
        let sep = bar.cut_top(10.0);
        ui.p.fill(rect(sep.x, sep.cy(), sep.w, 1.0), 0.0, c.line);
        let mut x = bar.x;
        let pill_h = 34.0;
        let pill_y = bar.y + (bar.h - pill_h) * 0.5;
        let can_close = st.vdesks.len() > 1;
        for i in 0..st.vdesks.len() {
            let active = i == st.vdesk_active;
            let label = format!("{} {}", tr("Desktop"), i + 1);
            let pw = (ui.p.measure(&label, 12.0, 600) + if can_close { 46.0 } else { 26.0 }).clamp(96.0, 150.0);
            let r = rect(x, pill_y, pw, pill_h);
            ui.p.fill(r, tokens::RADIUS_SM, if active { c.accent.alpha(0.24) } else { c.card });
            ui.p.stroke(r, tokens::RADIUS_SM, 1.0, if active { c.accent } else { c.line });
            let mut inner = r.inset(10.0, 0.0);
            if can_close {
                let close_r = inner.cut_right(18.0).center(18.0, 18.0);
                ui.spot(close_r, tr("Close"), 4.0, Act::VDeskClose(i));
                ui.p.icon(g::CLOSE, close_r, 10.0, c.dim);
            }
            ui.spot(rect(r.x, r.y, if can_close { r.w - 24.0 } else { r.w }, r.h), &label, tokens::RADIUS_SM, Act::VDeskSwitch(i));
            ui.text(&label, inner, 12.0, if active { 600 } else { 500 }, if active { c.text } else { c.dim });
            x += pw + 8.0;
        }
        if st.vdesks.len() < 8 {
            let add_label = tr("New desktop");
            let aw = (ui.p.measure(add_label, 12.0, 600) + 42.0).clamp(112.0, 170.0);
            let r = rect(x, pill_y, aw, pill_h);
            ui.p.fill(r, tokens::RADIUS_SM, c.card);
            ui.p.stroke(r, tokens::RADIUS_SM, 1.0, c.line);
            ui.spot(r, add_label, tokens::RADIUS_SM, Act::VDeskNew);
            let mut inner = r.inset(10.0, 0.0);
            ui.p.icon(g::ADD, inner.cut_left(16.0), 12.0, c.text);
            inner.cut_left(6.0);
            ui.text(add_label, inner, 12.0, 600, c.text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn minimized_windows_have_a_picture_too() {
        use windows::Win32::System::WinRT::*;
        // The compositor wants one on its thread.
        let queue = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(queue) }.unwrap();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.cfg.general.switcher_style = SwitcherStyle::Grid;
        for (hwnd, minimized) in [(1, false), (2, true)] {
            st.wins.push(smooth_platform::wins::Win { hwnd, title: "Files".into(), aumid: String::new(), exe: String::new(), pid: 1, minimized, monitor: 0 });
            st.switch.push(hwnd);
        }
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 };
        let (w, h) = size(&st, ctx);
        let mut shown = vec![];
        let gfx = smooth_compose::Gfx::new().unwrap();
        gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
            p.inner(rect(0.0, 0.0, w, h), |p| {
                let mut ui = Ui::new(p, &st, ctx);
                draw(&mut ui);
                shown = ui.out.thumbs.iter().map(|t| t.source).collect();
            })
        })
        .unwrap();
        assert_eq!(shown, [1, 2]);
    }

    #[test]
    fn any_number_of_windows_fits_the_screen() {
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (1080.0, 1920.0), (2560.0, 1440.0)] {
            let ctx = Ctx { apps: 0, monitor: 0, w, h };
            for n in 1..60 {
                let (cols, tw, th) = grid(n, ctx);
                assert!(cols as f32 * tw + 2.0 * PAD <= w && n.div_ceil(cols) as f32 * th + 2.0 * PAD <= h * 0.8, "{n} on {w}x{h}");
                assert!(tw > 40.0, "{n} on {w}x{h}: {tw}");
            }
        }
    }

    #[test]
    fn carousel_fits_every_resolution_and_window_count() {
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1080.0, 1920.0)] {
            let ctx = Ctx { apps: 0, monitor: 0, w, h };
            for n in 1..=60 {
                for has_filter in [false, true] {
                    let sel = n / 2;
                    let l = carousel_layout(n, sel, ctx, has_filter);
                    assert!(l.w <= w && l.h <= h, "carousel {n} on {w}x{h} filter={has_filter}: {}x{}", l.w, l.h);
                    assert_eq!(l.cards.len(), n.min(5));
                    // Center card is strictly last (frontmost Z-order) and full scale.
                    let top = l.cards.last().unwrap();
                    assert_eq!((top.rel, top.index, top.scale), (0, sel, 1.0));
                    // No duplicate window indices in the visible stack.
                    let mut seen = std::collections::HashSet::new();
                    for c in &l.cards {
                        assert!(seen.insert(c.index), "duplicate window {} for n={n}", c.index);
                        assert!(c.rect.x >= 0.0 && c.rect.right() <= l.w + 1.0, "x bounds {c:?} in {}", l.w);
                        assert!(c.rect.y >= 0.0 && c.rect.bottom() <= l.pill_y, "y bounds {c:?} vs pill_y {}", l.pill_y);
                        assert!(c.rect.w > 40.0 && c.rect.h > 25.0, "too small {c:?}");
                    }
                    assert!(l.dots_y + DOTS_H <= l.h + 1.0);
                }
            }
        }
    }

    #[test]
    fn a_short_last_row_stands_in_the_middle() {
        let cells = |n, cols| (0..n).map(|i| cell(i, n, cols)).collect::<Vec<_>>();
        assert_eq!(cells(5, 3), [(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (0.5, 1.0), (1.5, 1.0)]);
        assert_eq!(cells(4, 2), [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]);
        assert_eq!(cells(1, 1), [(0.0, 0.0)]);
    }

    #[test]
    fn wide_rather_than_tall() {
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let cols = |n| grid(n, ctx).0;
        assert_eq!((cols(1), cols(2), cols(3), cols(4)), (1, 2, 3, 2));
        assert_eq!((cols(5), cols(6), cols(7), cols(8), cols(9)), (3, 3, 4, 4, 3));
    }
}
