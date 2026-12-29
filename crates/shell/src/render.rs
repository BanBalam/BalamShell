//! Draws any view into a file, without touching the screen: `balam-shell --render home out.png`.
//! Used to look at the interface while working on it, and for the pictures in the docs.
use crate::state::*;
use crate::ui::*;
use crate::{layout, views};
use smooth_compose::{Bitmap, Gfx, Painter};
use smooth_core::agents::{Agent, Phase};
use smooth_core::color::{rgb, Color, GlassFinish, Palette};
use smooth_core::config::{Agents, Config, Island};
use smooth_core::date::Date;
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Sky, Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::Event;
use smooth_core::release::{Note, Release, Version};
use smooth_core::removal::{Entry, Remove};
use smooth_core::stash::{Picture, Sort, StashKind};
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::tasks::Task;
use smooth_core::usage::{Plan, Window};
use smooth_core::{rect, tokens, Rect};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;

/// `what out.png [light] [en|pl|ru|…] [scale=1.5] [wall=picture.jpg] [accent=#rrggbb]`
/// With an accent the picture is used as it is, so that several views can be put back into one scene.
pub fn run(args: &[String]) -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let has = |f: &str| args.iter().any(|a| a == f);
        let val = |f: &str| args.iter().find_map(|a| a.strip_prefix(f)?.strip_prefix('='));
        smooth_core::i18n::set_language(args.iter().find(|a| smooth_core::i18n::find(a).is_some()).map_or("en", |a| a.as_str()));
        let gfx = Gfx::new()?;
        gfx.shared.set_locale(smooth_core::i18n::tag());
        let scale: f32 = val("scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let finish = if has("brutalist") {
            GlassFinish::Brutalist
        } else if has("obsidian") {
            GlassFinish::Obsidian
        } else if has("liquid") {
            GlassFinish::Liquid
        } else if has("classic-glass") {
            GlassFinish::Classic
        } else {
            GlassFinish::Prism
        };
        let mut st = demo(!has("light"), val("wall"), val("accent").and_then(Color::parse), finish);
        if let Some(t) = val("tint").and_then(|s| s.parse::<f32>().ok()) {
            st.cfg.look.tint = t.clamp(0.05, 0.95);
            let dark = st.pal.dark;
            st.pal = Palette::with_finish(dark, st.pal.accent, st.cfg.look.tint, finish);
        }
        let name = args.first().map_or("bar", |s| s.as_str());
        if name == "desktop" {
            let out = args.get(1).cloned().unwrap_or("desktop.png".into());
            let (w, h, px) = paint_desktop(&gfx, &st, scale)?;
            os::image::save_png(std::path::Path::new(&out), &Pixels { w, h, bgra: px })?;
            return Ok(());
        }
        if name == "layers" {
            let dir = std::path::PathBuf::from(args.get(1).map_or(".", |s| s.as_str()));
            let names: Vec<_> = args[2.min(args.len())..].iter().filter(|a| *a != "light" && smooth_core::i18n::find(a).is_none() && !a.contains('=')).collect();
            // Sharp enough to be seen from up close.
            crate::icons::SIZE.store(256, std::sync::atomic::Ordering::Relaxed);
            let picture = |f: &str| val(f).and_then(|p| os::image::load(p, 512).ok()).map(|p| Bitmap::new(p.w, p.h, p.bgra));
            let mut icons = std::collections::HashMap::from([("Notes".to_string(), picture("icon"))]);
            icons.insert(format!("{}{}", crate::icons::FACE, val("face").unwrap_or("")), picture("face"));
            let staged = || {
                let mut st = demo(!has("light"), None, val("accent").and_then(Color::parse), finish);
                st.notes[0].face = val("face").map(|f| smooth_core::toast::Face { path: f.into(), round: true });
                if let Some(p) = val("cover").and_then(|p| os::image::load(p, 640).ok()) {
                    let tint = smooth_core::color::accent(&p.rgba());
                    st.cover = Some((Arc::new(p.clone()), Bitmap::new(p.w, p.h, p.bgra), tint));
                }
                st
            };
            return layers(&gfx, staged, icons, &dir, &names, scale);
        }
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            std::process::exit(2);
        };
        let out = args.get(1).cloned().unwrap_or("out.png".into());
        // The first pass finds out which pictures are needed.
        for _ in 0..2 {
            gfx.shared.cut();
            let (w, h, px) = paint(&gfx, &st, &list, scale)?;
            let wanted: Vec<String> = st.wanted.borrow_mut().drain().collect();
            for k in wanted {
                let i = crate::icons::load(&k, None).map(|p| Bitmap::new(p.w, p.h, p.bgra));
                st.icons.borrow_mut().insert(k, i);
            }
            os::image::save_png(std::path::Path::new(&out), &Pixels { w, h, bgra: px })?;
        }
        for s in gfx.shared.cut() {
            eprintln!("does not fit: {s}");
        }
        Ok(())
    }
}

