//! Colours: the accent taken from the wallpaper and the palettes built from it.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

pub const fn rgb(hex: u32) -> Color {
    Color { r: ((hex >> 16) & 255) as f32 / 255.0, g: ((hex >> 8) & 255) as f32 / 255.0, b: (hex & 255) as f32 / 255.0, a: 1.0 }
}

impl Color {
    pub const WHITE: Color = rgb(0xffffff);
    pub const BLACK: Color = rgb(0);
    pub const fn alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }
    pub fn mix(self, o: Color, t: f32) -> Color {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Color { r: m(self.r, o.r), g: m(self.g, o.g), b: m(self.b, o.b), a: m(self.a, o.a) }
    }
    pub fn luminance(self) -> f32 {
        let f = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(self.r) + 0.7152 * f(self.g) + 0.0722 * f(self.b)
    }
    pub fn contrast(self, o: Color) -> f32 {
        let (a, b) = (self.luminance(), o.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    pub fn hsl(self) -> (f32, f32, f32) {
        let (mx, mn) = (self.r.max(self.g).max(self.b), self.r.min(self.g).min(self.b));
        let (l, d) = ((mx + mn) / 2.0, mx - mn);
        if d < 1e-5 {
            return (0.0, 0.0, l);
        }
        let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5);
        let h = if mx == self.r {
            ((self.g - self.b) / d).rem_euclid(6.0)
        } else if mx == self.g {
            (self.b - self.r) / d + 2.0
        } else {
            (self.r - self.g) / d + 4.0
        };
        (h * 60.0, s.min(1.0), l)
    }
    pub fn from_hsl(h: f32, s: f32, l: f32) -> Color {
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let hp = h.rem_euclid(360.0) / 60.0;
        let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
        let (r, g, b) = match hp as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c / 2.0;
        Color { r: r + m, g: g + m, b: b + m, a: 1.0 }
    }
    pub fn hex(self) -> String {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", q(self.r), q(self.g), q(self.b))
    }
    pub fn parse(s: &str) -> Option<Color> {
        let h = s.trim().trim_start_matches('#');
        (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok()).flatten().map(rgb)
    }
}

/// Dominant colour and average perceived luminance sampled from a wallpaper (full + top/bottom strips).
/// Computed only when the wallpaper changes — never per frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallpaperSample {
    pub accent: Option<Color>,
    pub top_accent: Option<Color>,
    pub bottom_accent: Option<Color>,
    pub luminance: f32,
    pub top_luminance: f32,
    pub bottom_luminance: f32,
}

impl Default for WallpaperSample {
    fn default() -> Self {
        Self { accent: None, top_accent: None, bottom_accent: None, luminance: 0.15, top_luminance: 0.15, bottom_luminance: 0.15 }
    }
}

/// Average perceived luminance (`0.0` black – `1.0` white) of an RGBA buffer.
pub fn luminance_avg(rgba: &[u8]) -> f32 {
    let mut sum = 0.0f32;
    let mut n = 0.0f32;
    for p in rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 128) {
        let r = p[0] as f32 / 255.0;
        let g = p[1] as f32 / 255.0;
        let b = p[2] as f32 / 255.0;
        sum += 0.2126 * r + 0.7152 * g + 0.0722 * b;
        n += 1.0;
    }
    if n > 0.0 {
        sum / n
    } else {
        0.15
    }
}

/// Samples full image plus top (0–14%) and bottom (86–100%) strips for Liquid Glass adaptation.
pub fn sample_wallpaper(rgba: &[u8], w: u32, h: u32) -> WallpaperSample {
    let row_bytes = w as usize * 4;
    if row_bytes == 0 || h == 0 || rgba.len() < row_bytes * h as usize {
        return WallpaperSample::default();
    }
    let band = ((h as f32 * 0.14).round() as usize).clamp(1, h as usize);
    let top = &rgba[..band * row_bytes];
    let bottom = &rgba[(h as usize - band) * row_bytes..h as usize * row_bytes];
    WallpaperSample {
        accent: accent(rgba),
        top_accent: accent(top),
        bottom_accent: accent(bottom),
        luminance: luminance_avg(rgba),
        top_luminance: luminance_avg(top),
        bottom_luminance: luminance_avg(bottom),
    }
}

