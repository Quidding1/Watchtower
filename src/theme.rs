// ═══════════════════════════════════════════════════════════════
//  theme.rs: switchable themes (Vines is the default). Each theme
//  is a near-black background with one colour glowing in from the
//  top-left, see-through cards, and a gradient pill for the
//  selected tab. Meaning colours (dates, times, gold value, red
//  bad events, one colour per event kind) stay the same in every
//  theme. Also the gradient and glow helpers (egui has no gradient
//  fills of its own).
// ═══════════════════════════════════════════════════════════════

use crate::model::Cat;
use eframe::egui::{self, epaint::Mesh, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, TextStyle, Vec2, Visuals};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

/// Premultiplied colour from a plain colour and an alpha (usable in consts)
const fn pm(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_premultiplied((r as u16 * a as u16 / 255) as u8, (g as u16 * a as u16 / 255) as u8, (b as u16 * a as u16 / 255) as u8, a)
}
const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Everything that changes between themes (one of these per theme and mode)
#[derive(Clone, Copy)]
pub struct Palette {
    /// Most of the window
    pub bg: Color32,
    /// Colour glowing in from the top-left corner
    pub bg_top: Color32,
    /// Solid surface: windows, icon cut-outs
    pub panel: Color32,
    pub card: Color32,
    pub card_hi: Color32,
    pub inset: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    /// Title colour and its glow
    pub accent: Color32,
    /// Generic card wash, hover tints, focus outlines
    pub wash: Color32,
    pub pill_a: Color32,
    pub pill_b: Color32,
    /// How strongly bg_top and the accent glow show (0 = none)
    pub glow: f32,
    /// Flat look: no gradient washes on cards (simple themes)
    pub flat: bool,
    /// Monospace text everywhere (Terminal)
    pub mono: bool,
}

/// A theme: a name and its dark and light versions
#[derive(Clone, Copy)]
pub struct Theme {
    pub key: &'static str,
    pub name: &'static str,
    pub blurb: &'static str,
    pub dark: Palette,
    pub light: Palette,
}

impl Theme {
    pub fn mode(&self, light: bool) -> &Palette {
        if light {
            &self.light
        } else {
            &self.dark
        }
    }
}

/// Fills in the fields most themes share
#[allow(clippy::too_many_arguments)]
const fn dark(bg: Color32, bg_top: Color32, panel: Color32, card: Color32, card_hi: Color32, line: Color32, text: Color32, muted: Color32, accent: Color32, wash: Color32, pill_a: Color32, pill_b: Color32, glow: f32) -> Palette {
    Palette { bg, bg_top, panel, card, card_hi, inset: pm(0, 0, 0, 120), line, text, muted, accent, wash, pill_a, pill_b, glow, flat: false, mono: false }
}
#[allow(clippy::too_many_arguments)]
const fn light(bg: Color32, bg_top: Color32, card_hi: Color32, line: Color32, text: Color32, muted: Color32, accent: Color32, wash: Color32, pill_a: Color32, pill_b: Color32, glow: f32) -> Palette {
    Palette { bg, bg_top, panel: rgb(0xFF, 0xFF, 0xFF), card: pm(255, 255, 255, 205), card_hi, inset: pm(0, 0, 0, 16), line, text, muted, accent, wash, pill_a, pill_b, glow, flat: false, mono: false }
}