fn pick(st: &mut State, name: &str) -> Option<Vec<What>> {
    let page = |s: &str| Page::ALL.into_iter().find(|p| format!("{p:?}").to_lowercase() == s);
    let island = |s: &str| Island::ALL.iter().copied().find(|i| format!("{i:?}").to_lowercase() == s);
    Some(vec![match name {
        "bar" => {
            st.cfg.bar.layout = smooth_core::config::BarLayout::Hybrid;
            st.cfg.bar.order = vec![Island::Status, Island::Pill, Island::Apps];
            st.code = None;
            return Some(vec![]);
        }
        "classic" => {
            st.cfg.bar.layout = smooth_core::config::BarLayout::Classic;
            return Some(vec![]);
        }
        "home" => What::Home,
        "month" => {
            st.month = true;
            st.tab = Tab::Todo;
            What::Home
        }
        "notes" => {
            st.tab = Tab::Notes;
            What::Home
        }
        "start" => What::Start,
        "search" => {
            st.drafts.insert(Field::Search, TextBox::new("no"));
            st.field = Some(Field::Search);
            st.results = crate::search::results(st, "no");
            What::Start
        }
        "code" => What::Code,
        "emoji" => {
            st.emoji_cat = smooth_core::emoji::Category::Smileys;
            What::Emoji
        }
        "update" | "updating" | "updated" | "stuck" => {
            st.update = new_version(name != "updated");
            match name {
                "updating" => st.update.stage = Stage::Fetching(0.46),
                "stuck" => st.update.stage = Stage::Failed(tr("What arrived is not what was published").into()),
                _ => {}
            }
            What::Update
        }
        "clips" | "clips-pictures" | "clips-search" | "clips-empty" | "shot" | "pill-shot" => {
            copy(st);
            if name.ends_with("pictures") {
                st.sort = Sort::Pictures;
            }
            if name.ends_with("search") {
                st.drafts.insert(Field::Clips, TextBox::new("the"));
            }
            if name.ends_with("empty") {
                st.stash = Default::default();
            }
            st.field = Some(Field::Clips);
            st.clips = st.stash.find(st.draft(Field::Clips), st.sort);
            st.selected = st.newest();
            match name {
                "shot" => What::Shot,
                "pill-shot" => {
                    (st.track, st.code) = (None, None);
                    What::Island(Island::Pill)
                }
                _ => What::Clips,
            }
        }
        "about" => {
            st.update = new_version(true);
            What::Settings(Page::About)
        }
        "newer" => {
            st.update = new_version(true);
            What::Home
        }
        "switcher" | "switcher-carousel" => {
            st.cfg.general.switcher_style = smooth_core::config::SwitcherStyle::Carousel;
            st.selected = 2.min(st.switch.len().saturating_sub(1));
            What::Switcher
        }
        "switcher-grid" => {
            st.cfg.general.switcher_style = smooth_core::config::SwitcherStyle::Grid;
            What::Switcher
        }
        "windows" => What::Windows("Notes".into()),
        "media-preview" | "media-paused" => {
            let id = "MSEdge";
            st.players.push(os::media::Player { key: 1, app: id.into(), playing: name == "media-preview", can_play_pause: true, can_prev: true, can_next: true });
            st.owner.insert(401, id.into());
            st.wins.push(os::wins::Win { hwnd: 401, title: "Northern Lights – The Quiet Hours".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: true, monitor: 1 });
            What::Windows(id.into())
        }
        "carried" => What::Carried(61),
        "quick" => What::Quick(Quick::Main),
        "tray-quick" | "tray-pins" | "tray-bar" => {
            for (id, label) in [
                ("Microsoft.Windows.Explorer", "Explorer"),
                (r"C:\Windows\System32\notepad.exe", "Notepad"),
                (r"C:\Windows\System32\Taskmgr.exe", "Task Manager"),
                ("MSEdge", "Microsoft Edge"),
                (r"C:\Windows\System32\SnippingTool.exe", "Snipping Tool"),
                (r"C:\Windows\System32\mstsc.exe", "Remote Desktop"),
            ] {
                let Some(p) = crate::icons::load(id, None) else { continue };
                let i = st.tray.len();
                st.icons.borrow_mut().insert(format!("tray:{i}"), Some(Bitmap::new(p.w, p.h, p.bgra.clone())));
                let mut icon = os::tray::Icon::default();
                icon.tip = label.into();
                icon.pin_key = id.into();
                icon.image = Some(Arc::new(p));
                st.tray.push(icon);
                if matches!(i, 0 | 2 | 3) {
                    st.cfg.bar.toggle_tray_pin(id);
                }
            }
            match name {
                "tray-bar" => {
                    st.cfg.bar.order.retain(|i| !matches!(i, Island::Wallpaper | Island::Github | Island::Ai));
                    st.tasks.retain(|t| matches!(t.id.as_str(), "Microsoft.Windows.Explorer" | "MSEdge" | "Notes"));
                    st.code = None;
                    return Some(vec![]);
                }
                "tray-quick" => What::Quick(Quick::Main),
                _ => What::Quick(Quick::Tray),
            }
        }
        "wifi" | "wifi-refreshing" => {
            st.net.scanning = name == "wifi-refreshing";
            What::Quick(Quick::Wifi)
        }
        "bluetooth" => What::Quick(Quick::Bluetooth),
        "mixer" | "mixer-empty" => {
            st.mixer = true;
            if name == "mixer-empty" {
                st.sound.sessions.clear();
            }
            What::Quick(Quick::Main)
        }
        "sound" => What::Quick(Quick::Sound),
        "power" => What::Quick(Quick::Power),
        "weather" => What::Weather,
        "panel-downloads" => {
            demo_downloads(st);
            What::Widget(Island::Downloads)
        }
        "panel-call" => {
            demo_call(st);
            What::Widget(Island::Call)
        }
        "menu" => What::Menu(Menu::App("Notes".into())),
        "menu-desktop" => What::Menu(Menu::Desktop),
        "menu-file" => What::Menu(Menu::File(r"C:\Users\Ada\Documents\Project\report.pdf".into())),
        "menu-start" => What::Menu(Menu::StartApp("Notes".into())),
        "menu-language" => What::Menu(Menu::Language),
        "menu-uninstall" => What::Menu(Menu::Uninstall("Notes".into())),
        "tip" => What::Tip("Visual Studio Code".into()),
        "welcome0" => What::Welcome(0),
        "welcome1" => What::Welcome(1),
        "welcome2" => What::Welcome(2),
        _ => match name.split_once('-') {
            Some(("settings", p)) => What::Settings(page(p)?),
            Some(("widget", i)) => What::Widget(island(i)?),
            Some(("pill", mode)) => {
                if mode != "music" {
                    st.track = None;
                }
                let soon = Instant::now() + Duration::from_secs(60);
                match mode {
                    "toast" => st.toast = st.notes.first().map(|n| Toast { note: n.clone(), until: soon, to: To::Sender }),
                    "agent" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Question)]),
                    "agents" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Working), agent("Release notes", Phase::Working)]),
                    "code" => {}
                    "downloads" => {
                        demo_downloads(st);
                        st.cfg.bar.downloads_island = smooth_core::config::ReactivePlacement::Notch;
                    }
                    "call" => {
                        demo_call(st);
                        st.cfg.bar.call_island = smooth_core::config::ReactivePlacement::Notch;
                    }
                    "volume" => st.volume_until = Some(soon),
                    "app-volume" => {
                        st.app_volume = Some(AppVolume { app_id: "MSEdge".into(), exe: r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe".into(), volume: 0.68, until: soon });
                    }
                    "timer" => st.timer = Some(Timer { total: 1500, ends: Instant::now() + Duration::from_secs(292), paused: None, focus: true }),
                    "stopwatch" => st.stopwatch = Some(Stopwatch { started: Instant::now(), accumulated: Duration::from_secs(1122), running: false }),
                    "idle" => {
                        st.events.clear();
                        st.own.clear();
                        st.agents = None;
                    }
                    _ => {}
                }
                st.cfg.alerts.agents = Agents::All;
                if mode != "code" {
                    st.code = None;
                }
                if mode == "next" {
                    st.events[0].start = st.now + 720;
                }
                What::Island(Island::Pill)
            }
            _ => return None,
        },
    }])
}