/// The hue covering the most of an image, weighted towards colours that read as colours.
/// `None` for a grey image.
pub fn accent(rgba: &[u8]) -> Option<Color> {
    let mut w = [0f32; 36];
    let mut sum = [(0f32, 0f32, 0f32); 36];
    let mut n = 0f32;
    for p in rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 128) {
        let c = Color { r: p[0] as f32 / 255.0, g: p[1] as f32 / 255.0, b: p[2] as f32 / 255.0, a: 1.0 };
        let (h, s, l) = c.hsl();
        n += 1.0;
        let k = s * (1.0 - (2.0 * l - 1.0).abs()).powf(0.7);
        if k < 0.06 {
            continue;
        }
        let i = (h / 10.0) as usize % 36;
        w[i] += k;
        sum[i].0 += c.r * k;
        sum[i].1 += c.g * k;
        sum[i].2 += c.b * k;
    }
    let smooth = |i: usize| w[i] + 0.6 * (w[(i + 1) % 36] + w[(i + 35) % 36]);
    let i = (0..36).max_by(|&a, &b| smooth(a).total_cmp(&smooth(b)))?;
    if w[i] < n * 0.004 || w[i] == 0.0 {
        return None;
    }
    let c = Color { r: sum[i].0 / w[i], g: sum[i].1 / w[i], b: sum[i].2 / w[i], a: 1.0 };
    Some(vivid(c))
}

/// Same hue, in the range where it works as an accent on dark and light glass.
pub fn vivid(c: Color) -> Color {
    let (h, s, l) = c.hsl();
    readable(Color::from_hsl(h, s.clamp(0.55, 0.85), l.clamp(0.58, 0.68)))
}
/// Same colour, only lighter where it would be lost on dark glass. A grey one stays grey.
pub fn readable(mut out: Color) -> Color {
    // Blues and violets look darker than their lightness says.
    for _ in 0..8 {
        if out.contrast(rgb(0x131318)) >= 5.0 {
            break;
        }
        out = out.mix(Color::WHITE, 0.08);
    }
    out
}

/// Visual surface finish preset for Balam Shell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GlassFinish {
    /// iOS Liquid Glass (monochrome specular top catch-light & soft translucent depth).
    #[default]
    Liquid,
    /// 04 — Iridescent Dichroic Prism Glass (diagonal spectral rim & luminous crystal).
    Prism,
    /// Matte Obsidian Black (deep opaque charcoal-black pills with crisp glass rim).
    Obsidian,
    /// 15 — Neo-Brutalist Glass & Ink (2px solid ink outline, hard offset shadow, Acid Lime + Cobalt).
    Brutalist,
    /// Classic glass finish.
    Classic,
}
impl GlassFinish {
    pub const ALL: &'static [GlassFinish] = &[GlassFinish::Liquid, GlassFinish::Prism, GlassFinish::Obsidian, GlassFinish::Brutalist, GlassFinish::Classic];
}

/// The five spectral stops for iridescent Dichroic Prism edges & audio waveforms.
pub const PRISM_SPECTRUM: [Color; 5] = [
    rgb(0x67e8f9), // icy cyan
    rgb(0xc4b5fd), // soft violet
    rgb(0xf472b6), // dichroic rose
    rgb(0xfde047), // prism gold
    rgb(0x6ee7b7), // optical mint
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub finish: GlassFinish,
    pub text: Color,
    pub dim: Color,
    pub faint: Color,
    pub card: Color,
    /// Buttons and the empty part of sliders, rings and switches.
    pub track: Color,
    /// What fields and pickers sit in, and what lies on top there: the chosen item.
    pub well: Color,
    pub raised: Color,
    /// Under the pointer.
    pub glow: Color,
    pub line: Color,
    pub accent: Color,
    pub on_accent: Color,
    /// Glass tint, top and bottom.
    pub tint: (Color, Color),
    /// The opaque fallback when Windows' transparency effects are off.
    pub solid: Color,
    pub rim: Color,
    /// Multi-stop rim colours (used by Dichroic Prism diagonal gradient).
    pub rim_stops: [Color; 5],
    /// Specular top-edge catch-light (`a == 0` disables the sheen).
    pub specular: Color,
    /// Signature secondary highlight (Acid Lime in Neo-Brutalist, warm prism gold otherwise).
    pub highlight: Color,
    /// High-contrast solid ink (used for 2px borders/badges in Neo-Brutalist).
    pub ink: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
}