pub const THEMES: [Theme; 9] = [
    Theme {
        key: "vines",
        name: "Vines",
        blurb: "A little green growing in from the corner",
        dark: dark(rgb(0x02, 0x03, 0x02), rgb(0x0A, 0x24, 0x12), rgb(0x08, 0x0C, 0x09), pm(12, 17, 13, 214), pm(24, 36, 27, 232), rgb(0x1B, 0x29, 0x1F), rgb(0xE7, 0xEE, 0xE9), rgb(0x85, 0x91, 0x89), rgb(0xB8, 0xF4, 0x00), rgb(0x22, 0xC5, 0x5E), rgb(0x2A, 0xA8, 0x52), rgb(0x0D, 0x47, 0x21), 0.55),
        light: light(rgb(0xF3, 0xF6, 0xF2), rgb(0xC6, 0xE6, 0xC4), pm(228, 241, 228, 240), rgb(0xD3, 0xDE, 0xD4), rgb(0x13, 0x20, 0x18), rgb(0x5C, 0x6A, 0x61), rgb(0x3D, 0x7A, 0x00), rgb(0x16, 0xA3, 0x4A), rgb(0x2F, 0xB6, 0x5A), rgb(0x15, 0x80, 0x3D), 0.7),
    },
    Theme {
        key: "midnight",
        name: "Midnight",
        blurb: "Deep blue",
        dark: dark(rgb(0x02, 0x03, 0x07), rgb(0x0B, 0x18, 0x3A), rgb(0x07, 0x0A, 0x14), pm(12, 16, 28, 214), pm(24, 32, 56, 232), rgb(0x1B, 0x23, 0x3D), rgb(0xE6, 0xEA, 0xF4), rgb(0x86, 0x8F, 0xA6), rgb(0x7D, 0xB8, 0xFF), rgb(0x3B, 0x82, 0xF6), rgb(0x3B, 0x7D, 0xEB), rgb(0x16, 0x2C, 0x70), 0.7),
        light: light(rgb(0xF2, 0xF5, 0xFA), rgb(0xC5, 0xD6, 0xF5), pm(226, 234, 250, 240), rgb(0xD2, 0xDB, 0xEB), rgb(0x10, 0x19, 0x2E), rgb(0x5A, 0x65, 0x80), rgb(0x1D, 0x4E, 0xD8), rgb(0x3B, 0x82, 0xF6), rgb(0x3B, 0x82, 0xF6), rgb(0x1D, 0x4E, 0xD8), 0.7),
    },
    Theme {
        key: "ember",
        name: "Ember",
        blurb: "Glowing orange coals",
        dark: dark(rgb(0x04, 0x02, 0x01), rgb(0x33, 0x10, 0x04), rgb(0x10, 0x08, 0x05), pm(26, 15, 11, 214), pm(50, 28, 20, 232), rgb(0x35, 0x20, 0x17), rgb(0xF3, 0xEA, 0xE5), rgb(0xA3, 0x91, 0x88), rgb(0xFF, 0x7A, 0x2F), rgb(0xF9, 0x73, 0x16), rgb(0xEA, 0x6A, 0x14), rgb(0x7C, 0x2A, 0x0E), 0.6),
        light: light(rgb(0xFA, 0xF4, 0xF0), rgb(0xF5, 0xCC, 0xB2), pm(250, 232, 222, 240), rgb(0xEA, 0xDA, 0xD0), rgb(0x2A, 0x14, 0x0C), rgb(0x7A, 0x60, 0x56), rgb(0xC2, 0x41, 0x0C), rgb(0xF9, 0x73, 0x16), rgb(0xF9, 0x73, 0x16), rgb(0xC2, 0x41, 0x0C), 0.65),
    },
    Theme {
        key: "amethyst",
        name: "Amethyst",
        blurb: "Violet",
        dark: dark(rgb(0x03, 0x02, 0x06), rgb(0x22, 0x0B, 0x3A), rgb(0x0C, 0x07, 0x13), pm(20, 13, 30, 214), pm(40, 26, 60, 232), rgb(0x2B, 0x1E, 0x3C), rgb(0xEF, 0xE8, 0xF6), rgb(0x9B, 0x90, 0xAC), rgb(0xC8, 0x8B, 0xFF), rgb(0xA8, 0x55, 0xF7), rgb(0x93, 0x33, 0xEA), rgb(0x44, 0x16, 0x82), 0.65),
        light: light(rgb(0xF6, 0xF3, 0xFA), rgb(0xD9, 0xC6, 0xF2), pm(238, 228, 250, 240), rgb(0xE0, 0xD6, 0xEE), rgb(0x1E, 0x12, 0x30), rgb(0x6A, 0x5D, 0x80), rgb(0x7E, 0x22, 0xCE), rgb(0xA8, 0x55, 0xF7), rgb(0x93, 0x33, 0xEA), rgb(0x6B, 0x21, 0xA8), 0.65),
    },
    Theme {
        key: "arctic",
        name: "Arctic",
        blurb: "Cold steel and ice blue",
        dark: dark(rgb(0x04, 0x07, 0x0A), rgb(0x11, 0x2F, 0x45), rgb(0x0A, 0x10, 0x16), pm(14, 22, 30, 214), pm(28, 44, 58, 232), rgb(0x1D, 0x2C, 0x39), rgb(0xE6, 0xEF, 0xF5), rgb(0x86, 0x98, 0xA6), rgb(0x9D, 0xDC, 0xFF), rgb(0x38, 0xBD, 0xF8), rgb(0x4B, 0xA3, 0xD9), rgb(0x1D, 0x5C, 0x85), 0.6),
        light: light(rgb(0xEE, 0xF3, 0xF7), rgb(0xBC, 0xDB, 0xF0), pm(222, 236, 246, 240), rgb(0xD0, 0xDD, 0xE7), rgb(0x0D, 0x1B, 0x26), rgb(0x55, 0x68, 0x78), rgb(0x1C, 0x6E, 0xA4), rgb(0x0E, 0xA5, 0xE9), rgb(0x38, 0xA6, 0xDB), rgb(0x1C, 0x6E, 0xA4), 0.6),
    },
    Theme {
        key: "void",
        name: "Void",
        blurb: "Black and white, no colour",
        dark: dark(rgb(0x00, 0x00, 0x00), rgb(0x16, 0x16, 0x16), rgb(0x0A, 0x0A, 0x0A), pm(16, 16, 16, 220), pm(34, 34, 34, 236), rgb(0x26, 0x26, 0x26), rgb(0xF2, 0xF2, 0xF2), rgb(0x8C, 0x8C, 0x8C), rgb(0xFF, 0xFF, 0xFF), rgb(0xA1, 0xA1, 0xAA), rgb(0x4A, 0x4A, 0x52), rgb(0x1E, 0x1E, 0x22), 0.5),
        light: light(rgb(0xFF, 0xFF, 0xFF), rgb(0xE8, 0xE8, 0xE8), pm(238, 238, 238, 245), rgb(0xE0, 0xE0, 0xE0), rgb(0x11, 0x11, 0x11), rgb(0x6B, 0x6B, 0x6B), rgb(0x00, 0x00, 0x00), rgb(0x52, 0x52, 0x5B), rgb(0x3F, 0x3F, 0x46), rgb(0x18, 0x18, 0x1B), 0.5),
    },
    Theme {
        key: "simple",
        name: "SimpleUX",
        blurb: "Flat and clean: no glows, no gradients",
        dark: Palette { bg: rgb(0x17, 0x18, 0x1B), bg_top: rgb(0x17, 0x18, 0x1B), panel: rgb(0x1F, 0x20, 0x24), card: rgb(0x21, 0x22, 0x26), card_hi: rgb(0x2B, 0x2D, 0x32), inset: rgb(0x18, 0x19, 0x1C), line: rgb(0x2F, 0x31, 0x37), text: rgb(0xEC, 0xED, 0xEF), muted: rgb(0x9A, 0x9D, 0xA5), accent: rgb(0xEC, 0xED, 0xEF), wash: rgb(0x60, 0xA5, 0xFA), pill_a: rgb(0x25, 0x63, 0xEB), pill_b: rgb(0x25, 0x63, 0xEB), glow: 0.0, flat: true, mono: false },
        light: Palette { bg: rgb(0xF7, 0xF7, 0xF8), bg_top: rgb(0xF7, 0xF7, 0xF8), panel: rgb(0xFF, 0xFF, 0xFF), card: rgb(0xFF, 0xFF, 0xFF), card_hi: rgb(0xEF, 0xF0, 0xF3), inset: rgb(0xF1, 0xF2, 0xF4), line: rgb(0xE2, 0xE4, 0xE8), text: rgb(0x11, 0x13, 0x18), muted: rgb(0x6B, 0x6F, 0x78), accent: rgb(0x11, 0x13, 0x18), wash: rgb(0x25, 0x63, 0xEB), pill_a: rgb(0x25, 0x63, 0xEB), pill_b: rgb(0x25, 0x63, 0xEB), glow: 0.0, flat: true, mono: false },
    },
    Theme {
        key: "xp",
        name: "Windows XP",
        blurb: "Luna blue and beige (dark: Royale Noir)",
        dark: Palette { bg: rgb(0x0B, 0x10, 0x1E), bg_top: rgb(0x1C, 0x3F, 0x94), panel: rgb(0x14, 0x1B, 0x2E), card: pm(24, 32, 54, 225), card_hi: pm(40, 56, 96, 238), inset: pm(0, 0, 0, 120), line: rgb(0x2A, 0x3A, 0x63), text: rgb(0xEC, 0xF1, 0xFF), muted: rgb(0x93, 0xA3, 0xC6), accent: rgb(0x9C, 0xC3, 0xFF), wash: rgb(0x3A, 0x7B, 0xE8), pill_a: rgb(0x3D, 0x95, 0xFF), pill_b: rgb(0x16, 0x4C, 0xC4), glow: 0.8, flat: false, mono: false },
        light: Palette { bg: rgb(0xEC, 0xE9, 0xD8), bg_top: rgb(0x8F, 0xB4, 0xF0), panel: rgb(0xFF, 0xFF, 0xFF), card: pm(255, 255, 255, 225), card_hi: pm(225, 236, 252, 245), inset: pm(0, 0, 0, 18), line: rgb(0xAC, 0xA8, 0x99), text: rgb(0x00, 0x00, 0x00), muted: rgb(0x55, 0x55, 0x55), accent: rgb(0x0A, 0x24, 0x6A), wash: rgb(0x31, 0x6A, 0xC5), pill_a: rgb(0x3C, 0x9A, 0x3C), pill_b: rgb(0x1F, 0x6E, 0x1F), glow: 0.55, flat: false, mono: false },
    },
    Theme {
        key: "terminal",
        name: "Terminal",
        blurb: "Phosphor green, all monospace",
        dark: Palette { bg: rgb(0x00, 0x00, 0x00), bg_top: rgb(0x00, 0x1E, 0x08), panel: rgb(0x03, 0x0A, 0x05), card: pm(4, 16, 8, 225), card_hi: pm(8, 34, 16, 240), inset: pm(0, 0, 0, 140), line: rgb(0x10, 0x3A, 0x1A), text: rgb(0xB6, 0xF5, 0xC3), muted: rgb(0x4E, 0x9A, 0x62), accent: rgb(0x33, 0xFF, 0x66), wash: rgb(0x22, 0xC5, 0x5E), pill_a: rgb(0x1A, 0x7A, 0x36), pill_b: rgb(0x0B, 0x3D, 0x1A), glow: 0.5, flat: false, mono: true },
        light: Palette { bg: rgb(0xEE, 0xF4, 0xEC), bg_top: rgb(0xD6, 0xEB, 0xD2), panel: rgb(0xFA, 0xFD, 0xF9), card: pm(250, 253, 249, 225), card_hi: pm(222, 238, 220, 245), inset: pm(0, 0, 0, 16), line: rgb(0xC8, 0xDC, 0xC6), text: rgb(0x0F, 0x3D, 0x1E), muted: rgb(0x4F, 0x74, 0x58), accent: rgb(0x0B, 0x6B, 0x2A), wash: rgb(0x16, 0xA3, 0x4A), pill_a: rgb(0x1F, 0x8A, 0x45), pill_b: rgb(0x0F, 0x5C, 0x2B), glow: 0.4, flat: false, mono: true },
    },
];