/// Somebody has been copying for a while; the pictures are the ones Windows comes with.
fn copy(st: &mut State) {
    let utc = os::util::now();
    let mut put = |k, ago, p| {
        st.stash.push(k, utc - ago, p);
    };
    let mut at = 86400 * 3;
    for (i, name) in [
        "Screen\\img105",
        "Wallpaper\\ThemeB\\img25",
        "Wallpaper\\ThemeC\\img30",
        "Screen\\img104",
        "Wallpaper\\ThemeD\\img33",
        "Wallpaper\\ThemeA\\img21",
        "Wallpaper\\Windows\\img19",
        "Screen\\img101",
    ]
    .into_iter()
    .enumerate()
    {
        let path = format!("C:\\Windows\\Web\\{name}.jpg");
        if let Ok(Pixels { w, h, .. }) = os::image::load(&path, 4096) {
            let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
            put(StashKind::Image(path), at, Some(Picture { w, h, bytes, shot: i % 2 == 1 }));
            at /= 3;
        }
    }
    put(StashKind::Text("#2f7cf6".into()), 400, None);
    put(
        StashKind::Text("The harbour office opens at eight. Bring the blue folder and both sets of keys, and ask for the tide table at the desk.\n\nThe boat leaves from the second pier.".into()),
        200,
        None,
    );
    put(StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), r"C:\Windows\win.ini".into()]), 120, None);
    put(StashKind::Text("https://www.rust-lang.org/learn".into()), 50, None);
    if let Some(i) = st.stash.items.iter().find(|i| i.shot()) {
        st.shot = Some(Shot { id: i.id, until: Instant::now() + Duration::from_secs(60), away: false });
    }
}

/// The parts of views, each in a file of its own and without the glass, for putting them together elsewhere.
/// `layers.json` says where everything goes. A view can have a value: `pill-volume:0.4`, `search:timer 10`.
fn layers(gfx: &Rc<Gfx>, demo: impl Fn() -> State, mut icons: std::collections::HashMap<String, Option<Rc<Bitmap>>>, dir: &std::path::Path, names: &[&String], scale: f32) -> Result<()> {
    let _ = std::fs::create_dir_all(dir);
    let sh = &gfx.shared;
    let four = |r: Rect| serde_json::json!([r.x, r.y, r.w, r.h]);
    let hex = |c: Color| serde_json::json!([c.r, c.g, c.b, c.a]);
    let mut all = serde_json::Map::new();
    for (n, full) in names.iter().enumerate() {
        let (name, value) = full.split_once(':').unwrap_or((full, ""));
        let mut st = demo();
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            continue;
        };
        let number = value.parse::<f32>().ok();
        match (name, number) {
            ("pill-volume", Some(v)) => st.sound.volume = v,
            ("pill-timer", Some(v)) => st.timer = Some(Timer { total: 600, ends: Instant::now(), paused: None, focus: false }).map(|t| Timer { ends: t.ends + Duration::from_secs_f32(v), ..t }),
            ("switcher", Some(v)) => {
                st.selected = v as usize;
                st.switch.truncate(6);
            }
            ("search", _) if !value.is_empty() => {
                st.drafts.insert(Field::Search, TextBox::new(value));
                st.results = crate::search::results(&st, value);
                st.selected = 0;
            }
            _ => {}
        }
        let mut ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let whole = list.is_empty();
        let parts: Vec<(What, Rect)> = if whole {
            layout::islands(&st, sh, &mut ctx, None).into_iter().map(|(i, r)| (What::Island(i), r)).collect()
        } else {
            let s = views::size(&st, sh, ctx, &list[0]);
            vec![(list[0].clone(), rect(0.0, 0.0, s.0, s.1))]
        };
        for (what, r) in parts {
            let key = match &what {
                What::Island(i) if whole => format!("{full}/{}", format!("{i:?}").to_lowercase()),
                _ => full.to_string(),
            };
            let file = |k: &str| format!("{n}{}{k}.png", if whole { key.rsplit('/').next().unwrap_or("") } else { "" });
            let mut out = Out::default();
            // Twice: the first time finds out which pictures are needed.
            for _ in 0..2 {
                st.icons.borrow_mut().extend(icons.clone());
                let (w, h) = ((r.w * scale).ceil() as u32, (r.h * scale).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale, |p| {
                    p.inner(rect(0.0, 0.0, r.w, r.h), |p| {
                        let mut ui = Ui::new(p, &st, ctx);
                        views::draw(&mut ui, &what);
                        out = ui.out;
                    });
                    if let Some((a, h)) = out.body {
                        p.clip(a);
                        p.inner(rect(a.x, a.y, a.w, h), |p| views::body(&mut Ui::new(p, &st, ctx), &what));
                        p.unclip();
                    }
                })?;
                os::image::save_png(&dir.join(file("")), &Pixels { w, h, bgra })?;
                for k in st.wanted.borrow_mut().drain() {
                    icons.entry(k.clone()).or_insert_with(|| crate::icons::load(&k, None).map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                }
            }
            let mut sprites = vec![];
            for (i, s) in out.sprites.iter().enumerate() {
                let (w, h) = ((s.r.w * scale * 1.5).ceil() as u32, (s.r.h * scale * 1.5).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale * 1.5, |p| draw_sprite(p, &st.pal, &s.draw, p.area()))?;
                let name = file(&format!("-{i}"));
                os::image::save_png(&dir.join(&name), &Pixels { w, h, bgra })?;
                sprites.push(serde_json::json!({ "key": s.key, "at": four(s.r), "file": name }));
            }
            let view = serde_json::json!({
                "file": file(""), "at": four(r), "radius": views::radius(&what, r.h), "sprites": sprites,
                "ring": out.ring.map(|(r, q)| serde_json::json!([r.x, r.y, r.w, r.h, q])),
                "wave": out.wave.map(|(r, c)| serde_json::json!({ "at": four(r), "colour": hex(c) })),
                "caret": out.caret.map(four),
                "windows": out.thumbs.iter().map(|t| serde_json::json!({ "id": t.source, "at": four(t.rect), "opacity": t.opacity })).collect::<Vec<_>>(),
                "spots": out.spots.iter().map(|s| serde_json::json!({ "name": s.label, "at": four(s.r) })).collect::<Vec<_>>(),
            });
            all.insert(key, view);
        }
        let p = &st.pal;
        all.insert("palette".into(), serde_json::json!({ "accent": hex(p.accent), "text": hex(p.text), "dim": hex(p.dim), "rim": hex(p.rim), "top": hex(p.tint.0), "bottom": hex(p.tint.1) }));
    }
    let _ = std::fs::write(dir.join("layers.json"), serde_json::Value::Object(all).to_string());
    Ok(())
}

