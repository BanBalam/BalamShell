//! Liquid Glass Setup Wizard UI (`580×508`), bilingual (`es`/`en`), reusing `smooth_compose::Painter`
//! and `smooth_core::tokens`.
use crate::installer::InstallOptions;
use smooth_compose::{Align, Painter, TextStyle};
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::{rect, tokens, Rect};

pub const W: f32 = 580.0;
pub const H: f32 = 508.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Welcome,
    Options,
    Progress,
    Done,
    Uninstall,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Close,
    Minimize,
    GoOptions,
    StartUpdate,
    StartRepair,
    GoUninstall,
    BackWelcome,
    ToggleStartWindows,
    ToggleTrueShell,
    ToggleShortcut,
    ToggleBalamFiles,
    ToggleKeepConfig,
    ConfirmInstall,
    ConfirmUninstall,
    LaunchShell,
}

pub struct ViewState<'a> {
    pub pal: Palette,
    pub es: bool,
    pub screen: Screen,
    pub existing: bool,
    pub opts: &'a InstallOptions,
    pub progress: f32,
    pub status: &'a str,
    pub error: Option<&'a str>,
    pub uninstalled: bool,
    pub hover: Option<Action>,
}

fn t<'a>(es: bool, en: &'a str, sp: &'a str) -> &'a str {
    if es {
        sp
    } else {
        en
    }
}

pub fn paint(p: &mut Painter, st: &ViewState<'_>) -> Vec<(Rect, Action)> {
    let mut spots = Vec::new();
    let c = st.pal;
    let full = rect(0.0, 0.0, W, H);
    p.fill(full, 0.0, c.tint.0.alpha(if c.dark { 0.38 } else { 0.30 }));

    // Titlebar (`42px`).
    let min_r = rect(W - 84.0, 0.0, 42.0, 42.0);
    let close_r = rect(W - 42.0, 0.0, 42.0, 42.0);
    for (r, gl, act, bad) in [(min_r, '\u{E921}', Action::Minimize, false), (close_r, '\u{E711}', Action::Close, true)] {
        if st.hover == Some(act) {
            p.fill(r.inset(4.0, 6.0), tokens::RADIUS_XS, if bad { c.bad.alpha(0.85) } else { c.card });
        }
        p.icon(gl, r, 11.5, if st.hover == Some(act) && bad { Color::WHITE } else { c.text });
        spots.push((r, act));
    }

    // Brand header mark.
    for (dx, dy) in [(22.0, 17.0), (31.0, 17.0), (22.0, 26.0), (31.0, 26.0)] {
        p.circle(dx, dy, 3.0, c.accent);
    }
    p.text(&format!("Balam Shell Setup  ·  v{}", env!("CARGO_PKG_VERSION")), rect(44.0, 0.0, 360.0, 42.0), TextStyle { size: 12.5, weight: 600, align: Align::Left, color: c.dim, wrap: false });
    p.fill(rect(0.0, 42.0, W, 1.0), 0.0, c.line);

    let mut body = rect(28.0, 58.0, W - 56.0, H - 78.0);
    match st.screen {
        Screen::Welcome => paint_welcome(p, st, &mut body, &mut spots),
        Screen::Options => paint_options(p, st, &mut body, &mut spots),
        Screen::Progress => paint_progress(p, st, &mut body),
        Screen::Done => paint_done(p, st, &mut body, &mut spots),
        Screen::Uninstall => paint_uninstall(p, st, &mut body, &mut spots),
    }
    spots
}

