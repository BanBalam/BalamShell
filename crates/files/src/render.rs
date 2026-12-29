//! Offscreen PNG renderer for visual verification (`balam-files.exe --render <out.png> [light] [grid|quickview|menu]`).
use crate::fs_ops::{DriveInfo, UserFolder};
use crate::quickview::{QuickContent, QuickViewState};
use crate::ui::{self, ActiveEdit, ContextMenuState, UiState};
use smooth_compose::{Gfx, Painter};
use smooth_core::color::{rgb, Color, GlassFinish, Palette};
use smooth_core::edit::TextBox;
use smooth_core::files_model::{FileEntry, SortColumn, SortDir, StaticVerb, TabManager, ViewMode};
use smooth_core::{rect, tokens, Rect};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::collections::HashMap;
use std::path::Path;
use windows::core::Result;
use windows::Win32::System::WinRT::*;

pub fn run(args: &[String]) -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let out_path = args.first().map_or("files.png", String::as_str);
        let light = args.iter().any(|a| a == "light");
        let grid = args.iter().any(|a| a == "grid");
        let show_menu = args.iter().any(|a| a == "menu");
        let show_qv = args.iter().any(|a| a == "quickview");

        let gfx = Gfx::new()?;
        let accent = rgb(0x7aa2f7);
        let pal = Palette::with_finish(!light, accent, 0.24, GlassFinish::Prism);

        let mut tabs = TabManager::new(r"C:\Users\Ada\Documents\BalamShell");
        tabs.open_tab(r"C:\Users\Ada\Downloads");
        tabs.active = 0;
        tabs.current_mut().selected = vec![2];

        let drives = vec![
            DriveInfo { letter: 'C', root: r"C:\".into(), label: "Windows".into(), total: 953 << 30, free: 296 << 30, removable: false },
            DriveInfo { letter: 'D', root: r"D:\".into(), label: "Projects".into(), total: 1862 << 30, free: 612 << 30, removable: false },
            DriveInfo { letter: 'E', root: r"E:\".into(), label: "USB Backup".into(), total: 128 << 30, free: 44 << 30, removable: true },
        ];
        let folders = vec![
            UserFolder { key: "desktop", label_key: "Desktop", path: r"C:\Users\Ada\Desktop".into() },
            UserFolder { key: "downloads", label_key: "Downloads", path: r"C:\Users\Ada\Downloads".into() },
            UserFolder { key: "documents", label_key: "Documents", path: r"C:\Users\Ada\Documents".into() },
            UserFolder { key: "pictures", label_key: "Pictures", path: r"C:\Users\Ada\Pictures".into() },
            UserFolder { key: "videos", label_key: "Videos", path: r"C:\Users\Ada\Videos".into() },
            UserFolder { key: "music", label_key: "Music", path: r"C:\Users\Ada\Music".into() },
        ];
        let pinned = vec![r"C:\Users\Ada\Documents\BalamShell".into()];
        let ts = 1_778_774_400;
        let entries = vec![
            FileEntry {
                name: "crates".into(),
                path: r"C:\Users\Ada\Documents\BalamShell\crates".into(),
                is_dir: true,
                size: 0,
                modified_utc: ts,
                ext: String::new(),
                cloud_only: false,
                hidden: false,
            },
            FileEntry {
                name: "docs".into(),
                path: r"C:\Users\Ada\Documents\BalamShell\docs".into(),
                is_dir: true,
                size: 0,
                modified_utc: ts - 3600,
                ext: String::new(),
                cloud_only: false,
                hidden: false,
            },
            FileEntry {
                name: "Cargo.toml".into(),
                path: r"C:\Users\Ada\Documents\BalamShell\Cargo.toml".into(),
                is_dir: false,
                size: 4_820,
                modified_utc: ts - 1200,
                ext: "toml".into(),
                cloud_only: false,
                hidden: false,
            },
            FileEntry {
                name: "DESIGN.md".into(),
                path: r"C:\Users\Ada\Documents\BalamShell\DESIGN.md".into(),
                is_dir: false,
                size: 18_432,
                modified_utc: ts - 7200,
                ext: "md".into(),
                cloud_only: false,
                hidden: false,
            },
            FileEntry {
                name: "release-v0.7.zip".into(),
                path: r"C:\Users\Ada\Documents\BalamShell\release-v0.7.zip".into(),
                is_dir: false,
                size: 42_500_000,
                modified_utc: ts - 900,
                ext: "zip".into(),
                cloud_only: false,
                hidden: false,
            },
            FileEntry {
                name: "Design-Sync-OneDrive.docx".into(),
                path: r"C:\Users\Ada\Documents\BalamShell\Design-Sync-OneDrive.docx".into(),
                is_dir: false,
                size: 2_400_000,
                modified_utc: ts - 4800,
                ext: "docx".into(),
                cloud_only: true,
                hidden: false,
            },
            FileEntry {
                name: "wallpaper-prism.png".into(),
                path: r"C:\Users\Ada\Documents\BalamShell\wallpaper-prism.png".into(),
                is_dir: false,
                size: 3_180_000,
                modified_utc: ts - 14000,
                ext: "png".into(),
                cloud_only: false,
                hidden: false,
            },
            FileEntry {
                name: "ambient-loop.wav".into(),
                path: r"C:\Users\Ada\Documents\BalamShell\ambient-loop.wav".into(),
                is_dir: false,
                size: 8_900_000,
                modified_utc: ts - 22000,
                ext: "wav".into(),
                cloud_only: false,
                hidden: false,
            },
        ];

        let edit_box = TextBox::default();
        let thumbs = HashMap::new();
        let (win_w, win_h) = (1120.0f32, 680.0f32);
        let pad = 40.0f32;
        let (cw, ch) = ((win_w + pad * 2.0) as u32, (win_h + pad * 2.0) as u32);

        let st = UiState {
            pal,
            w: win_w,
            h: win_h,
            maximized: false,
            tabs: &tabs,
            view: if grid { ViewMode::Grid } else { ViewMode::Details },
            sort_col: SortColumn::Name,
            sort_dir: SortDir::Asc,
            entries: &entries,
            drives: &drives,
            folders: &folders,
            pinned: &pinned,
            show_hidden: false,
            show_preview_pane: true,
            cut_paths: &[],
            lasso: None,
            recycle_info: (14, 128 << 20),
            recycle_items: &[],
            hover: Some(ui::Hit::Entry(4)),
            edit_mode: ActiveEdit::None,
            edit_box: &edit_box,
            status_msg: "Indexed via fileindex.bin",
            thumbs: &thumbs,
        };

        let bgra = gfx.offscreen(cw, ch, 1.0, |p| {
            // Wallpaper backdrop behind window.
            if light {
                p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0xd9dee6)), (0.5, rgb(0xeef1f5)), (1.0, rgb(0xc9d0da))], true);
            } else {
                p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x132652)), (0.5, rgb(0x28568f)), (1.0, rgb(0x4b2a66))], true);
            }
            let wr = rect(pad, pad, win_w, win_h);
            paint_glass_chrome(p, pal, wr, tokens::RADIUS_XL);
            p.clip(wr);
            p.inner(wr, |p| {
                ui::paint_window(p, &st);
                if show_menu {
                    let menu = ContextMenuState {
                        x: 470.0,
                        y: 196.0,
                        target_path: Some(entries[4].path.clone()),
                        target_is_dir: false,
                        is_pinned: false,
                        is_zip: true,
                        verbs: vec![
                            StaticVerb { key_name: "VSCode".into(), label: "Open with Code".into(), command: "code.exe \"%1\"".into(), icon: None },
                            StaticVerb { key_name: "WT".into(), label: "Open in Terminal".into(), command: "wt.exe -d \"%V\"".into(), icon: None },
                        ],
                        shell_new: vec![],
                    };
                    let (mw, mh, _) = ui::menu_layout(&menu);
                    let mr = rect(menu.x, menu.y, mw, mh);
                    p.fill(mr, tokens::RADIUS_MENU, pal.solid.alpha(if pal.dark { 0.86 } else { 0.90 }));
                    paint_glass_chrome(p, pal, mr, tokens::RADIUS_MENU);
                    p.inner(mr, |p| {
                        ui::paint_context_menu(p, pal, &menu, None);
                    });
                }
                if show_qv {
                    let qv = QuickViewState {
                        entry: entries[2].clone(),
                        content: QuickContent::Text {
                            lines: vec![
                                "[workspace]".into(),
                                "resolver = \"2\"".into(),
                                "members = [\"crates/*\"]".into(),
                                "".into(),
                                "[workspace.package]".into(),
                                "version = \"0.6.9\"".into(),
                                "edition = \"2021\"".into(),
                                "license = \"GPL-3.0-only\"".into(),
                            ],
                            truncated: false,
                        },
                        scroll: 0.0,
                    };
                    let (qw, qh) = ui::quickview_size(win_w, win_h);
                    let qr = rect((win_w - qw) / 2.0, (win_h - qh) / 2.0, qw, qh);
                    p.fill(rect(0.0, 0.0, win_w, win_h), 0.0, Color::BLACK.alpha(if pal.dark { 0.36 } else { 0.18 }));
                    p.fill(qr, tokens::RADIUS_PANEL, pal.solid.alpha(if pal.dark { 0.92 } else { 0.95 }));
                    paint_glass_chrome(p, pal, qr, tokens::RADIUS_PANEL);
                    p.inner(qr, |p| {
                        ui::paint_quickview(p, pal, &qv, None, qw, qh);
                    });
                }
            });
            p.unclip();
        })?;

        os::image::save_png(Path::new(out_path), &Pixels { w: cw, h: ch, bgra })?;
        Ok(())
    }
}

fn paint_glass_chrome(p: &mut Painter, pal: Palette, r: Rect, radius: f32) {
    for i in (1..=12).rev() {
        let g = i as f32 * 1.5;
        p.fill(rect(r.x - g, r.y - g + 4.0, r.w + 2.0 * g, r.h + 2.0 * g), radius + g, Color::BLACK.alpha(if pal.dark { 0.018 } else { 0.008 }));
    }
    p.fill_gradient(r, radius, &[(0.0, pal.tint.0), (1.0, pal.tint.1)], false);
    let stops: Vec<(f32, Color)> = pal.rim_stops.iter().enumerate().map(|(i, c)| (i as f32 / 4.0, *c)).collect();
    p.stroke_gradient(r, radius, tokens::RIM_PRISM, &stops, true);
}
