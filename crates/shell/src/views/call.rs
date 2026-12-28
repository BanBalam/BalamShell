//! Active call bubble helpers and expanded Call panel (VU meters, quick controls, mic & output pickers).
use crate::state::*;
use crate::ui::*;
use smooth_core::color::Color;
use smooth_core::i18n::tr;
use smooth_core::{rect, tokens, Rect};
use smooth_platform::audio::CallSession;

const PAD: f32 = 18.0;
const CARD_H: f32 = 192.0;
const ROW_H: f32 = 38.0;
const SEGMENTS: usize = 22;
pub const PANEL_W: f32 = 324.0;

/// Formats elapsed call seconds as `M:SS` / `MM:SS` (or `H:MM:SS` beyond an hour).
pub fn duration_text(started_at: i64, now_utc: i64) -> String {
    let secs = (now_utc - started_at).max(0);
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// Resolves the best icon lookup key for the active call app.
pub fn call_icon_key(st: &State, call: &CallSession) -> String {
    if let Some(a) = st.apps.iter().find(|a| !a.target.is_empty() && a.target.eq_ignore_ascii_case(&call.exe)) {
        return a.id.clone();
    }
    if let Some(a) = st.apps.iter().find(|a| a.name.eq_ignore_ascii_case(&call.name)) {
        return a.id.clone();
    }
    if !call.exe.is_empty() {
        return call.exe.clone();
    }
    call.name.clone()
}

pub fn is_discord_call(call: &CallSession) -> bool {
    call.name.eq_ignore_ascii_case("Discord")
}

pub fn mic_muted(st: &State) -> bool {
    let discord_mute = st.sound.call.as_ref().is_some_and(is_discord_call) && st.discord.authorized && st.discord.mute == Some(true);
    st.sound.mic_muted || discord_mute
}

pub fn sound_off(st: &State) -> bool {
    let app_muted = st.sound.call.as_ref().is_some_and(|c| c.app_muted);
    let discord_deaf = st.sound.call.as_ref().is_some_and(is_discord_call) && st.discord.authorized && st.discord.deaf == Some(true);
    st.sound.muted || app_muted || discord_deaf
}

fn body_height(st: &State) -> f32 {
    let ins = st.sound.inputs.len().max(1) as f32;
    let outs = st.sound.devices.len().max(1) as f32;
    26.0 + ins * ROW_H + 10.0 + 26.0 + outs * ROW_H
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let h = (PAD * 2.0 + 28.0 + CARD_H + 14.0 + body_height(st)).min(ctx.h - 90.0);
    (PANEL_W, h)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(24.0);
    a.cut_top(6.0);
    ui.text(tr("Call"), head.cut_left(140.0), 15.0, 600, c.text);
    if st.discord.connected && st.discord.authorized {
        ui.right(tr("Connected"), head, 12.0, 600, c.good);
    }

    let Some(call) = st.sound.call.as_ref() else {
        ui.empty(a, g::MIC, tr("Call"), "");
        return;
    };

    let card = a.cut_top(CARD_H);
    ui.card(card);
    let mut inner = card.inset(14.0, 14.0);

    // Header row: App icon + App name + green timer.
    let mut top = inner.cut_top(38.0);
    let icon_r = top.cut_left(36.0).center(34.0, 34.0);
    let key = call_icon_key(st, call);
    if st.icon(&key).is_some() {
        ui.picture(&IconRef::App(key), icon_r);
    } else {
        ui.p.fill(icon_r, 9.0, c.accent.alpha(0.24));
        let letter = call.name.chars().next().unwrap_or('C').to_uppercase().to_string();
        ui.center(&letter, icon_r, 15.0, 700, c.accent);
    }
    top.cut_left(10.0);
    ui.text(&call.name, rect(top.x, top.y + 1.0, top.w, 19.0), 14.0, 600, c.text);
    let elapsed = duration_text(call.started_at, smooth_platform::util::now());
    ui.text(&elapsed, rect(top.x, top.y + 20.0, top.w, 16.0), 12.5, 600, c.good);

    inner.cut_top(12.0);
    let muted_mic = mic_muted(st);
    let muted_snd = sound_off(st);
    meter_row(ui, inner.cut_top(22.0), tr("You"), st.sound.meters.0, muted_mic.then(|| tr("Muted")));
    inner.cut_top(4.0);
    meter_row(ui, inner.cut_top(22.0), tr("Others"), st.sound.meters.1, muted_snd.then(|| tr("Sound off")));

    inner.cut_top(14.0);
    let btns = inner.cut_top(52.0).columns(4, 7.0);
    action_btn(ui, btns[0], if muted_mic { g::MIC_OFF } else { g::MIC }, tr("Mic"), if muted_mic { ActionTone::ActiveRed } else { ActionTone::Neutral }, Act::CallToggleMic);
    action_btn(
        ui,
        btns[1],
        if muted_snd { g::MUTE } else { g::VOLUME[2] },
        if muted_snd { tr("Off") } else { tr("Sound") },
        if muted_snd { ActionTone::ActiveRed } else { ActionTone::Neutral },
        Act::CallToggleSound,
    );
    action_btn(ui, btns[2], g::WINDOW, tr("Open"), ActionTone::Neutral, Act::CallOpenApp);
    action_btn(ui, btns[3], g::HANG_UP, tr("Hang up"), ActionTone::HangUp, Act::CallHangUp);

    a.cut_top(14.0);
    ui.out.body = Some((a, body_height(st)));
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    ui.text(tr("Speak into"), a.cut_top(26.0).inset(4.0, 0.0), 12.5, 600, c.dim);
    if st.sound.inputs.is_empty() {
        ui.text("—", a.cut_top(ROW_H).inset(8.0, 0.0), 12.5, 400, c.dim);
    } else {
        for dev in &st.sound.inputs {
            device_row(ui, a.cut_top(ROW_H), g::MIC, &dev.name, dev.id == st.sound.input_device, Act::InputDevice(dev.id.clone()));
        }
    }
    a.cut_top(10.0);
    ui.text(tr("Listen on"), a.cut_top(26.0).inset(4.0, 0.0), 12.5, 600, c.dim);
    if st.sound.devices.is_empty() {
        ui.text("—", a.cut_top(ROW_H).inset(8.0, 0.0), 12.5, 400, c.dim);
    } else {
        for dev in &st.sound.devices {
            let gl = if dev.headphones { g::HEADPHONES } else { g::SPEAKER };
            device_row(ui, a.cut_top(ROW_H), gl, &dev.name, dev.id == st.sound.device, Act::Output(dev.id.clone()));
        }
    }
}

fn meter_row(ui: &mut Ui, mut r: Rect, label: &str, level: f32, off_text: Option<&str>) {
    let c = ui.c;
    ui.text(label, r.cut_left(56.0), 12.0, 400, c.dim);
    if let Some(msg) = off_text {
        ui.text(msg, r, 12.0, 600, c.bad);
        return;
    }
    let gap = 3.0;
    let bar_w = ((r.w - gap * (SEGMENTS - 1) as f32) / SEGMENTS as f32).clamp(2.5, 4.5);
    let bar_h = 10.0;
    let y = r.cy() - bar_h * 0.5;
    // Slight perceptual boost so normal speaking levels light the middle segments clearly.
    let shaped = level.clamp(0.0, 1.0).powf(0.65);
    let lit = (shaped * SEGMENTS as f32).round() as usize;
    for i in 0..SEGMENTS {
        let x = r.x + i as f32 * (bar_w + gap);
        let col = if i < lit { c.good } else { c.track };
        ui.p.fill(rect(x, y, bar_w, bar_h), bar_w * 0.5, col);
    }
}

#[derive(Clone, Copy)]
enum ActionTone {
    Neutral,
    ActiveRed,
    HangUp,
}

fn action_btn(ui: &mut Ui, r: Rect, glyph: char, label: &str, tone: ActionTone, act: Act) {
    let c = ui.c;
    let (bg, fg) = match tone {
        ActionTone::Neutral => (c.track, c.text),
        ActionTone::ActiveRed => (c.bad, Color::WHITE),
        ActionTone::HangUp => (c.bad.alpha(if c.dark { 0.22 } else { 0.16 }), c.bad),
    };
    ui.p.fill(r, tokens::RADIUS_MD, bg);
    let icon_r = rect(r.x, r.y + 7.0, r.w, 20.0);
    let text_r = rect(r.x, r.y + 29.0, r.w, 16.0);
    ui.p.icon(glyph, icon_r, 15.0, fg);
    ui.center(label, text_r, 11.0, 600, fg);
    let s = ui.spot(r, label, tokens::RADIUS_MD, act);
    if matches!(tone, ActionTone::ActiveRed) {
        s.role = Role::Toggle(true);
    }
}

fn device_row(ui: &mut Ui, r: Rect, glyph: char, name: &str, active: bool, act: Act) {
    let c = ui.c;
    let mut row = r.inset(8.0, 3.0);
    if active {
        ui.p.fill(r.inset(0.0, 2.0), tokens::RADIUS_SM, c.accent.alpha(if c.dark { 0.14 } else { 0.10 }));
    }
    ui.p.icon(glyph, row.cut_left(22.0), 14.0, if active { c.accent } else { c.dim });
    row.cut_left(8.0);
    if active {
        let chk = row.cut_right(22.0);
        ui.p.circle(chk.cx(), chk.cy(), 8.5, c.accent);
        ui.p.icon(g::CHECK, chk, 10.0, Color::WHITE);
        row.cut_right(6.0);
    }
    ui.text(name, row, 12.5, if active { 600 } else { 400 }, if active { c.text } else { c.dim });
    ui.spot(r.inset(0.0, 2.0), name, tokens::RADIUS_SM, act).role = Role::Radio(active);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_call_durations_cleanly() {
        assert_eq!(duration_text(1000, 1000), "00:00");
        assert_eq!(duration_text(1000, 995), "00:00");
        assert_eq!(duration_text(1000, 1000 + 12 * 60 + 34), "12:34");
        assert_eq!(duration_text(1000, 1000 + 3665), "1:01:05");
    }
}