static CUR: AtomicUsize = AtomicUsize::new(0);
static LIGHT: AtomicBool = AtomicBool::new(false);

/// The theme in use, in the current mode
pub fn pal() -> &'static Palette {
    THEMES[CUR.load(Ordering::Relaxed).min(THEMES.len() - 1)].mode(LIGHT.load(Ordering::Relaxed))
}
/// Switches theme by key ("vines", "midnight"…); unknown keys fall back to Vines
pub fn set(key: &str) {
    CUR.store(THEMES.iter().position(|t| t.key == key).unwrap_or(0), Ordering::Relaxed);
}
pub fn set_light(on: bool) {
    LIGHT.store(on, Ordering::Relaxed);
}
pub fn is_light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}

pub fn bg() -> Color32 {
    pal().bg
}
pub fn panel() -> Color32 {
    pal().panel
}
pub fn card() -> Color32 {
    pal().card
}
pub fn card_hi() -> Color32 {
    pal().card_hi
}
pub fn inset() -> Color32 {
    pal().inset
}
pub fn line() -> Color32 {
    pal().line
}
pub fn text() -> Color32 {
    pal().text
}
pub fn muted() -> Color32 {
    pal().muted
}
pub fn accent() -> Color32 {
    pal().accent
}
pub fn wash() -> Color32 {
    pal().wash
}
pub fn pill_a() -> Color32 {
    pal().pill_a
}
pub fn pill_b() -> Color32 {
    pal().pill_b
}
/// Thin outline of the selected-tab pill, a lighter shade of the theme's pill colour
pub fn pill_edge() -> Color32 {
    mix(pal().pill_a, Color32::WHITE, 0.4).gamma_multiply(0.5)
}