fn paint_welcome(p: &mut Painter, st: &ViewState<'_>, a: &mut Rect, spots: &mut Vec<(Rect, Action)>) {
    let (c, es) = (st.pal, st.es);
    let title = if st.existing { t(es, "Balam Shell is already installed", "Balam Shell ya está instalado") } else { t(es, "Welcome to Balam Shell", "Bienvenido a Balam Shell") };
    let sub = if st.existing {
        t(es, "Update cleanly while keeping your config.toml, repair files, or uninstall.", "Actualiza conservando tu config.toml, repara los archivos o desinstala.")
    } else {
        t(
            es,
            "Native Liquid Glass shell, Balam Files, and resilient boot supervisor for Windows 11. Installs per-user without admin elevation.",
            "Shell nativo Liquid Glass, Balam Files y supervisor de arranque resiliente para Windows 11. Se instala para tu usuario sin permisos de administrador.",
        )
    };
    p.text(title, a.cut_top(34.0), TextStyle { size: 22.0, weight: 600, align: Align::Left, color: c.text, wrap: false });
    a.cut_top(6.0);
    p.text(sub, a.cut_top(44.0), TextStyle { size: 13.0, weight: 400, align: Align::Left, color: c.dim, wrap: true });
    a.cut_top(12.0);

    // Info card.
    let card = a.cut_top(114.0);
    p.fill(card, tokens::RADIUS_MD, c.card);
    p.stroke(card, tokens::RADIUS_MD, 1.0, c.line);
    let mut inner = card.inset(16.0, 13.0);
    for (label, val) in [
        (t(es, "Location", "Ubicación"), r"%LOCALAPPDATA%\Programs\BalamShell\"),
        (t(es, "Included", "Incluye"), "balam-shell · balam-boot · balam-files · BalamRescue.cmd"),
        (t(es, "Integrity", "Integridad"), t(es, "SHA-256 verified · zero UPX packers · 100% reversible", "Verificado con SHA-256 · sin packers UPX · 100% reversible")),
    ] {
        let mut row = inner.cut_top(28.0);
        p.text(label, row.cut_left(104.0), TextStyle { size: 12.0, weight: 600, align: Align::Left, color: c.dim, wrap: false });
        p.text(val, row, TextStyle { size: 12.0, weight: 400, align: Align::Left, color: c.text, wrap: false });
    }

    a.cut_top(14.0);
    let rescue_r = a.cut_top(92.0);
    paint_rescue_banner(p, c, es, rescue_r, false);

    let footer = rect(a.x, a.bottom() - 40.0, a.w, 40.0);
    if st.existing {
        let cols = footer.columns(3, 10.0);
        button(p, c, cols[0], t(es, "Uninstall", "Desinstalar"), false, true, st.hover == Some(Action::GoUninstall), Action::GoUninstall, spots);
        button(p, c, cols[1], t(es, "Repair", "Reparar"), false, false, st.hover == Some(Action::StartRepair), Action::StartRepair, spots);
        button(p, c, cols[2], t(es, "Update", "Actualizar"), true, false, st.hover == Some(Action::StartUpdate), Action::StartUpdate, spots);
    } else {
        let next_r = rect(footer.right() - 180.0, footer.y, 180.0, 40.0);
        button(p, c, next_r, t(es, "Continue", "Continuar"), true, false, st.hover == Some(Action::GoOptions), Action::GoOptions, spots);
    }
}

fn paint_options(p: &mut Painter, st: &ViewState<'_>, a: &mut Rect, spots: &mut Vec<(Rect, Action)>) {
    let (c, es) = (st.pal, st.es);
    p.text(t(es, "Installation options", "Opciones de instalación"), a.cut_top(28.0), TextStyle { size: 20.0, weight: 600, align: Align::Left, color: c.text, wrap: false });
    a.cut_top(8.0);

    let items = [
        (
            t(es, "Start with Windows", "Iniciar con Windows"),
            t(es, "Launch Balam Shell automatically at sign-in", "Inicia Balam Shell automáticamente al iniciar sesión"),
            st.opts.start_with_windows,
            Action::ToggleStartWindows,
        ),
        (
            t(es, "True Shell mode (balam-boot)", "Modo True Shell (balam-boot)"),
            t(es, "Off = Safe Mode over Explorer (recommended); On = Explorer-free boot", "Apagado = Modo Seguro sobre Explorer (recomendado); Encendido = sin Explorer"),
            st.opts.true_shell,
            Action::ToggleTrueShell,
        ),
        (
            t(es, "Start Menu shortcut", "Acceso directo en Menú Inicio"),
            t(es, "Adds Balam Shell to Windows Start Menu", "Añade Balam Shell al Menú Inicio de Windows"),
            st.opts.start_menu_shortcut,
            Action::ToggleShortcut,
        ),
        (
            t(es, "Use Balam Files on Win+E", "Usar Balam Files con Win+E"),
            t(es, "Replace File Explorer shortcut with ultralight Balam Files", "Reemplaza el atajo del Explorador con Balam Files ultraligero"),
            st.opts.balam_files_win_e,
            Action::ToggleBalamFiles,
        ),
    ];

    for (title, sub, on, act) in items {
        let r = a.cut_top(54.0).inset(0.0, 2.5);
        p.fill(r, tokens::RADIUS_SM, if st.hover == Some(act) { c.track } else { c.card });
        p.stroke(r, tokens::RADIUS_SM, 1.0, c.line);
        let q = r.inset(14.0, 0.0);
        p.text(title, rect(q.x, q.y + 6.0, q.w - 58.0, 18.0), TextStyle { size: 13.0, weight: 600, align: Align::Left, color: c.text, wrap: false });
        p.text(sub, rect(q.x, q.y + 24.0, q.w - 58.0, 17.0), TextStyle { size: 11.5, weight: 400, align: Align::Left, color: c.dim, wrap: false });
        // Toggle pill
        let sw = rect(q.right() - 40.0, q.cy() - 11.0, 40.0, 22.0);
        p.fill(sw, 11.0, if on { c.accent } else { c.track });
        let kx = if on { sw.right() - 11.0 } else { sw.x + 11.0 };
        p.circle(kx, sw.cy(), 8.0, Color::WHITE);
        spots.push((r, act));
    }

    a.cut_top(10.0);
    let rescue_r = a.cut_top(92.0);
    paint_rescue_banner(p, c, es, rescue_r, st.opts.true_shell);

    let footer = rect(a.x, a.bottom() - 40.0, a.w, 40.0);
    let back_r = rect(footer.x, footer.y, 120.0, 40.0);
    let inst_r = rect(footer.right() - 180.0, footer.y, 180.0, 40.0);
    button(p, c, back_r, t(es, "Back", "Atrás"), false, false, st.hover == Some(Action::BackWelcome), Action::BackWelcome, spots);
    button(p, c, inst_r, t(es, "Install now", "Instalar ahora"), true, false, st.hover == Some(Action::ConfirmInstall), Action::ConfirmInstall, spots);
}

fn paint_progress(p: &mut Painter, st: &ViewState<'_>, a: &mut Rect) {
    let (c, es) = (st.pal, st.es);
    a.cut_top(48.0);
    p.text(t(es, "Working…", "Aplicando cambios…"), a.cut_top(34.0), TextStyle { size: 22.0, weight: 600, align: Align::Center, color: c.text, wrap: false });
    a.cut_top(8.0);
    p.text(st.status, a.cut_top(24.0), TextStyle { size: 13.0, weight: 400, align: Align::Center, color: c.dim, wrap: false });
    a.cut_top(22.0);
    let bar = a.cut_top(10.0).inset(32.0, 0.0);
    p.fill(bar, 5.0, c.track);
    p.fill(rect(bar.x, bar.y, (bar.w * st.progress.clamp(0.05, 1.0)).max(10.0), bar.h), 5.0, c.accent);
    a.cut_top(46.0);
    let rescue_r = a.cut_top(96.0);
    paint_rescue_banner(p, c, es, rescue_r, true);
}

fn paint_done(p: &mut Painter, st: &ViewState<'_>, a: &mut Rect, spots: &mut Vec<(Rect, Action)>) {
    let (c, es) = (st.pal, st.es);
    a.cut_top(18.0);
    if let Some(err) = st.error {
        p.icon('\u{EA39}', a.cut_top(52.0), 42.0, c.bad);
        a.cut_top(8.0);
        p.text(t(es, "Something went wrong", "Ocurrió un problema"), a.cut_top(30.0), TextStyle { size: 20.0, weight: 600, align: Align::Center, color: c.text, wrap: false });
        a.cut_top(8.0);
        p.text(err, a.cut_top(80.0), TextStyle { size: 12.5, weight: 400, align: Align::Center, color: c.dim, wrap: true });
    } else {
        p.icon('\u{E73E}', a.cut_top(48.0), 40.0, c.good);
        a.cut_top(6.0);
        let msg = if st.uninstalled { t(es, "Balam Shell was uninstalled", "Balam Shell se desinstaló correctamente") } else { t(es, "Balam Shell is ready", "Balam Shell está listo") };
        p.text(msg, a.cut_top(32.0), TextStyle { size: 21.0, weight: 600, align: Align::Center, color: c.text, wrap: false });
        a.cut_top(6.0);
        let sub = if st.uninstalled {
            t(es, "Windows Explorer and all original shell defaults have been restored.", "El Explorador de Windows y la configuración original se restauraron.")
        } else {
            t(es, "All binaries passed SHA-256 verification and BalamRescue.cmd is in place.", "Todos los binarios pasaron la verificación SHA-256 y BalamRescue.cmd está listo.")
        };
        p.text(sub, a.cut_top(42.0), TextStyle { size: 13.0, weight: 400, align: Align::Center, color: c.dim, wrap: true });
        if !st.uninstalled {
            a.cut_top(18.0);
            let rescue_r = a.cut_top(96.0);
            paint_rescue_banner(p, c, es, rescue_r, true);
        }
    }

    let footer = rect(a.x, a.bottom() - 40.0, a.w, 40.0);
    if st.error.is_none() && !st.uninstalled {
        let close_r = rect(footer.x, footer.y, 120.0, 40.0);
        let launch_r = rect(footer.right() - 210.0, footer.y, 210.0, 40.0);
        button(p, c, close_r, t(es, "Close", "Cerrar"), false, false, st.hover == Some(Action::Close), Action::Close, spots);
        button(p, c, launch_r, t(es, "Launch Balam Shell", "Iniciar Balam Shell"), true, false, st.hover == Some(Action::LaunchShell), Action::LaunchShell, spots);
    } else {
        let close_r = rect(footer.right() - 140.0, footer.y, 140.0, 40.0);
        button(p, c, close_r, t(es, "Close", "Cerrar"), true, false, st.hover == Some(Action::Close), Action::Close, spots);
    }
}

fn paint_uninstall(p: &mut Painter, st: &ViewState<'_>, a: &mut Rect, spots: &mut Vec<(Rect, Action)>) {
    let (c, es) = (st.pal, st.es);
    p.text(t(es, "Uninstall Balam Shell", "Desinstalar Balam Shell"), a.cut_top(32.0), TextStyle { size: 21.0, weight: 600, align: Align::Left, color: c.text, wrap: false });
    a.cut_top(8.0);
    p.text(
        t(
            es,
            "This will run balam-boot --restore-all to restore Windows Explorer, window animations, and any System Diet changes from balam-backup.json, then remove the installed binaries.",
            "Esto ejecutará balam-boot --restore-all para restaurar el Explorador de Windows, las animaciones y cualquier cambio de System Diet desde balam-backup.json, y eliminará los binarios.",
        ),
        a.cut_top(66.0),
        TextStyle { size: 13.0, weight: 400, align: Align::Left, color: c.dim, wrap: true },
    );
    a.cut_top(16.0);

    let r = a.cut_top(60.0);
    let act = Action::ToggleKeepConfig;
    p.fill(r, tokens::RADIUS_SM, if st.hover == Some(act) { c.track } else { c.card });
    p.stroke(r, tokens::RADIUS_SM, 1.0, c.line);
    let q = r.inset(14.0, 0.0);
    p.text(
        t(es, "Keep my settings (config.toml)", "Conservar mi configuración (config.toml)"),
        rect(q.x, q.y + 10.0, q.w - 60.0, 19.0),
        TextStyle { size: 13.0, weight: 600, align: Align::Left, color: c.text, wrap: false },
    );
    p.text(
        t(es, "Keeps your pins, theme, and preferences if you reinstall later", "Conserva tus pines, tema y preferencias si vuelves a instalar"),
        rect(q.x, q.y + 30.0, q.w - 60.0, 17.0),
        TextStyle { size: 11.5, weight: 400, align: Align::Left, color: c.dim, wrap: false },
    );
    let sw = rect(q.right() - 40.0, q.cy() - 11.0, 40.0, 22.0);
    p.fill(sw, 11.0, if st.opts.keep_config_on_uninstall { c.accent } else { c.track });
    let kx = if st.opts.keep_config_on_uninstall { sw.right() - 11.0 } else { sw.x + 11.0 };
    p.circle(kx, sw.cy(), 8.0, Color::WHITE);
    spots.push((r, act));

    let footer = rect(a.x, a.bottom() - 40.0, a.w, 40.0);
    let cancel_r = rect(footer.x, footer.y, 120.0, 40.0);
    let go_r = rect(footer.right() - 190.0, footer.y, 190.0, 40.0);
    button(p, c, cancel_r, t(es, "Cancel", "Cancelar"), false, false, st.hover == Some(Action::Close), Action::Close, spots);
    button(p, c, go_r, t(es, "Uninstall now", "Desinstalar ahora"), true, true, st.hover == Some(Action::ConfirmUninstall), Action::ConfirmUninstall, spots);
}

/// Prominent, high-contrast emergency recovery banner shown across Welcome, Options, Progress, and Done.
fn paint_rescue_banner(p: &mut Painter, c: Palette, es: bool, r: Rect, emphasize: bool) {
    let warn = if c.dark { rgb(0xfbbf24) } else { rgb(0xb45309) };
    let bg_alpha = if c.dark {
        if emphasize {
            0.20
        } else {
            0.14
        }
    } else if emphasize {
        0.16
    } else {
        0.11
    };
    p.fill(r, tokens::RADIUS_MD, warn.alpha(bg_alpha));
    p.stroke(r, tokens::RADIUS_MD, if emphasize { 1.8 } else { 1.3 }, warn.alpha(if emphasize { 0.80 } else { 0.55 }));
    // Bold vertical warning accent bar on left edge.
    p.fill(rect(r.x + 8.0, r.y + 12.0, 4.0, r.h - 24.0), 2.0, warn);
    // Prominent warning shield icon.
    p.icon('\u{E7BA}', rect(r.x + 18.0, r.y + 12.0, 32.0, 32.0), 22.0, warn);

    let text_x = r.x + 56.0;
    let text_w = r.w - 68.0;
    let heading = t(es, "EMERGENCY EXPLORER RECOVERY", "RESCATE DE EMERGENCIA (EXPLORER)");
    let body = t(
        es,
        "Hold SHIFT at sign-in to launch Windows Explorer directly, or run BalamRescue.cmd (Ctrl+Shift+Esc → Run new task).",
        "Mantén SHIFT al iniciar sesión para abrir Explorer directo, o ejecuta BalamRescue.cmd (Ctrl+Shift+Esc → Nueva tarea).",
    );
    p.text(heading, rect(text_x, r.y + 11.0, text_w, 20.0), TextStyle { size: 13.5, weight: 700, align: Align::Left, color: warn, wrap: false });
    p.text(body, rect(text_x, r.y + 34.0, text_w, r.h - 42.0), TextStyle { size: 13.0, weight: 600, align: Align::Left, color: c.text, wrap: true });
}

#[allow(clippy::too_many_arguments)]
fn button(p: &mut Painter, c: Palette, r: Rect, label: &str, primary: bool, danger: bool, hover: bool, act: Action, spots: &mut Vec<(Rect, Action)>) {
    let bg = if primary && danger {
        c.bad.alpha(if hover { 0.95 } else { 0.85 })
    } else if primary {
        c.accent.alpha(if hover { 0.95 } else { 0.85 })
    } else if danger {
        c.bad.alpha(if hover { 0.28 } else { 0.16 })
    } else if hover {
        c.track
    } else {
        c.card
    };
    p.fill(r, tokens::RADIUS_SM, bg);
    if !primary {
        p.stroke(r, tokens::RADIUS_SM, 1.0, c.line);
    }
    let ink = if primary {
        Color::WHITE
    } else if danger {
        c.bad
    } else {
        c.text
    };
    p.text(label, r, TextStyle { size: 13.0, weight: 600, align: Align::Center, color: ink, wrap: false });
    spots.push((r, act));
}
