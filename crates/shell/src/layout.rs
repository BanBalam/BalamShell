//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::bar;
use smooth_compose::painter::Shared;
use smooth_core::config::{BarLayout, Edge, Island};
use smooth_core::layout::{fit_apps, grow, row, Item, Placed};
use smooth_core::{rect, tokens, Rect};
use std::cmp::Ordering;

pub const GAP: f32 = tokens::ISLAND_GAP;
pub const MARGIN: f32 = tokens::EDGE_MARGIN;
/// The strip kept free for the bar.
pub const STRIP: f32 = bar::PILL_H + MARGIN * 2.0 - 4.0;

/// Which screen edge an island belongs to: in `Hybrid` mode each island respects any custom
/// drag placement in `bar.places`, defaulting to top for the Dynamic Island (unless combined with
/// the bottom taskbar via `bar.pill_in_bar`) and bottom for the rest.
pub fn island_edge(st: &State, i: Island) -> Edge {
    match st.cfg.bar.layout {
        BarLayout::Hybrid => {
            if i == Island::Pill && st.cfg.bar.pill_in_bar {
                Edge::Bottom
            } else {
                st.cfg.bar.places.get(&i).map(|p| p.edge).unwrap_or(if i == Island::Pill { Edge::Top } else { Edge::Bottom })
            }
        }
        BarLayout::Classic => st.cfg.bar.edge,
    }
}

/// True when the Dynamic Island is configured as a top-edge screen notch.
pub fn notch_active(st: &State) -> bool {
    st.cfg.bar.notch && !st.cfg.bar.pill_in_bar && island_edge(st, Island::Pill) == Edge::Top
}

/// True when any island on screen is placed along the top edge.
pub fn has_top_island(st: &State) -> bool {
    match st.cfg.bar.layout {
        BarLayout::Classic => st.cfg.bar.edge == Edge::Top,
        BarLayout::Hybrid => st.cfg.bar.order.iter().any(|i| island_edge(st, *i) == Edge::Top),
    }
}

/// Which edge a point `from` is closer to when placing popovers/menus.
pub fn edge_for(st: &State, ctx: Ctx, from: Rect) -> Edge {
    match st.cfg.bar.layout {
        BarLayout::Hybrid => {
            if from.cy() < ctx.h * 0.5 {
                Edge::Top
            } else {
                Edge::Bottom
            }
        }
        BarLayout::Classic => st.cfg.bar.edge,
    }
}

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    if st.cfg.bar.layout == BarLayout::Hybrid {
        return islands_hybrid(st, sh, ctx, grown);
    }
    islands_classic(st, sh, ctx, grown)
}

fn placed_rect(ctx: Ctx, edge: Edge, x_ratio: f32, w: f32, h: f32) -> Rect {
    let w = w.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = h.min((ctx.h - 2.0 * MARGIN).max(1.0));
    let x = (x_ratio * ctx.w - w / 2.0).round().clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = if edge == Edge::Top { MARGIN + 2.0 } else { (ctx.h - MARGIN - h).max(MARGIN) };
    rect(x, y, w, h)
}