// ── Meaning colours: the same in every theme ──
pub const RED: Color32 = Color32::from_rgb(0xFF, 0x4D, 0x3A);
pub const AMBER: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B);
/// Relative words ("Today", "Yesterday", "~ 5 min"): soft grey, they're hints not data
pub fn rel() -> Color32 {
    if is_light() {
        rgb(0x6B, 0x76, 0x85)
    } else {
        rgb(0x9A, 0xA5, 0xB1)
    }
}
/// RAP in silver (slate on light backgrounds): value is gold, so the two never look alike
pub fn rap() -> Color32 {
    if is_light() {
        rgb(0x5B, 0x69, 0x7D)
    } else {
        rgb(0xCB, 0xD5, 0xE1)
    }
}
/// Dates and clock times: soft tints by default (they're everywhere, so they shouldn't shout),
/// editable in Settings → Appearance
pub const DEFAULT_DATE: [u8; 3] = [0xC8, 0xAC, 0x92];
pub const DEFAULT_TIME: [u8; 3] = [0x9C, 0xC2, 0xC9];
const fn pack(c: [u8; 3]) -> u32 {
    ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32
}
fn unpack(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
static DATE_C: AtomicU32 = AtomicU32::new(pack(DEFAULT_DATE));
static TIME_C: AtomicU32 = AtomicU32::new(pack(DEFAULT_TIME));
/// In light mode the soft tints are darkened, or they'd vanish on white
pub fn date() -> Color32 {
    let c = unpack(DATE_C.load(Ordering::Relaxed));
    if is_light() {
        mix(c, Color32::BLACK, 0.5)
    } else {
        c
    }
}
pub fn time() -> Color32 {
    let c = unpack(TIME_C.load(Ordering::Relaxed));
    if is_light() {
        mix(c, Color32::BLACK, 0.5)
    } else {
        c
    }
}
pub fn set_date_time(d: [u8; 3], t: [u8; 3]) {
    DATE_C.store(pack(d), Ordering::Relaxed);
    TIME_C.store(pack(t), Ordering::Relaxed);
}
/// Links (always underlined, with a link icon)
pub const LINK: Color32 = Color32::from_rgb(0x60, 0xA5, 0xFA);
/// Value and Robux (a deeper gold on light backgrounds, so it stays readable)
pub fn gold() -> Color32 {
    if is_light() {
        rgb(0xB4, 0x82, 0x00)
    } else {
        rgb(0xFA, 0xCC, 0x15)
    }
}
pub const VERIFIED: Color32 = Color32::from_rgb(0x60, 0xA5, 0xFA);
/// Discord status dots
pub const DC_ONLINE: Color32 = Color32::from_rgb(0x23, 0xA5, 0x5A);
pub const DC_IDLE: Color32 = Color32::from_rgb(0xF0, 0xB2, 0x32);
pub const DC_DND: Color32 = Color32::from_rgb(0xF2, 0x3F, 0x43);
/// Status dots
pub const STATUS_ONLINE: Color32 = Color32::from_rgb(0x3B, 0x82, 0xF6);
pub const STATUS_GAME: Color32 = Color32::from_rgb(0x22, 0xC5, 0x5E);
pub const STATUS_STUDIO: Color32 = Color32::from_rgb(0xFF, 0x8A, 0x3D);
/// Offline / unknown: one neutral grey in every theme and mode (never the theme's muted colour)
pub const STATUS_OFFLINE: Color32 = Color32::from_rgb(0x8B, 0x90, 0x98);

pub fn cat_color(c: Cat) -> Color32 {
    match c {
        Cat::Friends => Color32::from_rgb(0x22, 0xC5, 0x5E),
        Cat::Counts => Color32::from_rgb(0x14, 0xB8, 0xA6),
        Cat::Profile => AMBER,
        Cat::Groups => Color32::from_rgb(0xA8, 0x55, 0xF7),
        Cat::Avatar => Color32::from_rgb(0xEC, 0x48, 0x99),
        Cat::Badges => Color32::from_rgb(0xFB, 0x71, 0x85),
        Cat::Trading => gold(),
        Cat::Presence => Color32::from_rgb(0x3B, 0x82, 0xF6),
        Cat::Discord => Color32::from_rgb(0x58, 0x65, 0xF2),
        Cat::DiscordLive => Color32::from_rgb(0x9B, 0xA3, 0xFF),
        Cat::Me => Color32::from_rgb(0x38, 0xBD, 0xF8),
        Cat::System => Color32::from_rgb(0x85, 0x91, 0x89),
    }
}

/// Sets egui's colours and spacing for the current theme (call again after switching)
pub fn apply(ctx: &egui::Context) {
    let p = pal();
    let mut v = if is_light() { Visuals::light() } else { Visuals::dark() };
    // Panels are see-through: the background painted behind everything shows
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = p.panel;
    v.window_stroke = Stroke::new(1.0_f32, p.line);
    v.window_corner_radius = egui::CornerRadius::same(12);
    v.extreme_bg_color = mix(p.inset, p.card, 0.25);
    v.faint_bg_color = p.card;
    v.override_text_color = Some(p.text);
    v.hyperlink_color = LINK;
    v.selection.bg_fill = mix(p.panel, p.wash, 0.35);
    v.selection.stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.line);
    let fill = mix(p.card, p.wash.gamma_multiply(0.9), 0.08);
    let hover = mix(p.card_hi, p.wash, 0.14);
    let press = mix(p.card_hi, p.wash, 0.26);
    for (w, f) in [(&mut v.widgets.inactive, fill), (&mut v.widgets.hovered, hover), (&mut v.widgets.active, press), (&mut v.widgets.open, hover)] {
        w.bg_fill = f;
        w.weak_bg_fill = f;
        w.corner_radius = egui::CornerRadius::same(8);
    }
    v.widgets.noninteractive.corner_radius = egui::CornerRadius::same(8);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.line);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.wash.gamma_multiply(0.7));
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.wash);
    // Buttons grow a little under the mouse
    v.widgets.hovered.expansion = 1.0;
    v.widgets.active.expansion = 0.5;
    ctx.set_visuals(v);

    let mut style = (*ctx.style()).clone();
    // Terminal uses monospace for everything
    let font = |size: f32| if p.mono { FontId::monospace(size - 1.0) } else { FontId::proportional(size) };
    style.text_styles.insert(TextStyle::Body, font(14.5));
    style.text_styles.insert(TextStyle::Button, font(14.5));
    style.text_styles.insert(TextStyle::Heading, font(22.0));
    style.text_styles.insert(TextStyle::Small, font(12.0));
    style.text_styles.insert(TextStyle::Monospace, FontId::monospace(13.5));
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    // Collapsing sections, tooltips and the like animate a bit slower than egui's default
    style.animation_time = 0.18;
    ctx.set_style(style);
}