fn new_version(newer: bool) -> Update {
    let own = Version::own();
    let item = |t: &str| Note::Item(t.into());
    let notes = vec![
        Note::Head("New".into()),
        item("Balam Shell updates itself: the pill tells when there is a new version, one click brings it."),
        item("Windows can be moved to another screen by dragging their preview."),
        Note::Head("Better".into()),
        item("Alt+Tab lays windows out wider than tall."),
        item("Notifications show the picture of whoever wrote."),
    ];
    let version = if newer { Version(own.0, own.1 + 1, 0) } else { own };
    let release = Release { version, notes, url: String::new(), api: String::new(), size: 1, sum: String::new(), page: String::new(), is_bundle: true, is_staging: false };
    Update { release: Some(release), stage: Stage::Rest, looked: Some(Date::new(2026, 5, 14).at(16 * 60)), installed_staging_sum: String::new() }
}

fn agent(title: &str, phase: Phase) -> Agent {
    Agent { id: title.into(), title: title.into(), project: "Notes".into(), run: String::new(), phase }
}

fn demo_downloads(st: &mut State) {
    use smooth_core::activity::{Source, Transfer};
    st.downloads = vec![
        Transfer {
            id: "dl:field-recording.zip".into(),
            title: "field-recording.zip".into(),
            source: Source::Edge,
            done: 294 * 1024 * 1024,
            total: Some(1_288_490_188),
            speed_bps: 50.0 * 1024.0 * 1024.0,
            progress: None,
            updated_ms: 1000,
        },
        Transfer {
            id: "steam:620".into(),
            title: "Puzzle game".into(),
            source: Source::Steam,
            done: 400 * 1024 * 1024,
            total: Some(1_000 * 1024 * 1024),
            speed_bps: 34.0 * 1024.0 * 1024.0,
            progress: None,
            updated_ms: 1000,
        },
    ];
}

fn demo_call(st: &mut State) {
    let now = os::util::now();
    st.sound.call =
        Some(os::audio::CallSession { exe: r"C:\Users\Ada\AppData\Local\Discord\Discord.exe".into(), name: "Discord".into(), pid: 4242, app_muted: false, started_at: now - (12 * 60 + 34) });
    st.sound.meters = (0.58, 0.42);
    st.sound.mic_muted = false;
}

fn glass(p: &mut Painter, st: &State, r: Rect, radius: f32) {
    match st.pal.finish {
        GlassFinish::Brutalist => {
            // Hard-offset solid ink Neo-Brutalist block shadow.
            // In live composition, HostBackdropBrush is opaque over the shadow; mask the interior here too.
            let off = tokens::BRUTALIST_SHADOW_OFFSET;
            p.fill(rect(r.x + off, r.y + off, r.w, r.h), radius, st.pal.ink.alpha(0.95));
            p.fill(r, radius, st.pal.solid.alpha(0.92));
            p.fill_gradient(r, radius, &[(0.0, st.pal.tint.0), (1.0, st.pal.tint.1)], false);
            p.stroke(r, radius, tokens::RIM_BRUTALIST, st.pal.rim);
        }
        GlassFinish::Prism => {
            for i in (1..=14).rev() {
                let g = i as f32 * 1.6;
                p.fill(rect(r.x - g, r.y - g + 5.0, r.w + 2.0 * g, r.h + 2.0 * g), radius + g, Color::BLACK.alpha(if st.pal.dark { 0.018 } else { 0.008 }));
            }
            // Frosted crystal body + specular catch-light + diagonal 5-stop dichroic prism rim stroke (zero interior bleed).
            p.fill_gradient(r, radius, &[(0.0, st.pal.tint.0), (1.0, st.pal.tint.1)], false);
            if st.pal.specular.a > 0.0 {
                p.fill_gradient(r, radius, &[(0.0, st.pal.specular), (0.14, st.pal.specular.alpha(st.pal.specular.a * 0.24)), (0.30, st.pal.specular.alpha(0.0))], false);
            }
            let stops: Vec<(f32, Color)> = st.pal.rim_stops.iter().enumerate().map(|(i, c)| (i as f32 / 4.0, *c)).collect();
            p.stroke_gradient(r, radius, tokens::RIM_PRISM, &stops, true);
        }
        GlassFinish::Obsidian => {
            for i in (1..=14).rev() {
                let g = i as f32 * 1.6;
                p.fill(rect(r.x - g, r.y - g + 5.0, r.w + 2.0 * g, r.h + 2.0 * g), radius + g, Color::BLACK.alpha(0.020));
            }
            p.fill(r, radius, st.pal.solid);
            p.fill_gradient(r, radius, &[(0.0, st.pal.tint.0), (1.0, st.pal.tint.1)], false);
            if st.pal.specular.a > 0.0 {
                p.fill_gradient(r, radius, &[(0.0, st.pal.specular), (0.14, st.pal.specular.alpha(0.0))], false);
            }
            p.stroke(r, radius, tokens::RIM_CLASSIC, st.pal.rim);
        }
        GlassFinish::Liquid | GlassFinish::Classic => {
            for i in (1..=14).rev() {
                let g = i as f32 * 1.6;
                p.fill(rect(r.x - g, r.y - g + 5.0, r.w + 2.0 * g, r.h + 2.0 * g), radius + g, Color::BLACK.alpha(if st.pal.dark { 0.018 } else { 0.007 }));
            }
            p.fill_gradient(r, radius, &[(0.0, st.pal.tint.0), (1.0, st.pal.tint.1)], false);
            if st.pal.specular.a > 0.0 {
                p.fill_gradient(r, radius, &[(0.0, st.pal.specular), (0.12, st.pal.specular.alpha(st.pal.specular.a * 0.22)), (0.28, st.pal.specular.alpha(0.0))], false);
            }
            let w = if st.pal.finish == GlassFinish::Liquid { tokens::RIM_LIQUID } else { tokens::RIM_CLASSIC };
            p.stroke(r, radius, w, st.pal.rim);
        }
    }
}

