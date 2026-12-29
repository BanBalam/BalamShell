//! Offscreen PNG renderer for `balam-setup --render setup-welcome|setup-options|setup-uninstall <out.png> [light]`.
use crate::installer::InstallOptions;
use crate::ui::{self, Screen, ViewState, H, W};
use smooth_compose::Gfx;
use smooth_core::color::{rgb, Color, GlassFinish, Palette};
use smooth_core::{rect, tokens};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::path::Path;
use windows::core::Result;
use windows::Win32::System::WinRT::*;

pub fn run(args: &[String]) -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
    let view = args.first().map_or("setup-welcome", String::as_str);
    let out_path = args.get(1).map_or("setup.png", String::as_str);
    let light = args.iter().any(|a| a == "light");
    let es = args.iter().any(|a| a == "es");

    let (screen, existing) = match view {
        "setup-options" => (Screen::Options, false),
        "setup-startup" => (Screen::StartupDiet, false),
        "setup-progress" => (Screen::Progress, false),
        "setup-done" => (Screen::Done, false),
        "setup-uninstall" => (Screen::Uninstall, true),
        "setup-update" => (Screen::Welcome, true),
        _ => (Screen::Welcome, false),
    };

    let gfx = Gfx::new()?;
    let pal = Palette::with_finish(!light, rgb(0x7aa2f7), 0.24, GlassFinish::Prism);
    let opts = InstallOptions {
        startup_choices: vec![("Bitwarden".into(), true), ("Steam".into(), false), ("Discord".into(), false), ("EpicGamesLauncher".into(), false), ("Proton VPN".into(), false)],
        ..Default::default()
    };
    let st = ViewState { pal, es, screen, existing, opts: &opts, startup_page: 0, progress: 0.65, status: "Verifying SHA-256 checksums…", error: None, uninstalled: false, hover: None };

    let pad = 40.0;
    let (cw, ch) = ((W + pad * 2.0) as u32, (H + pad * 2.0) as u32);
    let bgra = gfx.offscreen(cw, ch, 1.0, |p| {
        if light {
            p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0xd9dee6)), (0.5, rgb(0xeef1f5)), (1.0, rgb(0xc9d0da))], true);
        } else {
            p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x132652)), (0.5, rgb(0x28568f)), (1.0, rgb(0x4b2a66))], true);
        }
        let wr = rect(pad, pad, W, H);
        for i in (1..=12).rev() {
            let g = i as f32 * 1.5;
            p.fill(rect(wr.x - g, wr.y - g + 4.0, wr.w + 2.0 * g, wr.h + 2.0 * g), tokens::RADIUS_XL + g, Color::BLACK.alpha(if light { 0.008 } else { 0.018 }));
        }
        p.fill_gradient(wr, tokens::RADIUS_XL, &[(0.0, pal.tint.0), (1.0, pal.tint.1)], false);
        let stops: Vec<(f32, Color)> = pal.rim_stops.iter().enumerate().map(|(i, c)| (i as f32 / 4.0, *c)).collect();
        p.stroke_gradient(wr, tokens::RADIUS_XL, tokens::RIM_PRISM, &stops, true);
        p.clip(wr);
        p.inner(wr, |p| {
            ui::paint(p, &st);
        });
        p.unclip();
    })?;

    os::image::save_png(Path::new(out_path), &Pixels { w: cw, h: ch, bgra })?;
    Ok(())
}