// ── Gradients and glows ────────────────────────────────────────

/// Blends two (premultiplied) colours
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// Outline of a rounded rectangle, clockwise from the top-right corner
fn rounded_points(rect: Rect, r: f32) -> Vec<Pos2> {
    let r = r.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    if r < 0.5 {
        return vec![rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
    }
    let seg = 6;
    let corners = [
        (rect.right_top() + egui::vec2(-r, r), -90.0_f32),
        (rect.right_bottom() + egui::vec2(-r, -r), 0.0),
        (rect.left_bottom() + egui::vec2(r, -r), 90.0),
        (rect.left_top() + egui::vec2(r, r), 180.0),
    ];
    let mut v = Vec::with_capacity(4 * (seg + 1));
    for (c, a0) in corners {
        for i in 0..=seg {
            let a = (a0 + 90.0 * i as f32 / seg as f32).to_radians();
            v.push(c + egui::vec2(a.cos(), a.sin()) * r);
        }
    }
    v
}

/// Rounded rectangle with a linear gradient along `dir`: `a` at the start, `b` at the far side.
/// Drawn as a fan from the centre, which is exact for a linear gradient, so the corners stay round.
pub fn grad_shape(rect: Rect, r: f32, a: Color32, b: Color32, dir: Vec2) -> Shape {
    let dir = if dir.length() < 0.001 { egui::vec2(1.0, 0.0) } else { dir.normalized() };
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for c in [rect.left_top(), rect.right_top(), rect.left_bottom(), rect.right_bottom()] {
        let d = c.to_vec2().dot(dir);
        lo = lo.min(d);
        hi = hi.max(d);
    }
    let col = |p: Pos2| mix(a, b, (p.to_vec2().dot(dir) - lo) / (hi - lo).max(1.0));
    let pts = rounded_points(rect, r);
    let mut m = Mesh::default();
    m.colored_vertex(rect.center(), col(rect.center()));
    for p in &pts {
        m.colored_vertex(*p, col(*p));
    }
    let n = pts.len() as u32;
    for i in 0..n {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    Shape::mesh(m)
}

/// Soft round glow that fades out to nothing at `radius`
pub fn glow_shape(c: Pos2, radius: f32, col: Color32) -> Shape {
    let rings = [(0.0_f32, 1.0_f32), (0.3, 0.6), (0.6, 0.22), (1.0, 0.0)];
    let seg = 48;
    let mut m = Mesh::default();
    m.colored_vertex(c, col);
    for (rf, af) in &rings[1..] {
        for i in 0..seg {
            let a = (i as f32 / seg as f32) * std::f32::consts::TAU;
            m.colored_vertex(c + egui::vec2(a.cos(), a.sin()) * radius * *rf, col.gamma_multiply(*af));
        }
    }
    // centre fan
    for i in 0..seg {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % seg);
    }
    // rings
    for ring in 0..2u32 {
        let base = 1 + ring * seg;
        for i in 0..seg {
            let j = (i + 1) % seg;
            m.add_triangle(base + i, base + j, base + seg + i);
            m.add_triangle(base + j, base + seg + j, base + seg + i);
        }
    }
    Shape::mesh(m)
}

/// The background: mostly the theme's black, with its colour glowing in from the top-left
/// (where the title sits) and a faint answer from the bottom-right
pub fn paint_background(ctx: &egui::Context) {
    let rect = ctx.screen_rect();
    let p = pal();
    let painter: Painter = ctx.layer_painter(egui::LayerId::background());
    painter.rect_filled(rect, 0, p.bg);
    let big = rect.width().max(rect.height());
    painter.add(glow_shape(rect.left_top(), big * 0.85, p.bg_top.gamma_multiply(p.glow)));
    painter.add(glow_shape(rect.left_top() + egui::vec2(120.0, 20.0), big * 0.45, p.accent.gamma_multiply(0.06 * p.glow)));
    painter.add(glow_shape(rect.right_bottom(), big * 0.5, p.bg_top.gamma_multiply(0.35 * p.glow)));
}

/// Loading placeholder: a soft block with a shine sweeping across it. The sweep follows the
/// screen, not the block, so every placeholder on screen shines together.
pub fn shimmer(ui: &egui::Ui, rect: Rect, r: f32) {
    let p = ui.painter_at(rect);
    p.rect_filled(rect, r, mix(card_hi(), inset(), 0.25));
    let t = ui.ctx().input(|i| i.time) as f32;
    let period = 1.5;
    let ph = (t % period) / period;
    let screen = ui.ctx().screen_rect();
    let band = 170.0;
    let cx = screen.left() - band + ph * (screen.width() + 2.0 * band);
    let hl = Color32::WHITE.gamma_multiply(if is_light() { 0.6 } else { 0.075 });
    let left = Rect::from_min_max(egui::pos2(cx - band, rect.top()), egui::pos2(cx, rect.bottom()));
    let right = Rect::from_min_max(egui::pos2(cx, rect.top()), egui::pos2(cx + band, rect.bottom()));
    if left.intersects(rect) || right.intersects(rect) {
        p.add(grad_shape(left, 0.0, Color32::TRANSPARENT, hl, egui::vec2(1.0, 0.0)));
        p.add(grad_shape(right, 0.0, hl, Color32::TRANSPARENT, egui::vec2(1.0, 0.0)));
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
}

/// Thin line that fades from `col` on the left to nothing on the right
pub fn fade_line(p: &Painter, left: Pos2, width: f32, col: Color32) {
    let r = Rect::from_min_size(left - egui::vec2(0.0, 0.5), egui::vec2(width, 1.0));
    p.add(grad_shape(r, 0.0, col, Color32::TRANSPARENT, egui::vec2(1.0, 0.0)));
}

pub fn dc_status(status: &str) -> (Color32, &'static str) {
    match status {
        "online" => (DC_ONLINE, "Online"),
        "idle" => (DC_IDLE, "Idle"),
        "dnd" => (DC_DND, "Do Not Disturb"),
        "" => (STATUS_OFFLINE, "Unknown"),
        _ => (STATUS_OFFLINE, "Offline"),
    }
}
