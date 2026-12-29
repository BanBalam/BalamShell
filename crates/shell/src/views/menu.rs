//! Right-click menus.
use crate::search;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::i18n::tr;
use smooth_core::removal::{self, Remove};
use smooth_core::stash::StashKind;
use smooth_core::{rect, tokens};

struct Item {
    glyph: char,
    icon_key: Option<String>,
    label: String,
    act: Act,
    bad: bool,
    submenu: bool,
}

struct QuickAction {
    glyph: char,
    label: String,
    act: Act,
    bad: bool,
}

const ROW: f32 = 34.0;
const QUICK_ROW: f32 = 58.0;
const GAP: f32 = 9.0;
/// Marks a line that only says something.
const QUESTION: char = ' ';
/// Leaves the place of the icon empty.
const NONE: char = '\0';

/// Names what the uninstaller belongs to, which may be more than the app that was clicked.
pub fn question(st: &State, id: &str) -> String {
    let name = match st.app(id).map(|a| &a.remove) {
        Some(Remove::Entry(e)) => removal::title(&st.app_name(id), e),
        _ => st.app_name(id),
    };
    tr("Uninstall {}?").replace("{}", &name)
}

fn quick_actions(m: &Menu) -> Vec<QuickAction> {
    match m {
        Menu::File(path) => vec![
            QuickAction { glyph: g::CUT, label: tr("Cut").into(), act: Act::FileCut(path.clone()), bad: false },
            QuickAction { glyph: g::COPY, label: tr("Copy").into(), act: Act::FileCopy(path.clone()), bad: false },
            QuickAction { glyph: g::EDIT, label: tr("Rename").into(), act: Act::Reveal(path.clone()), bad: false },
            QuickAction { glyph: g::DELETE, label: tr("Delete").into(), act: Act::FileDelete(path.clone()), bad: true },
        ],
        Menu::DesktopFile(path) => vec![
            QuickAction { glyph: g::CUT, label: tr("Cut").into(), act: Act::FileCut(path.clone()), bad: false },
            QuickAction { glyph: g::COPY, label: tr("Copy").into(), act: Act::FileCopy(path.clone()), bad: false },
            QuickAction { glyph: g::EDIT, label: tr("Rename").into(), act: Act::DesktopRename(path.clone()), bad: false },
            QuickAction { glyph: g::DELETE, label: tr("Delete").into(), act: Act::FileDelete(path.clone()), bad: true },
        ],
        _ => vec![],
    }
}