fn islands_hybrid(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    let mut out = Vec::new();
    let places = &st.cfg.bar.places;
    let combined = st.cfg.bar.pill_in_bar;

    // 1. Dynamic Island / Top Notch (Pill): top center by default, or combined into the bottom taskbar.
    let (pill_w, pill_h) = match grown {
        Some((Island::Pill, s)) => s,
        _ => bar::size(st, sh, *ctx, Island::Pill),
    };
    if !combined {
        let mut pill_r = match places.get(&Island::Pill) {
            Some(p) => placed_rect(*ctx, p.edge, p.x, pill_w, pill_h),
            None => placed_rect(*ctx, Edge::Top, 0.5, pill_w, pill_h),
        };
        if notch_active(st) {
            pill_r.y = 0.0;
        }
        out.push((Island::Pill, pill_r));
    }

    // 2. System Tray (Status) + optional ShowDesktop corner button.
    let order = &st.cfg.bar.order;
    let has_desktop = order.contains(&Island::ShowDesktop);
    let desktop_w = if has_desktop { bar::size(st, sh, *ctx, Island::ShowDesktop).0 } else { 0.0 };
    let (status_w, status_h) = match grown {
        Some((Island::Status, s)) => s,
        _ => bar::size(st, sh, *ctx, Island::Status),
    };
    let right_edge = if has_desktop && !places.contains_key(&Island::ShowDesktop) { ctx.w - MARGIN - desktop_w - GAP } else { ctx.w - MARGIN };
    let status_r = match places.get(&Island::Status) {
        Some(p) => placed_rect(*ctx, p.edge, p.x, status_w, status_h),
        None => {
            let status_x = (right_edge - status_w).floor().max(MARGIN);
            let status_y = (ctx.h - MARGIN - status_h).max(MARGIN);
            rect(status_x, status_y, status_w, status_h)
        }
    };
    out.push((Island::Status, status_r));
    if has_desktop {
        let desk_r = match places.get(&Island::ShowDesktop) {
            Some(p) => placed_rect(*ctx, p.edge, p.x, desktop_w, bar::H),
            None => rect((ctx.w - MARGIN - desktop_w).floor(), ctx.h - MARGIN - bar::H, desktop_w, bar::H),
        };
        out.push((Island::ShowDesktop, desk_r));
    }

    // 3. Apps dock + optional widgets (+ Dynamic Island when combined with the taskbar).
    let mut widgets: Vec<Item<Island>> = order
        .iter()
        .copied()
        .filter(|i| !matches!(i, Island::Pill | Island::Status | Island::ShowDesktop | Island::Apps | Island::Downloads | Island::Call))
        .map(|i| Item { kind: i, w: bar::size(st, sh, *ctx, i).0 })
        .filter(|i| i.kind != Island::Tray || i.w > 0.0)
        .collect();
    // Reactive BarBubble islands appear strictly when active (100% hidden when idle).
    if st.cfg.bar.downloads_island == smooth_core::config::ReactivePlacement::BarBubble && !st.downloads.is_empty() {
        widgets.push(Item { kind: Island::Downloads, w: bar::size(st, sh, *ctx, Island::Downloads).0 });
    }
    if st.cfg.bar.call_island == smooth_core::config::ReactivePlacement::BarBubble && st.sound.call.is_some() {
        widgets.push(Item { kind: Island::Call, w: bar::size(st, sh, *ctx, Island::Call).0 });
    }

    let n = st.tasks_on(ctx.monitor).len();
    let status_blocks_dock = !places.contains_key(&Island::Status) && !places.contains_key(&Island::Apps);
    let max_right = if status_blocks_dock { (status_r.x - GAP).max(MARGIN + 10.0 + bar::SLOT) } else { ctx.w - MARGIN };
    let pill_reserve = if combined && !places.contains_key(&Island::Apps) { pill_w + GAP } else { 0.0 };
    loop {
        let widgets_w: f32 = widgets.iter().filter(|i| !places.contains_key(&i.kind)).map(|i| i.w + GAP).sum();
        let room = (max_right - MARGIN - widgets_w - pill_reserve).max(0.0);
        let least = 10.0 + bar::SLOT;
        ctx.apps = fit_apps(n, bar::SLOT, least, room);
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        if widgets.pop().is_none() {
            break;
        }
    }
    let apps_w = bar::size(st, sh, *ctx, Island::Apps).0;
    let apps_h = bar::DOCK_H;
    let apps_r = match places.get(&Island::Apps) {
        Some(p) => placed_rect(*ctx, p.edge, p.x, apps_w, apps_h),
        None if combined => {
            let widgets_w: f32 = widgets.iter().filter(|i| !places.contains_key(&i.kind)).map(|i| i.w + GAP).sum();
            let total_w = pill_w + GAP + apps_w;
            let ideal_left = ((ctx.w - total_w) / 2.0).round();
            let group_x = ideal_left.min(max_right - total_w).max(MARGIN + widgets_w);
            let pill_y = (ctx.h - MARGIN - pill_h).max(MARGIN);
            let pill_x = group_x.clamp(MARGIN, (ctx.w - pill_w - MARGIN).max(MARGIN));
            out.push((Island::Pill, rect(pill_x, pill_y, pill_w, pill_h)));
            rect((pill_x + pill_w + GAP).min((ctx.w - apps_w - MARGIN).max(MARGIN)), ctx.h - MARGIN - apps_h, apps_w, apps_h)
        }
        None => {
            let ideal_x = ((ctx.w - apps_w) / 2.0).round();
            let widgets_w: f32 = widgets.iter().filter(|i| !places.contains_key(&i.kind)).map(|i| i.w + GAP).sum();
            let apps_x = ideal_x.min(max_right - apps_w).max(MARGIN + widgets_w);
            rect(apps_x, ctx.h - MARGIN - apps_h, apps_w, apps_h)
        }
    };
    if combined && places.contains_key(&Island::Apps) {
        let pill_x = (apps_r.x - GAP - pill_w).max(MARGIN);
        out.push((Island::Pill, rect(pill_x, (ctx.h - MARGIN - pill_h).max(MARGIN), pill_w, pill_h)));
    }
    out.push((Island::Apps, apps_r));

    // Place optional widgets either at their custom dragged position or along bottom-left.
    let left_limit = if combined { out.iter().find(|(i, _)| *i == Island::Pill).map_or(apps_r.x, |(_, r)| r.x.min(apps_r.x)) } else { apps_r.x };
    let mut wx = MARGIN;
    for w in widgets {
        let h = match grown {
            Some((i, s)) if i == w.kind => s.1,
            _ => bar::H,
        };
        let rw = match grown {
            Some((i, s)) if i == w.kind => s.0,
            _ => w.w,
        };
        if let Some(p) = places.get(&w.kind) {
            out.push((w.kind, placed_rect(*ctx, p.edge, p.x, rw, h)));
        } else if !places.contains_key(&Island::Apps) && wx + rw + GAP <= left_limit || places.contains_key(&Island::Apps) && wx + rw <= ctx.w - MARGIN {
            out.push((w.kind, rect(wx, ctx.h - MARGIN - h, rw, h)));
            wx += rw + GAP;
        }
    }
    out
}