/// One view the way the compositor would show it.
pub fn view(p: &mut Painter, st: &State, ctx: Ctx, w: &What, r: Rect) -> Out {
    let mut out = Out::default();
    p.inner(r, |p| {
        let mut ui = Ui::new(p, st, ctx);
        views::draw(&mut ui, w);
        out = ui.out;
        if let Some((r, q)) = out.ring {
            p.stroke(r, q, 2.0, st.pal.accent);
        }
        for s in &out.sprites {
            draw_sprite(p, &st.pal, &s.draw, s.r);
        }
        if let Some((r, c)) = out.wave {
            for i in 0..5 {
                let h = r.h * [0.45, 0.8, 1.0, 0.6, 0.3][i];
                let bar_col = if st.pal.finish == GlassFinish::Brutalist { st.pal.accent } else { c };
                p.fill(rect(r.x + i as f32 * 5.6, r.cy() - h / 2.0, 3.4, h), 1.7, bar_col);
            }
        }
        if let Some((r, t, s)) = &out.marquee {
            p.text(t, *r, *s);
        }
        if let Some(r) = out.caret {
            p.fill(r, 0.8, st.pal.accent);
        }
        for t in &out.thumbs {
            let top = if t.opacity >= 0.95 { rgb(0x323d60) } else { rgb(0x232a42) };
            let bot = if t.opacity >= 0.95 { rgb(0x141826) } else { rgb(0x0d101b) };
            p.fill_gradient(t.rect, 9.0, &[(0.0, top), (1.0, bot)], false);
            if t.opacity < 0.99 {
                p.fill(t.rect, 9.0, Color::BLACK.alpha((1.0 - t.opacity) * 0.72));
            }
            p.stroke(t.rect, 9.0, 1.0, if t.opacity >= 0.95 { st.pal.rim } else { st.pal.line });
        }
        if let Some((r, h)) = out.body {
            p.clip(r);
            p.inner(rect(r.x, r.y, r.w, h), |p| {
                let mut ui = Ui::new(p, st, ctx);
                views::body(&mut ui, w);
                let o = ui.out;
                if let Some((r, q)) = o.ring {
                    p.stroke(r, q, 2.0, st.pal.accent);
                }
                if let Some(c) = o.caret {
                    p.fill(c, 0.8, st.pal.accent);
                }
            });
            p.unclip();
        }
    });
    out
}
fn paint_desktop(gfx: &Rc<Gfx>, st: &State, scale: f32) -> Result<(u32, u32, Vec<u8>)> {
    use smooth_core::desktop::{DesktopEntry, DesktopLayout, EntryKind, GridPos, RECYCLE_BIN_ID};
    let (w, h) = (1920.0f32, 1080.0f32);
    let mut layout = DesktopLayout::default();
    let key = DesktopLayout::monitor_key(0, 0, 1920, 1080);
    let mut positions = std::collections::HashMap::new();
    positions.insert(RECYCLE_BIN_ID.to_string(), GridPos { col: 0, row: 0 });
    positions.insert("projects".to_string(), GridPos { col: 0, row: 1 });
    positions.insert("report.pdf".to_string(), GridPos { col: 0, row: 2 });
    positions.insert("notes-cloud.docx".to_string(), GridPos { col: 0, row: 3 });
    positions.insert("balam-notes.lnk".to_string(), GridPos { col: 1, row: 0 });
    layout.monitors.insert(key.clone(), positions);

    let entries = vec![
        DesktopEntry { id: RECYCLE_BIN_ID.into(), name: tr("Recycle Bin").into(), path: String::new(), kind: EntryKind::RecycleBin { full: true }, size_bytes: 0, modified_utc: 0, cloud_only: false },
        DesktopEntry { id: "projects".into(), name: "Projects".into(), path: String::new(), kind: EntryKind::Folder, size_bytes: 0, modified_utc: 200, cloud_only: false },
        DesktopEntry { id: "report.pdf".into(), name: "Q4-report.pdf".into(), path: String::new(), kind: EntryKind::File, size_bytes: 4096, modified_utc: 150, cloud_only: false },
        DesktopEntry { id: "notes-cloud.docx".into(), name: "Design-Sync.docx".into(), path: String::new(), kind: EntryKind::File, size_bytes: 12000, modified_utc: 180, cloud_only: true },
        DesktopEntry { id: "balam-notes.lnk".into(), name: "Balam Notes".into(), path: String::new(), kind: EntryKind::Shortcut, size_bytes: 1024, modified_utc: 190, cloud_only: false },
    ];
    let mut selected = std::collections::HashSet::new();
    selected.insert("projects".into());
    let area = views::desktop::icon_area(w, h);
    let args = views::desktop::PaintArgs {
        wallpaper: st.wallpaper.as_ref(),
        area,
        layout: &layout,
        monitor_key: &key,
        entries: &entries,
        selected: &selected,
        hovered: Some(2),
        lasso: None,
        drag_target: None,
        renaming: None,
    };
    let sh = &gfx.shared;
    let mut ctx = Ctx { apps: 10, monitor: 1, w, h };
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
    let px = gfx.offscreen(pw, ph, scale, |p| {
        views::desktop::draw(p, st, &args);
        let all = crate::layout::islands(st, sh, &mut ctx, None);
        for (i, r) in all {
            let what = What::Island(i);
            glass(p, st, r, views::radius(&what, r.h));
            view(p, st, ctx, &what, r);
        }
        // Also render the circular Desktop context menu to verify visual harmony on the desktop canvas.
        let menu = What::Menu(Menu::Desktop);
        let ms = views::size(st, sh, ctx, &menu);
        let mr = rect(420.0, 220.0, ms.0, ms.1);
        glass(p, st, mr, views::radius(&menu, mr.h));
        view(p, st, ctx, &menu, mr);
    })?;
    Ok((pw, ph, px))
}