fn items(st: &State, monitor: isize, m: &Menu) -> Vec<Option<Item>> {
    let i = |glyph, label: &str, act| Some(Item { glyph, icon_key: None, label: label.into(), act, bad: false, submenu: false });
    let ipic = |glyph, icon_key: String, label: &str, act| Some(Item { glyph, icon_key: Some(icon_key), label: label.into(), act, bad: false, submenu: false });
    let sub = |glyph, label: &str, act| Some(Item { glyph, icon_key: None, label: label.into(), act, bad: false, submenu: true });
    let bad = |glyph, label: &str, act| Some(Item { glyph, icon_key: None, label: label.into(), act, bad: true, submenu: false });
    match m {
        Menu::App(id) => {
            let t = st.tasks.iter().find(|t| t.id == *id);
            let windows = st.windows_on(id, monitor).len();
            let open = windows > 0;
            let game = id.starts_with("steam:");
            let mut v = vec![];
            if open && !game {
                v.push(i(g::ADD, tr("New window"), Act::NewWindow(id.clone())));
            } else if !open {
                v.push(i(g::WINDOW, tr("Open"), Act::Launch(id.clone())));
            }
            if !game {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::Admin(id.clone())));
            }
            v.extend(search::place(st, id).map(|(glyph, label, act)| i(glyph, label, act)));
            if windows > 1 {
                // The way to them without a mouse to hover with.
                v.push(sub(g::APPS, tr("All windows"), Act::Windows(id.clone())));
            }
            v.push(None);
            v.push(if t.is_some_and(|t| t.pinned) { i(g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.clone())) } else { i(g::PIN, tr("Pin to the bar"), Act::Pin(id.clone())) });
            v.push(if st.cfg.bar.icons.contains_key(id) { i(g::RESTART, tr("Original icon"), Act::ResetIcon(id.clone())) } else { i(g::PICTURE, tr("Change icon…"), Act::ChooseIcon(id.clone())) });
            v.push(i(g::HIDE, tr("Hide from the bar"), Act::HideApp(id.clone())));
            if open {
                v.push(None);
                v.push(i(g::CLOSE, if windows > 1 { tr("Close all windows") } else { tr("Close") }, Act::CloseApp(id.clone())));
                // Explorer is also the desktop.
                if !id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) {
                    v.push(bad(g::STOP, tr("End task"), Act::EndTask(id.clone())));
                }
            }
            v
        }
        Menu::StartApp(id) => {
            let [run, pins, gone] = search::with_app(st, id);
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Launch(id.clone()))];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            v.extend(pins.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            if !gone.is_empty() {
                v.push(None);
                v.extend(gone.into_iter().map(|(glyph, label, act)| bad(glyph, label, act)));
            }
            v
        }
        Menu::Uninstall(id) => {
            // The question comes first, right under the pointer, so a second click hits nothing.
            let first = Item { glyph: QUESTION, icon_key: None, label: question(st, id), act: Act::None, bad: false, submenu: false };
            vec![Some(first), None, bad(g::DELETE, tr("Uninstall"), Act::Uninstall(id.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::File(path) => {
            vec![i(g::WINDOW, tr("Open"), Act::Url(path.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())), i(g::COPY, tr("Copy the path"), Act::Copy(path.clone()))]
        }
        Menu::Desktop => vec![
            sub(g::APPS, tr("View"), Act::OpenSubmenu(Menu::DesktopView)),
            sub(g::DOWN, tr("Sort by"), Act::OpenSubmenu(Menu::DesktopSort)),
            i(g::REFRESH, tr("Refresh"), Act::DesktopRefresh),
            None,
            i(g::PASTE, tr("Paste"), Act::DesktopPaste),
            sub(g::ADD, tr("New"), Act::OpenSubmenu(Menu::DesktopNew)),
            i(g::CODE, tr("Open in Terminal"), Act::DesktopTerminal),
            None,
            i(g::SCREEN, tr("Display settings"), Act::Url("ms-settings:display".into())),
            i(g::PICTURE, tr("Personalize Windows"), Act::Url("ms-settings:personalization".into())),
            i(g::BRUSH, tr("Personalize Balam"), Act::Open(What::Settings(Page::Look))),
            None,
            i(g::MORE, tr("More options (Windows)"), Act::DesktopMoreWindows(None)),
        ],
        Menu::DesktopView => {
            use smooth_core::desktop::IconSize;
            vec![
                i(if st.desktop_show_icons { g::CHECK } else { NONE }, tr("Show desktop icons"), Act::DesktopToggleIcons),
                i(g::APPS, tr("Auto arrange icons"), Act::DesktopAutoArrange),
                None,
                i(if st.desktop_icon_size == IconSize::Small { g::CHECK } else { NONE }, tr("Small icons"), Act::DesktopIconSize(IconSize::Small)),
                i(if st.desktop_icon_size == IconSize::Medium { g::CHECK } else { NONE }, tr("Medium icons"), Act::DesktopIconSize(IconSize::Medium)),
                i(if st.desktop_icon_size == IconSize::Large { g::CHECK } else { NONE }, tr("Large icons"), Act::DesktopIconSize(IconSize::Large)),
            ]
        }
        Menu::DesktopSort => {
            use smooth_core::desktop::SortBy;
            vec![
                i(g::TEXT, tr("Name"), Act::DesktopSort(SortBy::Name)),
                i(g::CLOCK, tr("Date"), Act::DesktopSort(SortBy::Date)),
                i(g::DISK, tr("Size"), Act::DesktopSort(SortBy::Size)),
                i(g::FILE, tr("Type"), Act::DesktopSort(SortBy::Kind)),
            ]
        }
        Menu::DesktopNew => {
            let mut v = vec![ipic(g::FOLDER, format!("{}dir", crate::icons::EXT), tr("Folder"), Act::DesktopNewFolder), None];
            if st.shell_new_items.is_empty() {
                v.push(ipic(g::FILE, format!("{}.txt", crate::icons::EXT), tr("Text Document"), Act::DesktopNewText));
            } else {
                for (idx, item) in st.shell_new_items.iter().enumerate() {
                    let gl = match item.ext.as_str() {
                        ".lnk" => g::LINK,
                        ".zip" | ".rar" => g::DOWNLOAD,
                        ".bmp" => g::PICTURE,
                        _ => g::FILE,
                    };
                    v.push(ipic(gl, format!("{}{}", crate::icons::EXT, item.ext), &item.label, Act::DesktopNewShell(idx)));
                }
            }
            v
        }
        Menu::DesktopFile(path) => {
            let is_dir = std::path::Path::new(path).is_dir();
            let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            let can_admin = !is_dir && matches!(ext.as_str(), "exe" | "lnk" | "bat" | "cmd" | "msi");
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Url(path.clone()))];
            if can_admin {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::DesktopRunAdmin(path.clone())));
            }
            if is_dir {
                v.push(i(g::CODE, tr("Open in Terminal"), Act::DesktopTerminalAt(path.clone())));
            } else {
                v.push(i(g::APPS, tr("Open with…"), Act::DesktopOpenWith(path.clone())));
            }
            for (ed_label, ed_exe) in smooth_platform::shell_new::dev_editors() {
                v.push(i(g::CODE, tr(ed_label), Act::DesktopOpenEditor(ed_exe, path.clone())));
            }
            v.push(i(g::FOLDER, tr("Open file location"), Act::Reveal(path.clone())));
            v.push(i(g::COPY, tr("Copy the path"), Act::Copy(path.clone())));
            if matches!(ext.as_str(), "exe" | "lnk") {
                v.push(i(g::PIN, tr("Pin to the bar"), Act::Pin(path.clone())));
            }
            if ext == "zip" {
                v.push(i(g::DOWNLOAD, tr("Extract here"), Act::DesktopExtract(path.clone())));
            } else {
                v.push(i(g::DOWNLOAD, tr("Compress to ZIP"), Act::DesktopCompress(path.clone())));
            }
            // Keep the primary menu clean like Windows 11; legacy third-party verbs live under "More options (Windows)".
            v.push(None);
            v.push(i(g::INFO, tr("Properties"), Act::DesktopProperties(path.clone())));
            v.push(i(g::MORE, tr("More options (Windows)"), Act::DesktopMoreWindows(Some(path.clone()))));
            v
        }
        Menu::RecycleBin => vec![i(g::WINDOW, tr("Open"), Act::RecycleOpen), None, bad(g::DELETE, tr("Empty Recycle Bin"), Act::RecycleEmpty)],
        Menu::Bar(island) => {
            let mut v = vec![];
            if st.update.newer().is_some() {
                v = vec![i(g::DOWNLOAD, tr("Update Balam Shell"), Act::Open(What::Update)), None];
            }
            if let Some(isl) = *island {
                let locked = st.cfg.bar.locked.contains(&isl);
                v.push(i(if locked { g::UNPIN } else { g::PIN }, if locked { tr("Unlock position") } else { tr("Lock position") }, Act::Set(std::rc::Rc::new(move |c| c.bar.toggle_lock(isl)))));
                v.push(i(g::RESTART, tr("Reset position"), Act::Set(std::rc::Rc::new(move |c| c.bar.reset_island(isl)))));
                v.push(None);
            }
            v.extend([
                i(g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General))),
                i(g::APPS, tr("What is on the bar"), Act::Open(What::Settings(Page::Bar))),
                None,
                i(g::SPEED, tr("Task Manager"), Act::Url("taskmgr.exe".into())),
                i(g::RESTART, tr("Restart Explorer"), Act::RestartExplorer),
                None,
                i(g::CLOSE, tr("Quit"), Act::Quit),
            ]);
            v
        }
        Menu::Clock => {
            let isl = smooth_core::config::Island::Status;
            let locked = st.cfg.bar.locked.contains(&isl);
            vec![
                i(g::CLOCK, tr("Date and time"), Act::Url("ms-settings:dateandtime".into())),
                i(g::BELL, tr("Notifications"), Act::Url("ms-settings:notifications".into())),
                None,
                i(if locked { g::UNPIN } else { g::PIN }, if locked { tr("Unlock position") } else { tr("Lock position") }, Act::Set(std::rc::Rc::new(move |c| c.bar.toggle_lock(isl)))),
                i(g::RESTART, tr("Reset position"), Act::Set(std::rc::Rc::new(move |c| c.bar.reset_island(isl)))),
            ]
        }
        Menu::Language => {
            let now = st.cfg.general.language.as_str();
            let line = |code: &str, label: &str| {
                let chosen = code.to_string();
                let act = Act::Set(std::rc::Rc::new(move |c: &mut smooth_core::config::Config| c.general.language = chosen.clone()));
                i(if now == code { g::CHECK } else { NONE }, label, act)
            };
            let mut v = vec![line(smooth_core::i18n::AUTO, tr("Auto"))];
            v.extend(smooth_core::i18n::locales().iter().map(|l| line(l.code, l.name())));
            v
        }
        Menu::Power => vec![
            i(g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
            i(g::MOON, tr("Sleep"), Act::Session(Session::Sleep)),
            i(g::SIGN_OUT, tr("Sign out"), Act::Session(Session::SignOut)),
            None,
            i(g::RESTART, tr("Restart"), Act::Session(Session::Restart)),
            i(g::POWER, tr("Shut down"), Act::Session(Session::ShutDown)),
        ],
        Menu::Tray(pid, key) => {
            let (glyph, label) = if st.cfg.bar.tray_pins.contains(key) { (g::UNPIN, tr("Unpin from the bar")) } else { (g::PIN, tr("Pin to the bar")) };
            let mut rows = vec![i(glyph, label, super::quick::toggle_pin(key.clone()))];
            if let Some(pid) = pid {
                rows.push(bad(g::STOP, tr("End task"), Act::EndProcess(*pid)));
            }
            rows
        }
        Menu::Stash(id) => {
            let Some(x) = st.stash.items.iter().find(|i| i.id == *id) else { return vec![] };
            let mut v = vec![
                i(g::PASTE, tr("Paste"), Act::Paste(*id)),
                i(g::COPY, tr("Copy"), Act::StashCopy(*id)),
                i(if x.pinned { g::UNPIN } else { g::PIN }, if x.pinned { tr("Unpin") } else { tr("Keep") }, Act::StashPin(*id)),
                None,
            ];
            match &x.kind {
                StashKind::Files(f) => {
                    if let Some(f) = f.first() {
                        v.push(i(g::WINDOW, tr("Open"), Act::Url(f.clone())));
                        v.push(i(g::FOLDER, tr("Show in folder"), Act::Reveal(f.clone())));
                    }
                }
                StashKind::Text(_) if x.link().is_some() => v.extend(x.link().map(|l| i(g::GLOBE, tr("Open link"), Act::Url(l.into())))),
                StashKind::Image(p) => {
                    v.extend([i(g::WINDOW, tr("Open"), Act::Url(p.clone())), i(g::EDIT, tr("Draw on it"), Act::Edit(p.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()))])
                }
                _ => {}
            }
            if v.last().is_some_and(|l| l.is_some()) {
                v.push(None);
            }
            v.push(bad(g::DELETE, tr("Delete"), Act::StashDelete(*id)));
            v
        }
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, m: &Menu) -> (f32, f32) {
    let quick = quick_actions(m);
    let v = items(st, ctx.monitor, m);
    let text_w = v
        .iter()
        .flatten()
        .map(|i| {
            let base = sh.measure(&i.label, 13.0, if i.glyph == QUESTION { 600 } else { 400 }, None).0;
            base - if i.glyph == QUESTION { 28.0 } else { 0.0 } + if i.submenu { 18.0 } else { 0.0 }
        })
        .fold(120.0, f32::max)
        .min(320.0);
    let quick_w = if quick.is_empty() {
        0.0
    } else {
        let cell = quick.iter().map(|q| sh.measure(&q.label, 11.0, 500, None).0 + 14.0).fold(58.0, f32::max);
        cell * quick.len() as f32 + (quick.len().saturating_sub(1) as f32) * tokens::SPACE_1 + 16.0
    };
    let w = (text_w.ceil() + 68.0).max(quick_w.ceil());
    let quick_h = if quick.is_empty() { 0.0 } else { QUICK_ROW + GAP };
    (w, quick_h + v.iter().map(|i| if i.is_some() { ROW } else { GAP }).sum::<f32>() + 14.0)
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    let c = ui.c;
    let scrim = c.panel_scrim();
    if scrim.a > 0.01 {
        ui.p.fill(ui.p.area(), 0.0, scrim);
    }
    let mut a = ui.p.area().inset(7.0, 7.0);
    let quick = quick_actions(m);
    if !quick.is_empty() {
        let row = a.cut_top(QUICK_ROW);
        let cells = row.columns(quick.len(), tokens::SPACE_1);
        for (q, cell) in quick.into_iter().zip(cells) {
            ui.p.fill(cell, tokens::RADIUS_SM, c.card);
            ui.spot(cell, &q.label, tokens::RADIUS_SM, q.act);
            let icon_col = if q.bad { c.bad } else { c.text };
            let text_col = if q.bad { c.bad } else { c.dim };
            ui.p.icon(q.glyph, rect(cell.x, cell.y + 8.0, cell.w, 22.0), 16.0, icon_col);
            ui.center(&q.label, rect(cell.x + 2.0, cell.y + 33.0, cell.w - 4.0, 18.0), 11.0, 500, text_col);
        }
        let div = a.cut_top(GAP);
        ui.p.fill(rect(div.x + 8.0, div.cy() - 0.5, div.w - 16.0, 1.0), 0.0, c.line);
    }
    for i in items(ui.st, ui.ctx.monitor, m) {
        let Some(i) = i else {
            let r = a.cut_top(GAP);
            ui.p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
            continue;
        };
        let r = a.cut_top(ROW);
        if i.glyph == QUESTION {
            ui.text(&i.label, r.inset(11.0, 0.0), 13.0, 600, c.text);
            continue;
        }
        ui.spot(r, &i.label, tokens::RADIUS_SM, i.act);
        let mut q = r.inset(11.0, 0.0);
        let col = if i.bad { c.bad } else { c.text };
        let place = q.cut_left(16.0);
        if let Some(bmp) = i.icon_key.as_deref().and_then(|k| ui.st.icon(k)) {
            ui.p.image(&bmp, place.center(16.0, 16.0), 2.0, 1.0);
        } else if i.glyph != NONE {
            ui.p.icon(i.glyph, place, 14.0, if i.bad { c.bad } else { c.dim });
        }
        q.cut_left(12.0);
        if i.submenu {
            let chev = q.cut_right(14.0);
            ui.p.icon(g::RIGHT, chev, 11.0, c.faint);
            q.cut_right(4.0);
        }
        ui.text(&i.label, q, 13.0, 400, col);
    }
}