fn islands_classic(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    let order = &st.cfg.bar.order;
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    let mut items: Vec<_> =
        order.iter().filter(|i| !matches!(i, Island::Downloads | Island::Call)).map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { bar::size(st, sh, *ctx, *i).0 } }).collect();
    if st.cfg.bar.downloads_island == smooth_core::config::ReactivePlacement::BarBubble && !st.downloads.is_empty() {
        let pos = items.iter().position(|i| i.kind == Island::Status).unwrap_or(items.len());
        items.insert(pos, Item { kind: Island::Downloads, w: bar::size(st, sh, *ctx, Island::Downloads).0 });
    }
    if st.cfg.bar.call_island == smooth_core::config::ReactivePlacement::BarBubble && st.sound.call.is_some() {
        let pos = items.iter().position(|i| i.kind == Island::Status).unwrap_or(items.len());
        items.insert(pos, Item { kind: Island::Call, w: bar::size(st, sh, *ctx, Island::Call).0 });
    }
    // Keep the user's position in the order even when all favourite apps are closed.
    items.retain(|i| i.kind != Island::Tray || i.w > 0.0);
    // The apps take what the others leave.
    let n = st.tasks_on(ctx.monitor).len();
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + GAP).sum();
        let (least, room) = (10.0 + bar::SLOT, ctx.w - MARGIN * 2.0 - others);
        ctx.apps = fit_apps(n, bar::SLOT, least, room);
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first.
        let far = |i: &Item<Island>| order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
        let Some(out) = items.iter().filter(|i| !i.kind.fixed()).max_by_key(|i| far(i)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = bar::size(st, sh, *ctx, Island::Apps).0;
    }
    // At the end of the row, the button for the desktop goes to the corner, where Windows has its own. The rest stays in the middle.
    let corner = items.pop_if(|i| i.kind == Island::ShowDesktop).map(|i| Placed { kind: i.kind, x: (ctx.w - MARGIN - i.w).floor(), w: i.w });
    let mut placed = row(&items, ctx.w, GAP);
    let corner = corner.filter(|c| {
        let room = placed.last().is_none_or(|p| p.x + p.w + GAP <= c.x);
        if !room {
            items.push(Item { kind: c.kind, w: c.w });
            placed = row(&items, ctx.w, GAP);
        }
        room
    });
    if let Some((i, s)) = grown {
        // A panel stays over its island, and one from the side opens away from the pill.
        let at = order.iter().position(|o| *o == i).unwrap_or(mid);
        let hold = match at.cmp(&mid) {
            Ordering::Less => 1.0,
            Ordering::Equal => 0.5,
            Ordering::Greater => 0.0,
        };
        placed = grow(&placed, i, s.0, hold, ctx.w, GAP, MARGIN);
    }
    // Like everything next to a panel, it leaves when there is no room for both.
    placed.extend(corner.filter(|c| placed.last().is_none_or(|p| p.x + p.w + GAP <= c.x)));
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    let line = if bottom { ctx.h - MARGIN - bar::PILL_H / 2.0 } else { MARGIN + bar::PILL_H / 2.0 };
    let place = |p: Placed<Island>| {
        let rest = if p.kind == Island::Pill { bar::PILL_H } else { bar::H };
        let h = match grown {
            Some((i, s)) if i == p.kind => s.1,
            _ if p.kind == Island::Pill => bar::pill_height(st),
            _ => bar::H,
        };
        // Panels grow away from the edge.
        let y = if p.kind == Island::Pill && notch_active(st) {
            0.0
        } else if bottom {
            line + rest / 2.0 - h
        } else {
            line - rest / 2.0
        };
        (p.kind, rect(p.x, y, p.w, h))
    };
    placed.into_iter().map(place).collect()
}