fn paint(gfx: &Rc<Gfx>, st: &State, list: &[What], scale: f32) -> Result<(u32, u32, Vec<u8>)> {
    let sh = &gfx.shared;
    let mut ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    let hybrid_full = list.is_empty() && st.cfg.bar.layout == smooth_core::config::BarLayout::Hybrid;
    let (w, h) = match list.first() {
        None if hybrid_full => (1920.0, 1080.0),
        None => (1920.0, 130.0),
        Some(x) => {
            let s = views::size(st, sh, ctx, x);
            (s.0 + 80.0, s.1 + 80.0)
        }
    };
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
    let px = gfx.offscreen(pw, ph, scale, |p| {
        match &st.wallpaper {
            Some(b) => p.image(b, p.area(), 0.0, 1.0),
            None if st.pal.finish == GlassFinish::Brutalist && !st.pal.dark => p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0xd4e2ff)), (0.55, rgb(0xe9eef9)), (1.0, rgb(0xf4f0c8))], true),
            None if !st.pal.dark => p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0xd9dee6)), (0.5, rgb(0xeef1f5)), (1.0, rgb(0xc9d0da))], true),
            None => p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x132652)), (0.5, rgb(0x28568f)), (1.0, rgb(0x4b2a66))], true),
        }
        match list.first() {
            None => {
                let all = layout::islands(st, sh, &mut ctx, None);
                let dy = if hybrid_full { 0.0 } else { h - ctx.h };
                for (i, r) in all {
                    let r = r.offset(0.0, dy);
                    let what = What::Island(i);
                    glass(p, st, r, views::radius(&what, r.h));
                    view(p, st, ctx, &what, r);
                }
            }
            Some(x) => {
                let r = rect(40.0, 40.0, w - 80.0, h - 80.0);
                glass(p, st, r, views::radius(x, r.h));
                view(p, st, ctx, x, r);
            }
        }
    })?;
    Ok((pw, ph, px))
}