impl Palette {
    pub fn new(dark: bool, accent: Color, strength: f32) -> Self {
        Self::with_finish(dark, accent, strength, GlassFinish::Prism)
    }
    pub fn with_glass(dark: bool, accent: Color, strength: f32, liquid_glass: bool) -> Self {
        Self::with_finish(dark, accent, strength, if liquid_glass { GlassFinish::Liquid } else { GlassFinish::Classic })
    }
    pub fn with_finish(dark: bool, accent: Color, strength: f32, finish: GlassFinish) -> Self {
        let (h, _, _) = accent.hsl();
        let strength = strength.clamp(0.05, 0.95);
        if finish == GlassFinish::Obsidian {
            let on_accent = if accent.contrast(rgb(0x101014)) >= accent.contrast(Color::WHITE) { rgb(0x101014) } else { Color::WHITE };
            let body = (0.86 + strength * 0.13).clamp(0.86, 0.98);
            let rim = Color::WHITE.alpha(0.24);
            return Self {
                dark: true,
                finish,
                text: rgb(0xf8f9fc),
                dim: Color::WHITE.alpha(0.76),
                faint: Color::WHITE.alpha(0.56),
                card: Color::WHITE.alpha(0.08),
                track: Color::WHITE.alpha(0.15),
                well: Color::WHITE.alpha(0.08),
                raised: Color::WHITE.alpha(0.20),
                glow: Color::WHITE.alpha(0.09),
                line: Color::WHITE.alpha(0.12),
                accent,
                on_accent,
                tint: (rgb(0x111216).alpha(body), rgb(0x090a0d).alpha((body + 0.04).min(0.99))),
                solid: rgb(0x0b0c10),
                rim,
                rim_stops: [rim; 5],
                specular: Color::WHITE.alpha(0.08),
                highlight: rgb(0xfbbf24),
                ink: rgb(0xf8f9fc),
                good: rgb(0x4ade80),
                warn: rgb(0xfbbf24),
                bad: rgb(0xf87171),
            };
        }
        if finish == GlassFinish::Brutalist {
            let cobalt = rgb(0x2563eb);
            let lime = rgb(0xb8f244);
            let ink = if dark { rgb(0xf4f4f0) } else { rgb(0x0b0d12) };
            let body = (0.28 + strength * 0.70).clamp(0.32, 0.97);
            let surface = if dark { rgb(0x16181f) } else { rgb(0xfbfcfd) };
            let deep = if dark { rgb(0x12141a) } else { rgb(0xf3f5f8) };
            return Self {
                dark,
                finish,
                text: ink,
                dim: ink.alpha(0.78),
                faint: ink.alpha(0.58),
                card: if dark { Color::WHITE.alpha(0.08) } else { Color::BLACK.alpha(0.05) },
                track: if dark { Color::WHITE.alpha(0.16) } else { Color::BLACK.alpha(0.10) },
                well: if dark { Color::WHITE.alpha(0.10) } else { Color::BLACK.alpha(0.06) },
                raised: if dark { rgb(0x232632) } else { Color::WHITE },
                glow: if dark { lime.alpha(0.18) } else { lime.alpha(0.32) },
                line: ink.alpha(0.24),
                accent: cobalt,
                on_accent: Color::WHITE,
                tint: (surface.alpha(body), deep.alpha((body + 0.04).min(0.98))),
                solid: surface,
                rim: ink,
                rim_stops: [ink; 5],
                specular: Color::WHITE.alpha(0.0),
                highlight: lime,
                ink,
                good: rgb(0x16a34a),
                warn: rgb(0xeab308),
                bad: rgb(0xef4444),
            };
        }

        let on_accent = if accent.contrast(rgb(0x101014)) >= accent.contrast(Color::WHITE) { rgb(0x101014) } else { Color::WHITE };
        let prism_rim = |a: f32| {
            [
                rgb(0x7dd3fc).alpha(a),        // cyan
                Color::WHITE.alpha(a * 0.96),  // pearl white
                rgb(0xf0abfc).alpha(a * 0.92), // pastel magenta
                rgb(0xfde68a).alpha(a * 0.88), // warm prism gold
                rgb(0x6ee7b7).alpha(a * 0.95), // optical mint
            ]
        };
        if dark {
            let base = Color::from_hsl(h, if finish == GlassFinish::Prism { 0.18 } else { 0.22 }, 0.085);
            let deep = Color::from_hsl(h, if finish == GlassFinish::Prism { 0.22 } else { 0.26 }, 0.055);
            // Boost subtitle and card contrast cleanly when the user sets ultra-clear opacity (< 30%).
            let clarity = ((0.30 - strength) / 0.25).clamp(0.0, 1.0);
            let rim_a = match finish {
                GlassFinish::Prism => 0.72,
                GlassFinish::Liquid => 0.50,
                GlassFinish::Obsidian => 0.24,
                GlassFinish::Classic => 0.16,
                GlassFinish::Brutalist => 1.0,
            };
            let spec_a = match finish {
                GlassFinish::Prism => 0.18,
                GlassFinish::Liquid => 0.16,
                GlassFinish::Obsidian => 0.08,
                GlassFinish::Classic | GlassFinish::Brutalist => 0.0,
            };
            Self {
                dark,
                finish,
                text: rgb(0xf8f9fc),
                dim: Color::WHITE.alpha(0.78 + 0.12 * clarity),
                faint: Color::WHITE.alpha(0.60 + 0.16 * clarity),
                card: Color::WHITE.alpha(0.08 + 0.05 * clarity),
                track: Color::WHITE.alpha(0.15 + 0.07 * clarity),
                well: Color::WHITE.alpha(0.08 + 0.05 * clarity),
                raised: Color::WHITE.alpha(0.20 + 0.08 * clarity),
                glow: Color::WHITE.alpha(0.095),
                line: Color::WHITE.alpha(0.12 + 0.08 * clarity),
                accent,
                on_accent,
                tint: (base.alpha(strength), deep.alpha((strength + 0.09).min(0.97))),
                solid: Color::from_hsl(h, 0.10, 0.09),
                rim: Color::WHITE.alpha(rim_a),
                rim_stops: if finish == GlassFinish::Prism { prism_rim(0.78) } else { [Color::WHITE.alpha(rim_a); 5] },
                specular: Color::WHITE.alpha(spec_a),
                highlight: rgb(0xfbbf24),
                ink: rgb(0xf8f9fc),
                good: rgb(0x4ade80),
                warn: rgb(0xfbbf24),
                bad: rgb(0xf87171),
            }
        } else {
            // Pearl crystalline light glass: respects user's transparency slider from ultra-clear (0.10) to solid (0.95).
            let body = match finish {
                GlassFinish::Prism => (0.06 + strength * 0.90).clamp(0.10, 0.95),
                GlassFinish::Liquid => (0.06 + strength * 0.90).clamp(0.10, 0.95),
                GlassFinish::Obsidian => 0.94,
                GlassFinish::Classic => 1.0 - (1.0 - strength) * 0.62,
                GlassFinish::Brutalist => 0.88,
            };
            let base = if finish == GlassFinish::Prism { Color::from_hsl(h, 0.12, 0.97) } else { Color::from_hsl(h, 0.28, 0.97) };
            let mut accent = accent;
            while accent.contrast(Color::WHITE) < 4.5 {
                accent = accent.mix(Color::BLACK, 0.06);
            }
            let rim_a = match finish {
                GlassFinish::Prism => 0.94,
                GlassFinish::Liquid => 0.92,
                GlassFinish::Obsidian => 0.24,
                GlassFinish::Classic => 0.70,
                GlassFinish::Brutalist => 1.0,
            };
            let spec_a = match finish {
                GlassFinish::Prism => 0.36,
                GlassFinish::Liquid => 0.32,
                GlassFinish::Obsidian => 0.08,
                GlassFinish::Classic | GlassFinish::Brutalist => 0.0,
            };
            let clarity = ((0.30 - strength) / 0.25).clamp(0.0, 1.0);
            Self {
                dark,
                finish,
                text: rgb(0x12141a),
                dim: Color::BLACK.alpha(0.76 + 0.10 * clarity),
                faint: Color::BLACK.alpha(0.58 + 0.14 * clarity),
                card: Color::WHITE.alpha(0.52 + 0.20 * clarity),
                track: Color::BLACK.alpha(0.10 + 0.05 * clarity),
                well: Color::BLACK.alpha(0.07 + 0.04 * clarity),
                raised: Color::WHITE.alpha(0.90),
                glow: Color::BLACK.alpha(0.06),
                line: Color::BLACK.alpha(0.11 + 0.07 * clarity),
                accent,
                on_accent: Color::WHITE,
                tint: (base.alpha(body), base.mix(Color::from_hsl(h, 0.18, 0.91), 0.45).alpha((body + 0.07).min(0.97))),
                solid: Color::from_hsl(h, 0.14, 0.95),
                rim: Color::WHITE.alpha(rim_a),
                rim_stops: if finish == GlassFinish::Prism { prism_rim(0.95) } else { [Color::WHITE.alpha(rim_a); 5] },
                specular: Color::WHITE.alpha(spec_a),
                highlight: rgb(0xb45309),
                ink: rgb(0x12141a),
                good: rgb(0x16a34a),
                warn: rgb(0xb45309),
                bad: rgb(0xdc2626),
            }
        }
    }