/// Keep the whole row clear, even when a notification makes the pill taller.
pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let gap = if st.cfg.bar.magnify { 16.0 } else { 10.0 };
    let inset = MARGIN + bar::pill_height(st).max(bar::DOCK_H) + gap;
    let w = size.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = size.1.min((ctx.h - inset - MARGIN).max(1.0));
    let x = (from.cx() - w / 2.0).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = if edge_for(st, ctx, from) == Edge::Bottom { ctx.h - inset - h } else { inset };
    rect(x, y, w, h)
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let bottom = ctx.h - MARGIN - bar::DOCK_H.max(bar::PILL_H);
    let y = if edge_for(st, ctx, from) == Edge::Bottom { from.y.min(bottom + 3.0) - gap - s.1 } else { from.bottom().max(MARGIN + bar::PILL_H - 3.0) + gap };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let near_bottom = y > ctx.h - STRIP && (st.cfg.bar.layout == BarLayout::Hybrid || st.cfg.bar.edge == Edge::Bottom);
    let near_top = y < STRIP && (st.cfg.bar.layout == BarLayout::Hybrid || st.cfg.bar.edge == Edge::Top);
    if near_bottom {
        return above(st, ctx, rect(x, ctx.h - STRIP, 0.0, 0.0), s, 4.0);
    }
    if near_top {
        return above(st, ctx, rect(x, STRIP, 0.0, 0.0), s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut cfg = smooth_core::config::Config::default();
        cfg.bar.layout = BarLayout::Classic;
        (Ctx { apps: 0, monitor: 0, w, h }, State::new(cfg, look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }
    #[test]
    fn tray_only_takes_space_for_visible_pins() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let original = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        let mut icon = smooth_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        let shown = islands(&st, &sh, &mut ctx, None);
        assert!(shown.iter().any(|(i, r)| *i == Island::Tray && r.w > 0.0));
        st.tray[0].hidden = true;
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        st.tray[0].hidden = false;
        assert_eq!(islands(&st, &sh, &mut ctx, None), shown);
        for i in 2..=30 {
            let mut other = st.tray[0].clone();
            other.pin_key = format!("app:chat:{i}");
            st.cfg.bar.toggle_tray_pin(&other.pin_key);
            st.tray.push(other);
        }
        let width = bar::size(&st, &sh, ctx, Island::Tray).0;
        assert!(width > 42.0 && width <= ctx.w * 0.2);
    }

    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                let (mut ctx, st) = screen(w, h);
                let v = islands(&st, &sh, &mut ctx, grown);
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn popovers_clear_the_bar_on_both_edges() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (800.0, 600.0), (540.0, 960.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for edge in [Edge::Bottom, Edge::Top] {
                st.cfg.bar.edge = edge;
                let row = islands(&st, &sh, &mut ctx, None);
                for (_, from) in &row {
                    for size in [(640.0, 740.0), (800.0, 478.0), (384.0, 500.0)] {
                        let r = popover(&st, ctx, *from, size);
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h}");
                        for (_, island) in &row {
                            match edge {
                                Edge::Bottom => assert!(r.bottom() + 10.0 <= island.y),
                                Edge::Top => assert!(r.y >= island.bottom() + 10.0),
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn start_and_search_share_an_anchor() {
        let (ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.magnify = false;
        let button = rect(902.0, 1033.0, 36.0, 32.0);
        for size in [(640.0, 615.0), (800.0, 478.0)] {
            let r = popover(&st, ctx, button, size);
            assert_eq!((r.w, r.h), size);
            assert_eq!(r.cx(), button.cx());
            assert_eq!(r.bottom(), ctx.h - MARGIN - bar::PILL_H.max(bar::DOCK_H) - 10.0);
        }
    }
    #[test]
    fn hybrid_layout_places_pill_top_dock_bottom_center_and_tray_bottom_right() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.layout = BarLayout::Hybrid;
        let v = islands(&st, &sh, &mut ctx, None);
        let pill = v.iter().find(|(i, _)| *i == Island::Pill).unwrap().1;
        let apps = v.iter().find(|(i, _)| *i == Island::Apps).unwrap().1;
        let status = v.iter().find(|(i, _)| *i == Island::Status).unwrap().1;
        assert_eq!(pill.y, 0.0, "notch flush at top edge: {pill:?}");
        assert!((pill.cx() - 960.0).abs() <= 2.0, "pill centered: {pill:?}");
        assert!(apps.bottom() > 1050.0, "apps at bottom: {apps:?}");
        assert!((apps.cx() - 960.0).abs() <= 2.0, "apps centered: {apps:?}");
        assert!(status.right() >= 1920.0 - MARGIN - 2.0 && status.bottom() > 1050.0, "status bottom-right: {status:?}");
        assert!(apps.right() < status.x, "dock clears status tray");
        let grown = islands(&st, &sh, &mut ctx, Some((Island::Pill, (548.0, 248.0))));
        let notch_open = grown.iter().find(|(i, _)| *i == Island::Pill).unwrap().1;
        assert_eq!(notch_open.y, 0.0, "expanded notch stays flush at top: {notch_open:?}");
        st.cfg.bar.notch = false;
        let floating = islands(&st, &sh, &mut ctx, None).into_iter().find(|(i, _)| *i == Island::Pill).unwrap().1;
        assert!(floating.y > 0.0 && floating.y < 30.0, "classic floating pill keeps top margin: {floating:?}");
        st.cfg.bar.pill_in_bar = true;
        let combined = islands(&st, &sh, &mut ctx, None);
        let cpill = combined.iter().find(|(i, _)| *i == Island::Pill).unwrap().1;
        let capps = combined.iter().find(|(i, _)| *i == Island::Apps).unwrap().1;
        let cstatus = combined.iter().find(|(i, _)| *i == Island::Status).unwrap().1;
        assert!(cpill.bottom() > 1050.0, "combined pill sits on bottom taskbar: {cpill:?}");
        assert!((cpill.right() + GAP - capps.x).abs() <= 1.0, "combined pill aligns beside dock: {cpill:?} {capps:?}");
        assert!(capps.right() < cstatus.x, "combined group clears status tray");
        assert!(!notch_active(&st));
    }
    #[test]
    fn custom_island_places_override_hybrid_positions() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.layout = BarLayout::Hybrid;
        st.cfg.bar.places.insert(Island::Pill, smooth_core::config::IslandPlace { edge: Edge::Top, x: 0.20 });
        st.cfg.bar.places.insert(Island::Status, smooth_core::config::IslandPlace { edge: Edge::Top, x: 0.85 });
        let v = islands(&st, &sh, &mut ctx, None);
        let pill = v.iter().find(|(i, _)| *i == Island::Pill).unwrap().1;
        let status = v.iter().find(|(i, _)| *i == Island::Status).unwrap().1;
        assert!(pill.y < 30.0 && (pill.cx() - 384.0).abs() <= 2.0, "{pill:?}");
        assert!(status.y < 30.0 && (status.cx() - 1632.0).abs() <= 2.0, "{status:?}");
        assert_eq!(island_edge(&st, Island::Status), Edge::Top);
    }
    #[test]
    fn the_button_for_the_desktop_goes_to_the_corner() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1536.4, 864.0);
        let before = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.order.push(Island::ShowDesktop);
        let mut after = islands(&st, &sh, &mut ctx, None);
        let (i, r) = after.pop().unwrap();
        assert_eq!((i, r.w, r.h), (Island::ShowDesktop, bar::H, bar::H));
        assert!((ctx.w - MARGIN - 1.0..=ctx.w - MARGIN).contains(&r.right()));
        assert_eq!(after, before, "the others do not make room for it");
        // It gives way to a panel that needs its place.
        for (w, stays) in [(300.0, true), (1500.0, false)] {
            let v = islands(&st, &sh, &mut ctx, Some((Island::Pill, (w, 500.0))));
            assert_eq!(v.iter().any(|(i, _)| *i == Island::ShowDesktop), stays);
        }
        // Anywhere else, and without room to stand apart, it is one of the row.
        st.cfg.bar.order.rotate_right(1);
        let v = islands(&st, &sh, &mut ctx, None);
        assert_eq!((v[0].0, v[0].1.right() + GAP), (Island::ShowDesktop, v[1].1.x));
        st.cfg.bar.order.rotate_left(1);
        let w = before.last().unwrap().1.right() - before[0].1.x + 2.0 * MARGIN + GAP + bar::H;
        let v = islands(&st, &sh, &mut screen(w, 864.0).0, None);
        assert_eq!(v[v.len() - 2].1.right() + GAP, v[v.len() - 1].1.x);
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        // One that may stand apart from the row has a test of its own.
        st.cfg.bar.order = Island::ALL.iter().copied().filter(|i| *i != Island::ShowDesktop).collect();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Pill, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (v[0].1, v[v.len() - 1].1);
            assert!(first.x >= MARGIN && (first.x - (w - last.right())).abs() <= 1.0, "{first:?} {last:?} on {w}");
        }
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
}