/// A made-up day, so that every view has something to show.
fn demo(dark: bool, wall: Option<&str>, accent: Option<Color>, finish: GlassFinish) -> State {
    let mut cfg = Config::default();
    cfg.look.finish = finish;
    cfg.general.name = "Ada".into();
    cfg.bar.order = vec![Island::Wallpaper, Island::Github, Island::Cpu, Island::Memory, Island::Status, Island::Pill, Island::Apps, Island::Ai, Island::Disk, Island::ShowDesktop];
    cfg.weather.town = Some(Town { name: "Kraków".into(), region: "Małopolskie, Polska".into(), lat: 50.0, lon: 20.0 });
    cfg.feeds.github = "ada".into();
    cfg.bar.hidden_apps = vec!["Hidden".into()];
    let mut st = State::new(cfg, os::util::SystemLook { dark, transparency: true, animations: true, h24: true, language: "en", accent: None });
    let day = Date::new(2026, 5, 14);
    (st.now, st.day) = (day.at(16 * 60 + 29), day);
    st.user = "Ada Nowak".into();
    let picture = match wall {
        Some(f) => os::image::load(f, if accent.is_some() { 4096 } else { 480 }).ok(),
        None => None,
    };
    if let (None, Some(a)) = (&picture, accent) {
        st.accent = a;
        st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
    }
    if let Some(mut p) = picture {
        match accent {
            Some(a) => {
                st.accent = a;
                st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
            }
            None => {
                st.accent = smooth_core::color::accent(&p.rgba()).unwrap_or(st.accent);
                p.blur(9);
            }
        }
        st.wallpaper = Some(Bitmap::new(p.w, p.h, p.bgra));
    }
    st.keyboard_layout = ("ESP".into(), "INTL".into());
    st.pal = Palette::with_finish(dark, st.accent, st.cfg.look.tint, finish);
    let app = |id: &str, name: &str, t: &str| os::apps::App { id: id.into(), name: name.into(), target: t.into(), ..Default::default() };
    st.apps = vec![
        app("Microsoft.Windows.Explorer", "Explorer", ""),
        app("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Notepad", ""),
        app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "Calculator", ""),
        app("Microsoft.Paint_8wekyb3d8bbwe!App", "Paint", ""),
        app("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Terminal", ""),
        app("MSEdge", "Microsoft Edge", ""),
        app("Notes", "Notes", ""),
        app("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", "Settings", ""),
    ];
    let notes = &mut st.apps[6];
    (notes.target, notes.remove) = (r"C:\Program Files\Notes\notes.exe".into(), Remove::Entry(Entry { name: "Notes".into(), ..Default::default() }));
    let ids: Vec<String> = st.apps.iter().map(|a| a.id.clone()).collect();
    st.taskbar_pins = ids[..5].to_vec();
    st.tasks = ids
        .iter()
        .enumerate()
        .map(|(i, id)| Task { id: id.clone(), windows: if i % 2 == 0 { (0..1 + i as isize / 3).map(|k| (i * 10) as isize + k + 1).collect() } else { vec![] }, pinned: i < 5 })
        .collect();
    for t in &st.tasks {
        for w in &t.windows {
            st.owner.insert(*w, t.id.clone());
            let title = match w {
                1 => "Pictures",
                21 => "Calculator",
                41 => "cargo build",
                42 => "~/projects",
                61 => "Packing list",
                62 => "Recipes",
                _ => "Ideas for the garden",
            };
            st.wins.push(os::wins::Win { hwnd: *w, title: title.into(), aumid: t.id.clone(), exe: String::new(), pid: 1, minimized: w % 4 == 3, monitor: 1 });
        }
    }
    st.active = 21;
    st.attention.insert(61);
    st.switch = st.wins.iter().map(|w| w.hwnd).collect();
    st.selected = 1;
    let mut cover = vec![];
    for y in 0..96u32 {
        for x in 0..96u32 {
            let d = ((x as f32 - 60.0).hypot(y as f32 - 38.0) / 26.0).min(1.0);
            cover.extend_from_slice(&[(150.0 - 70.0 * d) as u8, (120.0 + 60.0 * (1.0 - d)) as u8, (240.0 - 60.0 * d - y as f32 * 0.6) as u8, 255]);
        }
    }
    let cover = Arc::new(Pixels { w: 96, h: 96, bgra: cover });
    let tint = smooth_core::color::accent(&cover.rgba());
    st.cover = Some((cover.clone(), Bitmap::new(96, 96, cover.bgra.clone()), tint));
    st.track = Some(os::media::Track {
        app: "MSEdge".into(),
        title: "Northern Lights".into(),
        artist: "The Quiet Hours".into(),
        cover: Some(cover),
        playing: true,
        position: 83.0,
        duration: 214.0,
        at: Instant::now(),
        can_next: true,
        can_prev: true,
        can_seek: true,
        sources: 2,
    });
    let dev = |id: &str, name: &str, h| os::audio::Device { id: id.into(), name: name.into(), headphones: h };
    let ses = |exe: &str, volume, muted| os::audio::Session { exe: exe.into(), volume, muted, playing: true };
    st.sound = os::audio::Sound {
        volume: 0.62,
        muted: false,
        device: "a".into(),
        devices: vec![dev("a", "Headphones", true), dev("b", "Desk speakers", false)],
        input_device: "m1".into(),
        inputs: vec![dev("m1", "USB Microphone", false), dev("m2", "Headset Mic", true)],
        mic_muted: false,
        sessions: vec![ses(r"C:\Windows\explorer.exe", 0.8, false), ses(r"C:\Windows\notepad.exe", 0.4, true), ses("", 0.5, false)],
        call: None,
        meters: (0.0, 0.0),
    };
    let wifi = |s: &str, signal, secure, known, connected| os::net::Wifi { ssid: s.into(), signal, secure, known, connected, profile: String::new() };
    let bt = |n: &str, connected, battery| os::net::Bluetooth { name: n.into(), connected, battery };
    st.net = os::net::Net {
        online: true,
        name: "Lighthouse".into(),
        wireless: true,
        bars: 3,
        wifi: Some(true),
        scanning: false,
        bluetooth: Some(true),
        networks: vec![wifi("Lighthouse", 90, true, true, true), wifi("Harbour Guest", 70, false, false, false), wifi("Library", 40, true, false, false)],
        blocked: false,
        failed: Some("Harbour Guest".into()),
        devices: vec![bt("Headphones", true, Some(80)), bt("Keyboard", false, None)],
        ..Default::default()
    };
    st.wifi_ask = Some("Library".into());
    st.battery = Some(os::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: Some(312) });
    st.screens = vec![os::power::Screen { monitor: 1, level: 0.7 }];
    st.mode = Some(os::power::Mode::Balanced);
    st.plans = vec![os::power::Plan { id: 1, name: "Balanced".into(), active: true }, os::power::Plan { id: 2, name: "High performance".into(), active: false }];
    const GB: u64 = 1 << 30;
    let disk = |letter, label: &str, free, total, busy| os::stats::Disk { letter, label: label.into(), free: free * GB, total: total * GB, busy };
    st.stats = os::stats::Stats { cpu: 0.41, mem_used: 27 * GB, mem_total: 32 * GB, disks: vec![disk('C', "", 296, 953, 0.23), disk('D', "Games", 120, 1862, 0.04)], down: 1.4e6, up: 9.2e4 };
    st.cpu = (0..60).map(|i| 0.25 + 0.2 * (i as f32 * 0.35).sin().abs() + if i % 13 == 0 { 0.25 } else { 0.0 }).collect();
    st.traffic = (0..60).map(|i| (6e5 + 5e5 * (i as f32 * 0.3).sin(), 1e5 + 8e4 * (i as f32 * 0.5).cos())).collect();
    st.top = [
        (r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe", 0.14, 1480),
        (r"C:\Users\Ada\AppData\Local\Discord\app-1.0\Discord.exe", 0.08, 640),
        (r"C:\Users\Ada\AppData\Local\Programs\Microsoft VS Code\Code.exe", 0.07, 520),
        (r"C:\ProgramData\Microsoft\Windows Defender\Platform\MsMpEng.exe", 0.03, 310),
        (r"C:\Windows\System32\dwm.exe", 0.04, 240),
        (r"C:\Windows\explorer.exe", 0.02, 195),
        (r"C:\Program Files (x86)\Steam\bin\cef\steamwebhelper.exe", 0.02, 180),
        (r"C:\Program Files\obs-studio\bin\64bit\obs64.exe", 0.01, 145),
        (r"C:\Windows\System32\notepad.exe", 0.01, 68),
        (r"C:\Windows\System32\WindowsTerminal.exe", 0.01, 54),
    ]
    .iter()
    .map(|p| os::stats::Process { exe: p.0.into(), cpu: p.1, memory: p.2 << 20 })
    .collect();
    st.cfg.general.emoji_recents = vec!["🔥".into(), "🚀".into(), "😂".into(), "👍".into(), "❤️".into(), "✨".into(), "🎯".into(), "✅".into()];
    st.diet_status = os::diet::DietStatus {
        wsearch_disabled: false,
        widgets_disabled: true,
        cross_device_disabled: true,
        edge_autolaunch_blocked: true,
        ai_workloads_installed: true,
        ai_workloads_disabled: true,
        pc_manager_installed: true,
        pc_manager_disabled: true,
        ..Default::default()
    };
    let utc = os::util::now();
    let note = |id, app: &str, aumid: &str, title: &str, body: &str, ago| os::notify::Note {
        id,
        app: app.into(),
        aumid: aumid.into(),
        title: title.into(),
        body: body.into(),
        at: utc - ago,
        face: None,
        link: None,
    };
    st.notes = vec![
        note(1, "Mail", "MSEdge", "Olek Kowal", "Are we still on for tomorrow? I can bring the prints.", 240),
        note(2, "Calendar", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Design review", "Starts in 15 minutes in the small room", 3000),
    ];
    st.code = Some(Code { digits: "482913".into(), from: "Messages".into(), copied: false, until: Instant::now() + Duration::from_secs(60) });
    for (t, k) in [
        (500, StashKind::Text("https://www.rust-lang.org/learn".into())),
        (90, StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), "b".into()])),
        (40, StashKind::Text("Meet at the north entrance, 13:00".into())),
        (5, StashKind::Code { code: "482913".into(), from: "Messages".into() }),
    ] {
        st.stash.push(k, utc - t, None);
    }
    st.stash.items[1].pinned = true;
    st.todos = [("Send the invoice", false), ("Water the plants", false), ("Book train tickets", true)].iter().map(|t| Todo { text: t.0.into(), done: t.1, day }).collect();
    let ev = |t: &str, place: &str, d: i64, m: i64, len: i64| Event { title: t.into(), place: place.into(), start: day.add(d).at(m), end: day.add(d).at(m + len), all_day: false };
    st.events = vec![ev("Design review", "Small room", 0, 990, 45), ev("Dinner with Ola", "", 0, 1140, 90), ev("Dentist", "", 2, 600, 30), ev("Release day", "", 4, 540, 60)];
    st.own = vec![OwnEvent { title: "Call the bank".into(), start: day.at(17 * 60 + 30) }];
    st.weather = Some(Weather {
        temp: 17.0,
        feels: 15.4,
        wind: 14.0,
        humidity: 62.0,
        sky: Sky::Partly,
        day: true,
        hours: (0..24).map(|i| (((16 + i) % 24) as u8, 17.0 - i as f32 * 0.4, if i % 5 == 3 { Sky::Rain } else { Sky::Partly }, i as f32 * 7.0 % 60.0)).collect(),
        days: (0..7).map(|i| (day.add(i), 6.0 + i as f32, 15.0 + (i % 3) as f32 * 2.0, [Sky::Partly, Sky::Rain, Sky::Clear][i as usize % 3])).collect(),
    });
    let win = |label: &str, used, left, length| Window { label: label.into(), used, resets_at: utc + left, length };
    let plan = |id: &str, name: &str, maker: &str, windows, ago| Plan { id: id.into(), name: name.into(), maker: maker.into(), windows, seen: utc - ago, spare: 0 };
    st.accounts = vec![
        plan("claude", "Claude", "Claude", vec![win("", 58.0, 7200, 18000), win("", 34.0, 4 * 86400, 7 * 86400)], 0),
        plan("codex", "Codex", "Codex", vec![win("", 81.0, 9000, 18000), win("", 61.0, 2 * 86400, 7 * 86400)], 4000),
    ];
    st.found = crate::jobs::Found { t3: Some(2), claude: true, ..Default::default() };
    st.system_status = os::backup::SystemStatus {
        true_shell: false,
        boot_exe_present: true,
        windows_build: "10.0.26100.3476".into(),
        backup_exists: true,
        rescue_exists: true,
        restore_point_status: Some("created".into()),
    };
    st.startup_entries = vec![
        smooth_core::boot::StartupEntry {
            name: "Discord".into(),
            command: r"C:\Users\Ada\AppData\Local\Discord\Update.exe".into(),
            source: smooth_core::boot::StartupSource::HkcuRun,
            windows_enabled: true,
            source_enabled: true,
        },
        smooth_core::boot::StartupEntry {
            name: "MicrosoftEdgeAutoLaunch_ABC123".into(),
            command: r#""C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe" --no-startup-window"#.into(),
            source: smooth_core::boot::StartupSource::HkcuRun,
            windows_enabled: false,
            source_enabled: false,
        },
        smooth_core::boot::StartupEntry {
            name: "Steam".into(),
            command: r"C:\Program Files (x86)\Steam\steam.exe -silent".into(),
            source: smooth_core::boot::StartupSource::HkcuRun,
            windows_enabled: false,
            source_enabled: false,
        },
    ];
    st.startup_cfg.set_rule("Discord", smooth_core::boot::StartupRule::Delay(10));
    st.github = (0..200).map(|i| (day.add(i - 199), [0, 2, 1, 3, 4, 0, 1][(i * i) as usize % 7], (i * i) as u32 % 7 * 2)).map(|(d, l, n)| (d, l, if l == 0 { 0 } else { n.max(1) })).collect();
    for d in 0..7 {
        for (i, a) in ids.iter().enumerate().take(5) {
            st.screen.add(day.add(-d), a, 900 * (5 - i as i64) + d * 700);
        }
    }
    st.recent = vec![("notepad.exe".into(), r"C:\Windows\notepad.exe".into()), ("win.ini".into(), r"C:\Windows\win.ini".into())];
    st.wallpapers = os::wallpaper::choices(12);
    st.towns = vec![];
    st
}
