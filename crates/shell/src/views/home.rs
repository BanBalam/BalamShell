//! The pill's main panel: music, timer, things kept, the day.
use super::bar::{degrees, greeting, music_color, sky_glyph, speed, volume_glyph};
use crate::state::*;
use crate::ui::*;
use smooth_compose::Align;
use smooth_core::color::{Color, GlassFinish};
use smooth_core::date::{clock, countdown, minutes, stopwatch};
use smooth_core::i18n::{capital, long_date, tr, weekday_short};
use smooth_core::stash::StashKind;
use smooth_core::{rect, Rect};

const W: f32 = 456.0;
const NOTCH_W: f32 = 548.0;
const PAD: f32 = 18.0;
const LIST: f32 = 186.0;

fn tabs(st: &State) -> Vec<Tab> {
    let h = &st.cfg.home;
    if crate::layout::notch_active(st) {
        [(h.media, Tab::Media), (h.timer, Tab::Timer), (true, Tab::Downloads), (h.stash, Tab::Stash), (h.todo, Tab::Todo), (h.notifications, Tab::Notes), (h.calendar, Tab::Calendar)]
            .into_iter()
            .filter(|t| t.0)
            .map(|t| t.1)
            .collect()
    } else {
        [(!st.downloads.is_empty(), Tab::Downloads), (h.stash, Tab::Stash), (h.todo, Tab::Todo), (h.notifications, Tab::Notes)].into_iter().filter(|t| t.0).map(|t| t.1).collect()
    }
}
/// The tab on show; the chosen one may have been switched off.
fn tab(st: &State) -> Option<Tab> {
    let t = tabs(st);
    t.iter().copied().find(|x| *x == st.tab).or(t.first().copied())
}
fn tab_meta(t: Tab) -> (char, &'static str) {
    match t {
        Tab::Media => (g::MUSIC, tr("Music")),
        Tab::Timer => (g::TIMER, tr("Timer")),
        Tab::Downloads => (g::DOWNLOAD, tr("Downloads")),
        Tab::Stash => (g::STASH, tr("Stash")),
        Tab::Todo => (g::TODO, tr("To do")),
        Tab::Notes => (g::BELL, tr("Notifications")),
        Tab::Calendar => (g::CALENDAR, tr("Calendar")),
    }
}
fn weeks(st: &State) -> usize {
    if !st.month {
        return 1;
    }
    let first = smooth_core::date::Date::new(st.day.y, st.day.m, 1);
    let start = first.week_start(st.cfg.general.week_starts_monday);
    ((first.days() - start.days()) as usize + first.month_len() as usize).div_ceil(7)
}
fn agenda_height(st: &State) -> f32 {
    let n = st.agenda(st.day).len();
    if n == 0 {
        40.0
    } else {
        n.min(4) as f32 * 40.0
    }
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    if crate::layout::notch_active(st) {
        let w = NOTCH_W.min((ctx.w - 24.0).max(320.0));
        let collapse_h = 26.0;
        let h = match tab(st) {
            Some(Tab::Media) => 222.0 + collapse_h,
            Some(Tab::Timer) => 194.0 + collapse_h,
            Some(Tab::Downloads) => 222.0 + collapse_h,
            Some(Tab::Stash | Tab::Todo) => 266.0 + collapse_h,
            Some(Tab::Notes) => 270.0 + collapse_h,
            Some(Tab::Calendar) => {
                let cal_h = 30.0 + 20.0 + weeks(st) as f32 * 34.0 + 10.0;
                let ag_h = agenda_height(st).max(120.0) + 46.0;
                10.0 + 36.0 + 12.0 + cal_h.max(ag_h) + 16.0 + collapse_h
            }
            None => 136.0 + collapse_h,
        };
        return (w, h.min(ctx.h - 24.0));
    }
    let h = &st.cfg.home;
    let mut y = PAD + 50.0 + 12.0;
    if h.media && st.track.is_some() {
        y += 116.0 + 10.0;
    }
    if h.timer {
        y += 52.0 + 10.0;
    }
    if tab(st).is_some() {
        y += 36.0 + 10.0 + LIST + 10.0;
    }
    if h.calendar {
        y += 34.0 + 22.0 + weeks(st) as f32 * 40.0 + 8.0 + agenda_height(st) + 8.0 + 40.0 + PAD - 4.0;
    }
    (W, y.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    if crate::layout::notch_active(ui.st) {
        return draw_notch(ui);
    }
    let (st, c) = (ui.st, ui.c);
    let h = &st.cfg.home;
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(50.0);
    a.cut_top(12.0);
    let set = head.cut_right(36.0);
    ui.icon_button(set.center(34.0, 34.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General)));
    if let Some(r) = st.update.newer() {
        let b = head.cut_right(36.0).center(30.0, 30.0);
        ui.p.fill(b, 15.0, c.accent.alpha(0.18));
        ui.p.icon(g::DOWNLOAD, b, 14.0, c.accent);
        ui.spot(b, &tr("Update to {}").replace("{}", &r.version.to_string()), 15.0, Act::Open(What::Update));
        head.cut_right(8.0);
    }
    let time = st.clock(minutes(st.now));
    let w = ui.p.measure(&time, 30.0, 600) + 6.0;
    ui.right(&time, head.cut_right(w), 30.0, 600, c.text);
    head.cut_right(10.0);
    ui.text(&greeting(st), rect(head.x, head.y + 2.0, head.w, 26.0), 19.0, 600, c.text);
    ui.text(&capital(&long_date(st.today())), rect(head.x, head.y + 28.0, head.w, 18.0), 12.5, 400, c.dim);

    if h.media && st.track.is_some() {
        media(ui, a.cut_top(116.0));
        a.cut_top(10.0);
    }
    if h.timer {
        timer(ui, a.cut_top(52.0));
        a.cut_top(10.0);
    }
    if let Some(on) = tab(st) {
        let items: Vec<_> = tabs(st)
            .into_iter()
            .map(|t| {
                let (name, n) = match t {
                    Tab::Downloads => (tr("Downloads"), st.downloads.len()),
                    Tab::Stash => (tr("Stash"), 0),
                    Tab::Todo => (tr("To do"), st.todos.iter().filter(|t| !t.done).count()),
                    Tab::Notes => (tr("Notifications"), st.unread()),
                    other => (tab_meta(other).1, 0),
                };
                (if n > 0 { format!("{name}  {n}") } else { name.to_string() }, t == on, Act::Tab(t))
            })
            .collect();
        ui.segments(a.cut_top(36.0), &items);
        a.cut_top(10.0);
        let mut list = a.cut_top(LIST);
        a.cut_top(10.0);
        let rows = rows(st, on);
        match on {
            Tab::Todo => {
                ui.field(list.cut_bottom(36.0), Field::Todo, tr("Add a to-do"), Some(g::ADD), 13.0);
                list.cut_bottom(6.0);
            }
            Tab::Stash if rows > 0 => {
                let foot = list.cut_bottom(30.0);
                list.cut_bottom(6.0);
                let [more, clear] = foot.columns(2, 8.0)[..] else { return };
                ui.button(more, None, tr("Show everything"), Kind::Normal, Act::Open(What::Clips));
                ui.button(clear, Some(g::DELETE), tr("Clear everything"), Kind::Normal, Act::StashClear);
            }
            Tab::Notes if rows > 0 => {
                let mut foot = list.cut_bottom(30.0);
                list.cut_bottom(6.0);
                let w = (ui.p.measure(tr("Clear everything"), 13.0, 600) + 42.0).min(foot.w);
                ui.button(foot.cut_right(w), Some(g::DELETE), tr("Clear everything"), Kind::Normal, Act::NotesClear);
            }
            _ => {}
        }
        if rows == 0 {
            match on {
                Tab::Stash => ui.empty(list, g::STASH, tr("Nothing here yet"), tr("What you copy waits here for you")),
                Tab::Todo => ui.empty(list, g::TODO, tr("All done"), tr("Write down what you must not forget")),
                Tab::Notes if st.notes_denied => {
                    ui.empty(rect(list.x, list.y, list.w, list.h - 40.0), g::BELL, tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"));
                    let b = rect(list.cx() - 80.0, list.bottom() - 44.0, 160.0, 32.0);
                    ui.button(b, None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-notifications".into()));
                }
                Tab::Downloads => ui.empty(list, g::DOWNLOAD, tr("Downloads"), tr("Nothing here yet")),
                Tab::Notes => ui.empty(list, g::BELL, tr("No notifications"), tr("Enjoy the quiet")),
                Tab::Media | Tab::Timer | Tab::Calendar => {}
            }
        } else {
            ui.out.body = Some((list, rows as f32 * row_height(on)));
        }
    }
    if h.calendar {
        calendar(ui, a);
    }
}

/// De-Bland-inspired horizontal top-attached Glass Notch drawer.
fn draw_notch(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    a.cut_top(8.0);
    let mut a = a.inset(16.0, 0.0);
    a.cut_bottom(8.0);
    let collapse = a.cut_bottom(24.0).center(64.0, 20.0);
    a.cut_bottom(6.0);
    ui.p.fill(collapse, 10.0, c.track);
    ui.p.icon(g::UP, collapse, 11.0, c.dim);
    ui.spot(collapse, tr("Close"), 10.0, Act::Close);

    // Header strip: active tab label (left) · icon tab switcher (center) · clock + settings (right).
    let mut head = a.cut_top(36.0);
    let active = tab(st);
    let title = active.map_or_else(|| tr("Home"), |t| tab_meta(t).1);

    let set = head.cut_right(30.0);
    ui.icon_button(set.center(28.0, 28.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General)));
    if let Some(r) = st.update.newer() {
        head.cut_right(4.0);
        let b = head.cut_right(28.0).center(26.0, 26.0);
        ui.p.fill(b, 13.0, c.accent.alpha(0.18));
        ui.p.icon(g::DOWNLOAD, b, 13.0, c.accent);
        ui.spot(b, &tr("Update to {}").replace("{}", &r.version.to_string()), 13.0, Act::Open(What::Update));
    }
    head.cut_right(6.0);
    let time = st.clock(minutes(st.now));
    let tw = ui.p.measure(&time, 12.5, 600) + 4.0;
    ui.right(&time, head.cut_right(tw), 12.5, 600, c.dim);

    let left_w = 112.0;
    ui.text(title, head.cut_left(left_w), 13.5, 600, c.text);

    // Centered icon tab bar.
    let list = tabs(st);
    if !list.is_empty() {
        let bw = 32.0;
        let gap = 4.0;
        let total_w = list.len() as f32 * bw + (list.len() as f32 - 1.0) * gap;
        let mut x = (ui.p.area().cx() - total_w / 2.0).clamp(left_w + 16.0, (head.right() - total_w - 6.0).max(left_w + 16.0));
        let y = head.cy() - 14.0;
        for t in list {
            let r = rect(x, y, bw, 28.0);
            let on = active == Some(t);
            let (gl, label) = tab_meta(t);
            if on {
                if c.finish == GlassFinish::Brutalist {
                    ui.p.fill(r, 9.0, c.highlight);
                    ui.p.stroke(r, 9.0, 1.5, c.ink);
                } else {
                    ui.p.fill(r, 9.0, c.accent);
                }
            }
            let fg = if on {
                if c.finish == GlassFinish::Brutalist {
                    smooth_core::color::rgb(0x0b0d12)
                } else {
                    c.on_accent
                }
            } else {
                c.dim
            };
            ui.p.icon(gl, r, 14.0, fg);
            let badge = match t {
                Tab::Downloads if !on && !st.downloads.is_empty() => Some(c.good),
                Tab::Notes if !on && st.unread() > 0 => Some(c.accent),
                Tab::Timer if !on && (st.timer.is_some() || st.stopwatch.is_some()) => Some(c.warn),
                Tab::Media if !on && st.track.as_ref().is_some_and(|m| m.playing) => Some(c.accent),
                _ => None,
            };
            if let Some(col) = badge {
                ui.p.circle(r.right() - 5.5, r.y + 5.5, 2.6, col);
            }
            let s = ui.spot(r, label, 9.0, Act::Tab(t));
            s.role = Role::Radio(on);
            s.tip = Some(label.into());
            x += bw + gap;
        }
    }

    a.cut_top(6.0);
    ui.p.fill(a.cut_top(1.0), 0.5, c.line);
    a.cut_top(10.0);

    match active {
        Some(Tab::Media) => notch_media(ui, a),
        Some(Tab::Timer) => notch_timer(ui, a),
        Some(Tab::Downloads) => notch_downloads(ui, a),
        Some(Tab::Stash | Tab::Todo | Tab::Notes) => notch_list(ui, a, active.unwrap()),
        Some(Tab::Calendar) => notch_calendar(ui, a),
        None => {
            ui.card(a);
            let inner = a.inset(14.0, 12.0);
            ui.text(&greeting(st), rect(inner.x, inner.y, inner.w, 24.0), 16.0, 600, c.text);
            ui.text(&capital(&long_date(st.today())), rect(inner.x, inner.y + 24.0, inner.w, 18.0), 12.5, 400, c.dim);
        }
    }
}

fn notch_media(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = &st.track else {
        // Quiet idle notch card: greeting, weather, volume slider, quick Focus shortcut.
        ui.card(r);
        let mut a = r.inset(14.0, 12.0);
        let mut top = a.cut_top(74.0);
        let badge = top.cut_left(64.0).center(60.0, 60.0);
        ui.p.fill(badge, 15.0, c.track);
        ui.p.icon(g::MUSIC, badge, 24.0, c.dim);
        top.cut_left(14.0);
        if let Some(w) = &st.weather {
            let pill = top.cut_right(78.0).center(74.0, 32.0);
            ui.p.fill(pill, 11.0, c.track);
            ui.center(&format!("{} {}", sky_glyph(w.sky, w.day), degrees(st, w.temp)), pill, 13.0, 600, c.text);
            ui.spot(pill, tr("Weather"), 11.0, Act::Open(What::Weather));
        }
        ui.text(&greeting(st), rect(top.x, top.y + 8.0, top.w, 24.0), 16.0, 600, c.text);
        ui.text(tr("Nothing playing"), rect(top.x, top.y + 34.0, top.w, 18.0), 12.5, 400, c.dim);
        a.cut_top(12.0);
        let mut row = a.cut_top(34.0);
        if st.cfg.home.timer {
            let m = st.cfg.home.focus_minutes;
            ui.button(row.cut_right(112.0), Some(g::FOCUS), &format!("{} {m}", tr("Focus")), Kind::Primary, Act::Focus);
            row.cut_right(12.0);
        }
        notch_volume_inline(ui, row);
        return;
    };

    let tint = music_color(st);
    let open = player_target(st, &t.app);
    ui.p.fill_gradient(r, 16.0, &[(0.0, tint.alpha(0.22)), (1.0, tint.alpha(0.06))], true);
    let mut a = r.inset(12.0, 12.0);

    // Bottom full-width draggable seek bar when track reports duration.
    let seek_row = if t.duration > 0.0 {
        let s = a.cut_bottom(22.0);
        a.cut_bottom(8.0);
        Some(s)
    } else {
        None
    };

    let cover = a.cut_left(a.h.min(104.0));
    match &st.cover {
        Some(k) => ui.p.image(&k.1, cover, 13.0, 1.0),
        None => {
            ui.p.fill(cover, 13.0, c.track);
            ui.picture(&IconRef::App(t.app.clone()), cover.center(44.0, 44.0));
        }
    }
    if let Some(act) = &open {
        let s = ui.spot(cover, tr("Open"), 13.0, act.clone());
        s.detail = t.title.clone();
    }
    a.cut_left(14.0);

    let mut top = a.cut_top(58.0);
    if t.sources > 1 {
        let b = top.cut_right(30.0);
        ui.icon_button(rect(b.x, b.y, 28.0, 28.0), g::CAST, tr("Another player"), Act::Media(smooth_platform::media::Cmd::Other));
    }
    let src = if t.app.is_empty() { tr("Music").to_uppercase() } else { st.app_name(&t.app).to_uppercase() };
    ui.text(&src, rect(top.x, top.y, top.w, 14.0), 10.0, 700, c.dim);
    let artist = if t.artist.is_empty() { tr("Unknown artist") } else { &t.artist };
    ui.text(&t.title, rect(top.x, top.y + 15.0, top.w, 22.0), 16.0, 600, c.text);
    ui.text(artist, rect(top.x, top.y + 37.0, top.w, 18.0), 12.5, 400, c.dim);
    if let Some(act) = open {
        let tw = ui.p.measure(&t.title, 16.0, 600).max(ui.p.measure(artist, 12.5, 400));
        let hit = rect(top.x - 4.0, top.y + 12.0, (tw + 8.0).min(top.w + 4.0), 44.0);
        let s = ui.spot(hit, tr("Open"), 8.0, act);
        s.detail = t.title.clone();
    }

    // Transport buttons + inline volume control (De-Bland horizontal music row).
    let mut ctrl = a.cut_bottom(36.0);
    use smooth_platform::media::Cmd;
    let keys = ctrl.cut_left(128.0);
    transport_keys(ui, keys, t.playing, t.can_prev.then_some(Cmd::Prev), Some(Cmd::Toggle), t.can_next.then_some(Cmd::Next));
    ctrl.cut_left(14.0);
    notch_volume_inline(ui, ctrl);

    if let Some(mut sr) = seek_row {
        let now = t.now();
        let v = (now / t.duration).clamp(0.0, 1.0) as f32;
        ui.text(&countdown(now as i64), sr.cut_left(44.0), 11.5, 400, c.dim);
        ui.right(&countdown(t.duration as i64), sr.cut_right(44.0), 11.5, 400, c.dim);
        let bar = rect(sr.x, sr.cy() - 2.5, sr.w, 5.0);
        ui.p.fill(bar, 2.5, c.track);
        ui.p.fill(rect(bar.x, bar.y, (bar.w * v).max(5.0), 5.0), 2.5, tint);
        if t.can_seek {
            let kx = (bar.x + bar.w * v).clamp(bar.x + 5.0, bar.right() - 5.0);
            ui.p.circle(kx, bar.cy(), 5.5, Color::WHITE);
            let s = ui.spot(sr, tr("Position"), 0.0, Act::Slide(Slide::Seek));
            s.role = Role::Slider;
            s.glow = None;
            s.value = v;
        }
    }
}

fn notch_volume_inline(ui: &mut Ui, mut r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mute = r.cut_left(28.0).center(26.0, 26.0);
    ui.icon_button(mute, volume_glyph(st), tr("Mute"), Act::Mute);
    r.cut_left(6.0);
    let v = if st.sound.muted { 0.0 } else { st.sound.volume };
    let pct = super::bar::percent(v);
    ui.right(&pct, r.cut_right(38.0), 11.5, 600, c.dim);
    r.cut_right(6.0);
    let track = rect(r.x, r.cy() - 3.0, r.w, 6.0);
    ui.p.fill(track, 3.0, c.track);
    let fw = (track.w * v).max(if v > 0.0 { 6.0 } else { 0.0 });
    ui.p.fill(rect(track.x, track.y, fw, track.h), 3.0, c.accent);
    let kx = (track.x + fw).clamp(track.x + 5.0, track.right() - 5.0);
    ui.p.circle(kx, track.cy(), 5.0, Color::WHITE);
    let s = ui.spot(r, tr("Volume"), 0.0, Act::Slide(Slide::Volume));
    s.role = Role::Slider;
    s.glow = None;
    s.value = v;
}

fn notch_timer(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(14.0, 12.0);
    if let Some(t) = &st.timer {
        let left = t.left().as_secs_f32();
        let ring = a.cut_left(58.0);
        ui.p.ring(ring.cx(), ring.cy(), 24.0, 4.0, left / t.total.max(1) as f32, c.accent, c.track);
        ui.p.icon(if t.focus { g::FOCUS } else { g::TIMER }, ring, 16.0, c.dim);
        a.cut_left(14.0);
        ui.icon_button(a.cut_right(40.0).center(36.0, 36.0), g::CLOSE, tr("End"), Act::TimerStop);
        a.cut_right(6.0);
        let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
        ui.button(a.cut_right(96.0).center(96.0, 36.0), Some(gl), l, Kind::Primary, Act::TimerPause);
        ui.text(&countdown(left.ceil() as i64), rect(a.x, a.y + 18.0, a.w, 34.0), 28.0, 600, c.text);
        ui.text(if t.focus { tr("Focus: alerts are quiet") } else { tr("Timer") }, rect(a.x, a.y + 56.0, a.w, 18.0), 12.5, 400, c.dim);
        return;
    }
    if let Some(sw) = &st.stopwatch {
        let secs = sw.elapsed().as_secs() as i64;
        let ring = a.cut_left(58.0);
        let ring_v = ((sw.elapsed().as_secs_f32() % 60.0) / 60.0).max(0.03);
        ui.p.ring(ring.cx(), ring.cy(), 24.0, 4.0, ring_v, c.warn, c.track);
        a.cut_left(14.0);
        ui.icon_button(a.cut_right(40.0).center(36.0, 36.0), g::CLOSE, tr("End"), Act::StopwatchReset);
        a.cut_right(6.0);
        let (gl, l) = if sw.running { (g::PAUSE, tr("Pause")) } else { (g::PLAY, tr("Resume")) };
        ui.button(a.cut_right(96.0).center(96.0, 36.0), Some(gl), l, Kind::Primary, Act::StopwatchToggle);
        ui.text(&stopwatch(secs), rect(a.x, a.y + 18.0, a.w, 34.0), 28.0, 600, c.text);
        ui.text(if sw.running { "Stopwatch" } else { tr("Paused") }, rect(a.x, a.y + 56.0, a.w, 18.0), 12.5, 400, c.dim);
        return;
    }
    let mut top = a.cut_top(40.0);
    let m = st.cfg.home.focus_minutes;
    ui.button(top.cut_right(116.0), Some(g::FOCUS), &format!("{} {m}", tr("Focus")), Kind::Primary, Act::Focus);
    top.cut_right(10.0);
    ui.p.fill(top, 11.0, c.track);
    let mut input = top.inset(10.0, 0.0);
    ui.spot(top, tr("Set a timer"), 11.0, Act::Field(Field::Timer)).role = Role::Field;
    ui.p.icon(g::TIMER, input.cut_left(18.0), 14.0, c.dim);
    input.cut_left(8.0);
    ui.edit(input, Field::Timer, tr("Timer: 1h 30…"), 13.0);

    a.cut_top(14.0);
    let mut row = a.cut_top(34.0);
    for n in [5, 15, 30] {
        let b = row.cut_left(74.0);
        ui.button(b, None, &format!("{n} {}", tr("min")), Kind::Normal, Act::Timer(n * 60)).label = format!("{} {n} {}", tr("Timer"), tr("min"));
        row.cut_left(8.0);
    }
    ui.button(row.cut_right(124.0), Some(g::TIMER), "Stopwatch", Kind::Normal, Act::StopwatchStart);
}

fn notch_downloads(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(14.0, 12.0);
    let Some(first) = st.downloads.first() else {
        return ui.empty(a, g::DOWNLOAD, tr("Downloads"), tr("Nothing here yet"));
    };
    let mut hero = a.cut_top(80.0);
    let ring = hero.cut_left(52.0);
    let frac = first.fraction().unwrap_or(0.0);
    ui.p.ring(ring.cx(), ring.cy(), 22.0, 3.8, frac, c.good, c.track);
    ui.p.icon(g::DOWNLOAD, ring, 16.0, c.text);
    hero.cut_left(14.0);

    let mut top = hero.cut_top(22.0);
    if let Some(pct) = first.percent() {
        ui.right(&smooth_core::i18n::percent(pct), top.cut_right(54.0), 15.0, 700, c.text);
    }
    ui.text(&first.title, top, 14.5, 600, c.text);

    let mut meta = hero.cut_top(20.0);
    if first.speed_bps > 1024.0 {
        let spd = speed(first.speed_bps);
        let sw = ui.p.measure(&spd, 12.5, 600) + 6.0;
        ui.right(&spd, meta.cut_right(sw), 12.5, 600, c.accent);
    }
    let detail = match first.total {
        Some(total) if total > 0 => format!("{} · {}", first.source.label(), tr("{} of {}").replacen("{}", &bytes(first.done), 1).replacen("{}", &bytes(total), 1)),
        _ => format!("{} · {}", first.source.label(), bytes(first.done)),
    };
    ui.text(&detail, meta, 12.0, 400, c.dim);

    hero.cut_top(10.0);
    let bar = rect(hero.x, hero.y, hero.w, 6.0);
    ui.p.fill(bar, 3.0, c.track);
    if frac > 0.0 {
        ui.p.fill(rect(bar.x, bar.y, (bar.w * frac).max(6.0), bar.h), 3.0, c.good);
    }

    if st.downloads.len() > 1 {
        let div = a.cut_top(12.0);
        ui.p.fill(rect(div.x, div.cy() - 0.5, div.w, 1.0), 0.0, c.line);
        for item in st.downloads.iter().skip(1).take(2) {
            let mut row = a.cut_top(38.0).inset(0.0, 2.0);
            let rb = row.cut_left(26.0);
            let f = item.fraction().unwrap_or(0.0);
            ui.p.ring(rb.cx(), rb.cy(), 10.0, 2.4, f, c.good, c.track);
            ui.p.icon(g::DOWNLOAD, rb, 9.5, c.dim);
            row.cut_left(10.0);
            if let Some(pct) = item.percent() {
                ui.right(&smooth_core::i18n::percent(pct), row.cut_right(46.0), 12.5, 600, c.text);
            }
            ui.text(&item.title, rect(row.x, row.y + 1.0, row.w, 17.0), 12.5, 600, c.text);
            let sub = if item.speed_bps > 1024.0 { format!("{} · {}", item.source.label(), speed(item.speed_bps)) } else { item.source.label().to_string() };
            ui.text(&sub, rect(row.x, row.y + 18.0, row.w, 15.0), 11.0, 400, c.dim);
        }
    }
}

fn notch_list(ui: &mut Ui, mut list: Rect, on: Tab) {
    let st = ui.st;
    let count = rows(st, on);
    match on {
        Tab::Todo => {
            ui.field(list.cut_bottom(34.0), Field::Todo, tr("Add a to-do"), Some(g::ADD), 13.0);
            list.cut_bottom(8.0);
        }
        Tab::Stash if count > 0 => {
            let foot = list.cut_bottom(30.0);
            list.cut_bottom(8.0);
            let [more, clear] = foot.columns(2, 8.0)[..] else { return };
            ui.button(more, None, tr("Show everything"), Kind::Normal, Act::Open(What::Clips));
            ui.button(clear, Some(g::DELETE), tr("Clear everything"), Kind::Normal, Act::StashClear);
        }
        Tab::Notes if count > 0 => {
            let mut foot = list.cut_bottom(30.0);
            list.cut_bottom(8.0);
            let w = (ui.p.measure(tr("Clear everything"), 13.0, 600) + 42.0).min(foot.w);
            ui.button(foot.cut_right(w), Some(g::DELETE), tr("Clear everything"), Kind::Normal, Act::NotesClear);
        }
        _ => {}
    }
    if count == 0 {
        match on {
            Tab::Stash => ui.empty(list, g::STASH, tr("Nothing here yet"), tr("What you copy waits here for you")),
            Tab::Todo => ui.empty(list, g::TODO, tr("All done"), tr("Write down what you must not forget")),
            Tab::Notes if st.notes_denied => {
                ui.empty(rect(list.x, list.y, list.w, list.h - 38.0), g::BELL, tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"));
                let b = rect(list.cx() - 80.0, list.bottom() - 40.0, 160.0, 32.0);
                ui.button(b, None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-notifications".into()));
            }
            Tab::Notes => ui.empty(list, g::BELL, tr("No notifications"), tr("Enjoy the quiet")),
            _ => {}
        }
    } else {
        ui.out.body = Some((list, count as f32 * row_height(on)));
    }
}

fn notch_calendar(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let monday = st.cfg.general.week_starts_monday;
    let today = st.today();
    let mut left = a.cut_left(256.0);
    a.cut_left(10.0);
    ui.p.fill(a.cut_left(1.0), 0.5, c.line);
    a.cut_left(10.0);
    let mut right = a;

    let mut head = left.cut_top(30.0);
    let step = |n: i64| Act::Day(if st.month { st.day.add_months(n as i32) } else { st.day.add(n * 7) });
    ui.icon_button(head.cut_right(26.0).center(24.0, 24.0), g::RIGHT, tr("Later"), step(1));
    ui.icon_button(head.cut_right(26.0).center(24.0, 24.0), g::LEFT, tr("Earlier"), step(-1));
    let title = smooth_core::i18n::month_year(st.day);
    let w = (ui.p.measure(&title, 13.0, 600) + 28.0).min(head.w);
    let mut t = head.cut_left(w);
    ui.spot(t.inset(-2.0, 2.0), tr("Whole month"), 8.0, Act::Month).role = Role::Toggle(st.month);
    ui.p.icon(g::DOWN, t.cut_right(16.0), 9.5, c.dim);
    ui.text(&title, t, 13.0, 600, c.text);

    let first = if st.month { smooth_core::date::Date::new(st.day.y, st.day.m, 1) } else { st.day }.week_start(monday);
    let names = left.cut_top(20.0).columns(7, 2.0);
    for (i, r) in names.into_iter().enumerate() {
        ui.center(weekday_short(first.add(i as i64).weekday()).trim_end_matches('.'), r, 10.5, 400, c.faint);
    }
    for week in 0..weeks(st) {
        for (i, r) in left.cut_top(34.0).inset(0.0, 1.0).columns(7, 2.0).into_iter().enumerate() {
            let d = first.add((week * 7 + i) as i64);
            let on = d == st.day;
            let q = r.center(30.0, 30.0);
            if on {
                ui.p.fill(q, 10.0, c.accent);
            } else if d == today {
                ui.p.stroke(q, 10.0, 1.5, c.accent);
            }
            let col = if on {
                c.on_accent
            } else if st.month && d.m != st.day.m {
                c.faint
            } else {
                c.text
            };
            ui.center(&d.d.to_string(), rect(q.x, q.y - 1.0, q.w, q.h - 4.0), 12.5, 600, col);
            for k in 0..st.agenda(d).len().min(3) {
                let n = st.agenda(d).len().min(3) as f32;
                ui.p.circle(q.cx() + (k as f32 - (n - 1.0) / 2.0) * 4.5, q.bottom() - 5.0, 1.5, if on { c.on_accent } else { c.accent });
            }
            ui.spot(q, &long_date(d), 10.0, Act::Day(d)).role = Role::Radio(on);
        }
    }

    let hint = if st.day == today { tr("Add to today: lunch 13:00") } else { tr("Add to this day: lunch 13:00") };
    ui.field(right.cut_bottom(34.0), Field::Agenda, hint, Some(g::ADD), 12.5);
    right.cut_bottom(8.0);
    let list = st.agenda(st.day);
    if list.is_empty() {
        ui.empty(right, g::CALENDAR, tr("Nothing planned"), &capital(&long_date(st.day)));
    } else {
        for (start, end, title, _place, own) in list.iter().take(3) {
            let mut r = right.cut_top(38.0).inset(0.0, 2.0);
            ui.p.fill(r, 10.0, c.card);
            let all_day = end - start >= 86400 || minutes(*start) == 0 && (own.is_some() || end > start && minutes(*end) == 0);
            let past = if all_day { st.day < today } else { *end.max(start) < st.now };
            ui.p.fill(rect(r.x + 6.0, r.y + 7.0, 3.0, r.h - 14.0), 1.5, if past { c.faint } else { c.accent });
            r.cut_left(14.0);
            let when = if all_day { tr("All day").to_string() } else { clock(minutes(*start), st.h24()) };
            ui.text(&when, r.cut_left(52.0), 11.5, 600, c.dim);
            if let Some(k) = own {
                ui.icon_button(r.cut_right(26.0).center(24.0, 24.0), g::CLOSE, tr("Delete"), Act::EventDelete(*k));
            }
            ui.text(title, r, 12.5, 400, if past { c.dim } else { c.text });
        }
    }
}

fn player_target(st: &State, source: &str) -> Option<Act> {
    if source.is_empty() {
        return None;
    }
    let windows = st.wins.iter().filter_map(|w| Some((st.owner.get(&w.hwnd)?.as_str(), w.aumid.as_str(), w.exe.as_str())));
    if let Some(id) = smooth_core::tasks::media_owner(source, windows) {
        return Some(Act::App(id.to_owned()));
    }
    let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
    let idx = smooth_core::tasks::match_app(source, source, &apps)?;
    Some(Act::Launch(st.apps[idx].id.clone()))
}

fn media(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = &st.track else { return };
    let tint = music_color(st);
    let open = player_target(st, &t.app);
    ui.p.fill_gradient(r, 18.0, &[(0.0, tint.alpha(0.26)), (1.0, tint.alpha(0.07))], true);
    let mut a = r.inset(12.0, 12.0);
    let cover = a.cut_left(92.0);
    match &st.cover {
        Some(k) => ui.p.image(&k.1, cover, 13.0, 1.0),
        None => {
            ui.p.fill(cover, 13.0, c.track);
            ui.picture(&IconRef::App(t.app.clone()), cover.center(44.0, 44.0));
        }
    }
    if let Some(act) = &open {
        let s = ui.spot(cover, tr("Open"), 13.0, act.clone());
        s.detail = t.title.clone();
    }
    a.cut_left(14.0);
    let mut top = a.cut_top(40.0);
    if t.sources > 1 {
        let b = top.cut_right(30.0);
        ui.icon_button(rect(b.x, b.y, 28.0, 28.0), g::CAST, tr("Another player"), Act::Media(smooth_platform::media::Cmd::Other));
    }
    let artist = if t.artist.is_empty() { tr("Unknown artist") } else { &t.artist };
    ui.text(&t.title, rect(top.x, top.y, top.w, 21.0), 14.5, 600, c.text);
    ui.text(artist, rect(top.x, top.y + 20.0, top.w, 18.0), 12.5, 400, c.dim);
    if let Some(act) = open {
        let tw = ui.p.measure(&t.title, 14.5, 600).max(ui.p.measure(artist, 12.5, 400));
        let hit = rect(top.x - 4.0, top.y, (tw + 8.0).min(top.w + 4.0), top.h);
        let s = ui.spot(hit, tr("Open"), 8.0, act);
        s.detail = t.title.clone();
    }
    let mut keys = a.cut_bottom(32.0);
    let now = t.now();
    if t.duration > 0.0 {
        let line = rect(a.x, a.y + 3.0, a.w, 14.0);
        let bar = rect(line.x, line.cy() - 2.0, line.w, 4.0);
        let v = (now / t.duration) as f32;
        ui.p.fill(bar, 2.0, c.track);
        ui.p.fill(rect(bar.x, bar.y, (bar.w * v).max(4.0), 4.0), 2.0, tint);
        if t.can_seek {
            ui.p.circle(bar.x + bar.w * v, bar.cy(), 5.0, tint.mix(c.text, 0.3));
            let s = ui.spot(line, tr("Position"), 0.0, Act::Slide(Slide::Seek));
            s.role = Role::Slider;
            s.glow = None;
            s.value = v;
        }
        let w = 56.0;
        ui.text(&countdown(now as i64), keys.cut_left(w), 11.5, 400, c.dim);
        ui.right(&countdown(t.duration as i64), keys.cut_right(w), 11.5, 400, c.dim);
    }
    use smooth_platform::media::Cmd;
    transport_keys(ui, keys, t.playing, t.can_prev.then_some(Cmd::Prev), Some(Cmd::Toggle), t.can_next.then_some(Cmd::Next));
}

pub(super) fn transport_keys(
    ui: &mut Ui,
    keys: Rect,
    playing: bool,
    prev: Option<smooth_platform::media::Cmd>,
    toggle: Option<smooth_platform::media::Cmd>,
    next: Option<smooth_platform::media::Cmd>,
) {
    let c = ui.c;
    let m = keys.center(128.0, 32.0);
    let [p, k, n] = [0.0, 48.0, 96.0].map(|x| rect(m.x + x, m.y, 32.0, 32.0));
    if let Some(cmd) = prev {
        ui.icon_button(p, g::PREV, tr("Previous"), Act::Media(cmd));
    }
    if let Some(cmd) = toggle {
        ui.p.circle(k.cx(), k.cy(), 16.0, c.text);
        let ink = if c.dark { smooth_core::color::rgb(0x111114) } else { smooth_core::color::Color::WHITE };
        ui.p.icon(if playing { g::PAUSE } else { g::PLAY }, k, 14.0, ink);
        ui.spot(k, if playing { tr("Pause") } else { tr("Play") }, 16.0, Act::Media(cmd));
    }
    if let Some(cmd) = next {
        ui.icon_button(n, g::NEXT, tr("Next"), Act::Media(cmd));
    }
}

fn timer(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(10.0, 9.0);
    if let Some(t) = &st.timer {
        let left = t.left().as_secs_f32();
        let ring = a.cut_left(34.0);
        ui.p.ring(ring.cx(), ring.cy(), 13.0, 3.2, left / t.total.max(1) as f32, c.accent, c.track);
        a.cut_left(10.0);
        ui.text(&countdown(left.ceil() as i64), a.cut_left(86.0), 20.0, 600, c.text);
        ui.icon_button(a.cut_right(34.0), g::CLOSE, tr("End"), Act::TimerStop);
        a.cut_right(4.0);
        let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
        ui.icon_button(a.cut_right(34.0), gl, l, Act::TimerPause);
        ui.text(if t.focus { tr("Focus: alerts are quiet") } else { tr("Timer") }, a, 12.5, 400, c.dim);
        return;
    }
    if let Some(sw) = &st.stopwatch {
        let secs = sw.elapsed().as_secs() as i64;
        let ring = a.cut_left(34.0);
        let ring_v = ((sw.elapsed().as_secs_f32() % 60.0) / 60.0).max(0.03);
        ui.p.ring(ring.cx(), ring.cy(), 13.0, 3.2, ring_v, c.warn, c.track);
        a.cut_left(10.0);
        ui.text(&stopwatch(secs), a.cut_left(96.0), 20.0, 600, c.text);
        ui.icon_button(a.cut_right(34.0), g::CLOSE, tr("End"), Act::StopwatchReset);
        a.cut_right(4.0);
        let (gl, l) = if sw.running { (g::PAUSE, tr("Pause")) } else { (g::PLAY, tr("Resume")) };
        ui.icon_button(a.cut_right(34.0), gl, l, Act::StopwatchToggle);
        ui.text(if sw.running { "Stopwatch" } else { tr("Paused") }, a, 12.5, 400, c.dim);
        return;
    }
    let focus = a.cut_right(104.0);
    let m = st.cfg.home.focus_minutes;
    ui.button(focus, Some(g::FOCUS), &format!("{} {m}", tr("Focus")), Kind::Primary, Act::Focus);
    a.cut_right(6.0);
    ui.icon_button(a.cut_right(34.0).center(32.0, 32.0), g::TIMER, "Stopwatch", Act::StopwatchStart);
    a.cut_right(6.0);
    for n in [15, 5] {
        ui.button(a.cut_right(if n > 9 { 58.0 } else { 52.0 }), None, &format!("{n} {}", tr("min")), Kind::Normal, Act::Timer(n * 60)).label = format!("{} {n} {}", tr("Timer"), tr("min"));
        a.cut_right(6.0);
    }
    ui.spot(a, tr("Set a timer"), 10.0, Act::Field(Field::Timer)).role = Role::Field;
    ui.p.icon(g::TIMER, a.cut_left(20.0), 15.0, c.dim);
    a.cut_left(6.0);
    ui.edit(a, Field::Timer, tr("Timer: 1h 30…"), 13.0);
}

fn rows(st: &State, t: Tab) -> usize {
    match t {
        Tab::Downloads => st.downloads.len(),
        Tab::Stash => st.stash.items.len(),
        Tab::Todo => st.todos.len(),
        Tab::Notes => st.notes.len(),
        Tab::Media | Tab::Timer | Tab::Calendar => 0,
    }
}
fn row_height(t: Tab) -> f32 {
    match t {
        Tab::Downloads => 56.0,
        Tab::Stash => 46.0,
        Tab::Todo => 36.0,
        Tab::Notes => 62.0,
        Tab::Media | Tab::Timer | Tab::Calendar => 0.0,
    }
}
pub fn ago(st: &State, utc: i64) -> String {
    let s = (super::bar::utc(st) - utc).max(0);
    match s {
        0..=59 => tr("now").into(),
        60..=3599 => format!("{} {}", s / 60, tr("min")),
        3600..=86399 => format!("{} {}", s / 3600, tr("h")),
        _ => smooth_core::i18n::plural((s / 86400) as u64, "day", "days"),
    }
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = tab(st) else { return };
    let mut a = ui.p.area();
    let h = row_height(t);
    match t {
        Tab::Downloads => {
            for item in &st.downloads {
                let mut r = a.cut_top(h).inset(4.0, 4.0);
                let rb = r.cut_left(34.0);
                let frac = item.fraction().unwrap_or(0.0);
                ui.p.ring(rb.cx(), rb.cy(), 13.0, 2.8, frac, c.good, c.track);
                ui.p.icon(g::DOWNLOAD, rb, 11.0, c.text);
                r.cut_left(10.0);
                let mut top = r.cut_top(20.0);
                if let Some(pct) = item.percent() {
                    ui.right(&smooth_core::i18n::percent(pct), top.cut_right(46.0), 13.0, 600, c.text);
                }
                ui.text(&item.title, top, 13.0, 600, c.text);
                let mut sub = r.cut_top(16.0);
                if item.speed_bps > 1024.0 {
                    let spd = speed(item.speed_bps);
                    let sw = ui.p.measure(&spd, 11.5, 600) + 4.0;
                    ui.right(&spd, sub.cut_right(sw), 11.5, 600, c.accent);
                }
                let detail = match item.total {
                    Some(total) if total > 0 => format!("{} · {}", item.source.label(), tr("{} of {}").replacen("{}", &bytes(item.done), 1).replacen("{}", &bytes(total), 1)),
                    _ => format!("{} · {}", item.source.label(), bytes(item.done)),
                };
                ui.text(&detail, sub, 11.5, 400, c.dim);
                let bar = rect(r.x, r.bottom() - 4.0, r.w, 4.0);
                ui.p.fill(bar, 2.0, c.track);
                if frac > 0.0 {
                    ui.p.fill(rect(bar.x, bar.y, (bar.w * frac).max(4.0), bar.h), 2.0, c.good);
                }
            }
        }
        Tab::Stash => {
            for i in &st.stash.items {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                let title = super::clips::title(i);
                let sub = if matches!(i.kind, StashKind::Code { .. }) { super::clips::about(i) } else { String::new() };
                let s = ui.spot(hit, &format!("{}: {title}", tr("Copy")), 12.0, Act::StashCopy(i.id));
                s.alt = Act::Open(What::Menu(Menu::Stash(i.id)));
                s.take = Some(i.id);
                r.cut_left(6.0);
                super::clips::tile(ui, i, r.cut_left(34.0).center(34.0, 34.0), 9.0);
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Delete"), Act::StashDelete(i.id));
                if i.pinned {
                    ui.p.icon(g::PIN, r.cut_right(20.0), 12.0, c.accent);
                }
                ui.right(&ago(st, i.at), r.cut_right(58.0), 11.5, 400, c.faint);
                r.cut_right(8.0);
                if sub.is_empty() {
                    ui.text(&title, r, 13.0, 400, c.text);
                } else {
                    ui.text(&title, rect(r.x, r.y + 5.0, r.w, 20.0), 14.0, 600, c.text);
                    ui.text(&sub, rect(r.x, r.y + 24.0, r.w, 16.0), 11.5, 400, c.dim);
                }
            }
        }
        Tab::Todo => {
            for (i, t) in st.todos.iter().enumerate() {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                let s = ui.spot(hit, &t.text, 10.0, Act::TodoDone(i));
                s.role = Role::Toggle(t.done);
                r.cut_left(8.0);
                let b = r.cut_left(20.0).center(18.0, 18.0);
                if t.done {
                    ui.p.fill(b, 6.0, c.accent);
                    ui.p.icon(g::CHECK, b, 11.0, c.on_accent);
                } else {
                    ui.p.stroke(b, 6.0, 1.6, c.faint);
                }
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::TodoDelete(i));
                ui.text(&t.text, r, 13.0, 400, if t.done { c.faint } else { c.text });
            }
        }
        Tab::Notes => {
            for n in &st.notes {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                ui.spot(hit, &format!("{}: {}. {}", n.app, n.title, n.body), 12.0, Act::NoteOpen(n.id));
                r.cut_left(8.0);
                ui.sender(n, r.cut_left(34.0).center(32.0, 32.0));
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
                ui.right(&ago(st, n.at), rect(r.right() - 60.0, r.y + 8.0, 56.0, 16.0), 11.5, 400, c.faint);
                ui.text(&n.title, rect(r.x, r.y + 6.0, r.w - 64.0, 20.0), 13.0, 600, c.text);
                let body = if n.body.is_empty() { n.app.clone() } else { n.body.replace('\n', " ") };
                ui.p.text(&body, rect(r.x, r.y + 25.0, r.w, 32.0), smooth_compose::TextStyle { size: 12.0, weight: 400, align: Align::Left, color: c.dim, wrap: true });
            }
        }
        Tab::Media | Tab::Timer | Tab::Calendar => {}
    }
}

fn calendar(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let monday = st.cfg.general.week_starts_monday;
    let today = st.today();
    let mut head = a.cut_top(34.0);
    let step = |n: i64| Act::Day(if st.month { st.day.add_months(n as i32) } else { st.day.add(n * 7) });
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::RIGHT, tr("Later"), step(1));
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::LEFT, tr("Earlier"), step(-1));
    if st.day != today {
        ui.button(head.cut_right(68.0).inset(2.0, 3.0), None, tr("Today"), Kind::Normal, Act::Day(today));
    }
    let title = smooth_core::i18n::month_year(st.day);
    let w = ui.p.measure(&title, 14.0, 600) + 34.0;
    let mut t = head.cut_left(w);
    ui.spot(t.inset(-4.0, 3.0), tr("Whole month"), 9.0, Act::Month).role = Role::Toggle(st.month);
    ui.p.icon(g::DOWN, t.cut_right(20.0), 10.0, c.dim);
    ui.text(&title, t, 14.0, 600, c.text);

    let first = if st.month { smooth_core::date::Date::new(st.day.y, st.day.m, 1) } else { st.day }.week_start(monday);
    let names = a.cut_top(22.0).columns(7, 4.0);
    for (i, r) in names.into_iter().enumerate() {
        ui.center(weekday_short(first.add(i as i64).weekday()).trim_end_matches('.'), r, 11.5, 400, c.faint);
    }
    for week in 0..weeks(st) {
        for (i, r) in a.cut_top(40.0).inset(0.0, 1.0).columns(7, 4.0).into_iter().enumerate() {
            let d = first.add((week * 7 + i) as i64);
            let on = d == st.day;
            let q = r.center(36.0, 36.0);
            if on {
                ui.p.fill(q, 12.0, c.accent);
            } else if d == today {
                ui.p.stroke(q, 12.0, 1.5, c.accent);
            }
            let col = if on {
                c.on_accent
            } else if st.month && d.m != st.day.m {
                c.faint
            } else {
                c.text
            };
            ui.center(&d.d.to_string(), rect(q.x, q.y - 1.0, q.w, q.h - 4.0), 13.5, 600, col);
            for k in 0..st.agenda(d).len().min(3) {
                let n = st.agenda(d).len().min(3) as f32;
                ui.p.circle(q.cx() + (k as f32 - (n - 1.0) / 2.0) * 5.0, q.bottom() - 6.5, 1.7, if on { c.on_accent } else { c.accent });
            }
            ui.spot(q, &long_date(d), 12.0, Act::Day(d)).role = Role::Radio(on);
        }
    }
    a.cut_top(8.0);
    let list = st.agenda(st.day);
    if list.is_empty() {
        ui.text(tr("Nothing planned"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, c.dim);
    }
    for (i, (start, end, title, place, own)) in list.iter().take(4).enumerate() {
        let mut r = a.cut_top(40.0).inset(0.0, 2.0);
        ui.p.fill(r, 11.0, c.card);
        let all_day = end - start >= 86400 || minutes(*start) == 0 && (own.is_some() || end > start && minutes(*end) == 0);
        let past = if all_day { st.day < today } else { *end.max(start) < st.now };
        ui.p.fill(rect(r.x + 7.0, r.y + 8.0, 3.0, r.h - 16.0), 1.5, if past { c.faint } else { c.accent });
        r.cut_left(18.0);
        let when = if all_day { tr("All day").to_string() } else { clock(minutes(*start), st.h24()) };
        ui.text(&when, r.cut_left(62.0), 12.5, 600, c.dim);
        if let Some(k) = own {
            ui.icon_button(r.cut_right(32.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::EventDelete(*k));
        }
        if i == 3 && list.len() > 4 {
            ui.right(&format!("+{}", list.len() - 4), r.cut_right(34.0).inset(6.0, 0.0), 12.0, 600, c.dim);
        }
        let w = ui.p.measure(title, 13.0, 400).min(r.w);
        ui.text(title, r, 13.0, 400, if past { c.dim } else { c.text });
        if !place.is_empty() && r.w - w > 60.0 {
            ui.text(place, rect(r.x + w + 10.0, r.y, r.w - w - 18.0, r.h), 12.0, 400, c.faint);
        }
    }
    a.cut_top(8.0);
    let hint = if st.day == today { tr("Add to today: lunch 13:00") } else { tr("Add to this day: lunch 13:00") };
    ui.field(a.cut_top(40.0), Field::Agenda, hint, Some(g::ADD), 13.0);
}