    /// Adaptive readability scrim for text-heavy modal surfaces (Settings, Start, Clips, Emoji, Menus, BalamFiles)
    /// when the user dials Liquid Glass opacity very low (`< 52%`). Keeps text crisp over bright or busy wallpapers
    /// without removing translucent glass depth on the dock/notch.
    pub fn panel_scrim(&self) -> Color {
        let floor = if self.dark { 0.66 } else { 0.70 };
        let a_t = self.tint.0.a.clamp(0.0, 0.99);
        let extra = ((floor - a_t) / (1.0 - a_t)).clamp(0.0, floor);
        self.solid.alpha(extra)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hsl_round_trip() {
        for c in [0x336699, 0xffcc00, 0x10ff80, 0x7f7f7f, 0xd76689] {
            let (h, s, l) = rgb(c).hsl();
            assert_eq!(Color::from_hsl(h, s, l).hex(), rgb(c).hex());
        }
    }
    #[test]
    fn a_dull_colour_becomes_readable_and_keeps_its_hue() {
        let c = readable(rgb(0x7b797d));
        assert!(c.contrast(rgb(0x131318)) >= 5.0);
        assert!(c.hsl().1 < 0.1, "grey stays grey");
        assert_eq!(readable(Color::WHITE), Color::WHITE);
    }
    #[test]
    fn accent_follows_the_image() {
        let img = |hex: u32, n: usize| [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255].repeat(n);
        let mut px = img(0x808080, 600);
        px.extend(img(0xd05070, 300));
        px.extend(img(0x3060c0, 100));
        let (h, ..) = accent(&px).unwrap().hsl();
        assert!(!(20.0..=330.0).contains(&h), "{h}");
        assert_eq!(accent(&img(0x404040, 100)), None);
        assert_eq!(accent(&[]), None);
    }
    #[test]
    fn text_is_readable_on_every_accent() {
        for h in (0..360).step_by(15) {
            for dark in [true, false] {
                let p = Palette::new(dark, vivid(Color::from_hsl(h as f32, 0.9, 0.4)), 0.18);
                assert!(p.text.contrast(p.solid) > 7.0);
                assert!(p.on_accent.contrast(p.accent) > 3.0, "hue {h} dark {dark}: {}", p.on_accent.contrast(p.accent));
            }
        }
    }
    #[test]
    fn all_finishes_keep_wcag_contrast() {
        for &finish in GlassFinish::ALL {
            for dark in [true, false] {
                for strength in [0.05, 0.24, 0.70] {
                    let p = Palette::with_finish(dark, rgb(0x7aa2f7), strength, finish);
                    assert!(p.text.contrast(p.solid) >= 7.0, "{finish:?} dark={dark} s={strength}");
                    let dim_on_solid = p.solid.mix(p.dim.alpha(1.0), p.dim.a);
                    assert!(dim_on_solid.contrast(p.solid) >= 4.5, "{finish:?} dim dark={dark} s={strength}: {}", dim_on_solid.contrast(p.solid));
                }
            }
        }
    }
    #[test]
    fn low_opacity_panel_scrim_maintains_wcag_over_worst_case_backdrop() {
        for dark in [true, false] {
            for &finish in &[GlassFinish::Liquid, GlassFinish::Prism, GlassFinish::Classic] {
                for strength in [0.05, 0.15, 0.25] {
                    let p = Palette::with_finish(dark, rgb(0x7aa2f7), strength, finish);
                    let scrim = p.panel_scrim();
                    // Worst-case wallpaper behind the glass: pure white behind dark glass, pure black behind light glass.
                    let worst_bg = if dark { Color::WHITE } else { Color::BLACK };
                    let after_tint = worst_bg.mix(p.tint.0.alpha(1.0), p.tint.0.a);
                    let effective_bg = after_tint.mix(scrim.alpha(1.0), scrim.a);
                    assert!(p.text.contrast(effective_bg) >= 4.5, "low-opacity text contrast failed ({finish:?} dark={dark} s={strength}): {}", p.text.contrast(effective_bg));
                }
            }
        }
    }
    #[test]
    fn wallpaper_zones_measure_top_and_bottom_separately() {
        let mut px = Vec::new();
        // Top half: bright sky blue; bottom half: dark navy.
        for _ in 0..10 {
            for _ in 0..10 {
                px.extend_from_slice(&[200, 230, 255, 255]);
            }
        }
        for _ in 0..10 {
            for _ in 0..10 {
                px.extend_from_slice(&[12, 18, 36, 255]);
            }
        }
        let s = sample_wallpaper(&px, 10, 20);
        assert!(s.top_luminance > 0.75);
        assert!(s.bottom_luminance < 0.15);
    }
}
