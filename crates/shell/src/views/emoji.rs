//! Native Liquid Glass Emoji & Symbol Picker (`Win + .`, replaces `TextInputHost.exe`).
use crate::state::*;
use crate::ui::*;
use smooth_core::emoji::{self, Category};
use smooth_core::i18n::tr;
use smooth_core::tokens;

pub const SIZE: (f32, f32) = (368.0, 396.0);
const PAD: f32 = 16.0;
const COLS: usize = 8;
const CELL: f32 = 42.0;

pub fn items(st: &State) -> Vec<String> {
    emoji::query(st.draft(Field::Emoji), st.emoji_cat, &st.cfg.general.emoji_recents)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let scrim = c.panel_scrim();
    if scrim.a > 0.01 {
        ui.p.fill(ui.p.area(), 0.0, scrim);
    }
    let mut a = ui.p.area().inset(PAD, PAD);

    // Search bar.
    let search = a.cut_top(40.0);
    ui.field(search, Field::Emoji, tr("Search emojis and symbols"), Some(g::SEARCH), 13.5);
    a.cut_top(10.0);

    // Category tabs (only highlighted when not searching).
    let searching = !st.draft(Field::Emoji).trim().is_empty();
    let cats = a.cut_top(34.0).columns(Category::ALL.len(), 4.0);
    for (cat, r) in Category::ALL.into_iter().zip(cats) {
        let active = !searching && st.emoji_cat == cat;
        if active {
            ui.p.fill(r, tokens::RADIUS_SM, c.accent.alpha(if c.dark { 0.24 } else { 0.16 }));
        } else {
            ui.p.fill(r, tokens::RADIUS_SM, c.card);
        }
        ui.center(cat.icon(), r, 15.0, 400, c.text);
        let s = ui.spot(r, tr(cat.label_key()), tokens::RADIUS_SM, Act::EmojiCategory(cat));
        s.role = Role::Radio(active);
        s.tip = Some(tr(cat.label_key()).into());
    }
    a.cut_top(10.0);

    let list = items(st);
    if list.is_empty() {
        ui.empty(a, g::SEARCH, tr("No emojis found"), "");
        return;
    }
    let rows = list.len().div_ceil(COLS) as f32;
    ui.out.body = Some((a, rows * CELL + 6.0));
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let list = items(st);
    let mut a = ui.p.area();
    for (row_idx, chunk) in list.chunks(COLS).enumerate() {
        let cols = a.cut_top(CELL).columns(COLS, 0.0);
        for (col_idx, (glyph, cell)) in chunk.iter().zip(cols).enumerate() {
            let idx = row_idx * COLS + col_idx;
            let r = cell.inset(2.0, 2.0);
            if idx == st.selected && !st.draft(Field::Emoji).trim().is_empty() {
                ui.p.fill(r, tokens::RADIUS_SM, c.accent.alpha(if c.dark { 0.28 } else { 0.18 }));
            }
            ui.center(glyph, r, 21.0, 400, c.text);
            ui.spot(r, glyph, tokens::RADIUS_SM, Act::EmojiPick(glyph.clone()));
        }
    }
}
