// ═══════════════════════════════════════════════════════════════
//  Watchtower: watches Roblox people (and Discord later) and
//  tells you what changed, with exact times and dates.
// ═══════════════════════════════════════════════════════════════
#![cfg_attr(windows, windows_subsystem = "windows")]

mod bridge;
mod icons;
mod me_tab;
mod model;
mod roblox;
mod sys;
mod theme;
mod worker;

use eframe::egui::{self, Align, Button, Frame, Layout, Margin, RichText, ScrollArea, Sense, TextEdit, Ui};
use model::*;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use worker::{SharedRef, Wake};

// ── Start ──────────────────────────────────────────────────────

fn main() -> eframe::Result {
    // If anything ever panics, write it to crash.log in the data folder
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("[{}] {info}\n", fmt_full(now()));
        let path = data_dir().join("crash.log");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = std::io::Write::write_all(&mut f, msg.as_bytes());
        }
    }));
    let minimized = std::env::args().any(|a| a == "--minimized");
    let icon_png = include_bytes!("../assets/icon.png");
    sys::first_run_setup(icon_png);

    let shared: SharedRef = Arc::new(Mutex::new(Shared::load()));
    let wake = Arc::new(Wake::default());
    worker::spawn(shared.clone(), wake.clone());
    bridge::spawn(shared.clone());

    let mut vp = egui::ViewportBuilder::default()
        .with_title("Watchtower")
        .with_inner_size([1140.0, 760.0])
        .with_min_inner_size([800.0, 520.0])
        // Our own title bar: tabs and window buttons live in the app's top bar
        .with_decorations(false);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(icon_png) {
        vp = vp.with_icon(Arc::new(icon));
    }
    {
        let s = shared.lock().unwrap();
        theme::set(&s.state.settings.theme);
        theme::set_light(s.state.settings.light);
        theme::set_date_time(s.state.settings.date_color, s.state.settings.time_color);
        if s.state.settings.autostart {
            sys::set_autostart(true);
        }
    }
    let options = eframe::NativeOptions { viewport: vp, ..Default::default() };
    eframe::run_native(
        "Watchtower",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            let scale = shared.lock().unwrap().state.settings.ui_scale;
            cc.egui_ctx.set_zoom_factor(if (50..=200).contains(&scale) { scale as f32 / 100.0 } else { 1.0 });
            theme::apply(&cc.egui_ctx);
            shared.lock().unwrap().ctx = Some(cc.egui_ctx.clone());
            worker::spawn_icon_thread(shared.clone());
            Ok(Box::new(App::new(shared, wake, minimized)))
        }),
    )
}

/// egui's built-in font misses many characters (arrows, ●, fancy Unicode names, Chinese, Japanese,
/// Korean…), which showed as squares. Windows' own fonts are added behind it as fallbacks.
fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let dir = std::env::var("WINDIR").map(|w| std::path::PathBuf::from(w).join("Fonts")).unwrap_or_else(|_| std::path::PathBuf::from("C:\\Windows\\Fonts"));
    // (name, file, index inside a .ttc collection)
    let list = [
        ("segoe", "segoeui.ttf", 0),        // Latin, Greek, Cyrillic, Arabic, Hebrew, arrows, − and the like
        ("segoe_sym", "seguisym.ttf", 0),   // symbols: ● ☐ ✓ ★ arrows, box drawing, music, chess…
        ("cambria_math", "cambria.ttc", 1), // 𝓯𝓪𝓷𝓬𝔂 𝕝𝕖𝕥𝕥𝕖𝕣𝕤 people use in names
        ("malgun", "malgun.ttf", 0),        // Korean
        ("yahei", "msyh.ttc", 0),           // Chinese and Japanese
    ];
    for (name, file, index) in list {
        if let Ok(bytes) = std::fs::read(dir.join(file)) {
            let mut fd = egui::FontData::from_owned(bytes);
            fd.index = index;
            fonts.font_data.insert(name.to_string(), Arc::new(fd));
            for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(fam).or_default().push(name.to_string());
            }
        }
    }
    ctx.set_fonts(fonts);
}

// ── App state (window only) ────────────────────────────────────

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Timeline,
    Me,
    People,
    Trading,
    DcLive,
    DcSetup,
    Settings,
}

const TAB_KEYS: [&str; 6] = ["timeline", "me", "people", "trading", "dc_live", "dc_setup"];

fn tab_key(t: Tab) -> Option<&'static str> {
    match t {
        Tab::Timeline => Some("timeline"),
        Tab::Me => Some("me"),
        Tab::People => Some("people"),
        Tab::Trading => Some("trading"),
        Tab::DcLive => Some("dc_live"),
        Tab::DcSetup => Some("dc_setup"),
        Tab::Settings => None,
    }
}

/// Which platform tab an event belongs to
fn event_tab(e: &Event) -> Option<&'static str> {
    match e.kind.cat() {
        Cat::System => None,
        Cat::Me => Some("me"),
        Cat::Trading => Some("trading"),
        Cat::DiscordLive => Some("dc_live"),
        Cat::Discord => Some("dc_live"),
        _ => Some("people"),
    }
}

/// Little red dot in the top-right corner of something
fn unread_dot(ui: &Ui, rect: egui::Rect) {
    let c = rect.right_top() + egui::vec2(-3.0, 3.0);
    // Pops in when it first appears
    let k = egui::Id::new(("dot", (rect.right() as i32) / 4, (rect.top() as i32) / 4));
    let a = ui.ctx().animate_bool_with_time(k, true, 0.25);
    let r = 4.5 * (0.4 + 0.6 * a) + 1.2 * (a * std::f32::consts::PI).sin();
    ui.painter().add(theme::glow_shape(c, 11.0 * a, theme::RED.gamma_multiply(0.35 * a)));
    ui.painter().circle(c, r, theme::RED, egui::Stroke::new(1.5, theme::bg()));
}

/// Small red counter bubble
fn count_badge(ui: &mut Ui, n: usize) {
    if n == 0 {
        return;
    }
    let txt = if n > 99 { "99+".to_string() } else { n.to_string() };
    Frame::new().fill(theme::RED).corner_radius(8).inner_margin(Margin::symmetric(5, 0)).show(ui, |ui| {
        ui.label(RichText::new(txt).size(11.0).strong().color(egui::Color32::WHITE));
    });
}

// ── Wrapping rows ──────────────────────────────────────────────
// egui doesn't move framed widgets (cards, chips, tabs, pills) to a new line in a wrapping row:
// they run off the right edge and get cut. These two calls remember each widget's size from the
// last frame and start a new row first when it won't fit in what's left of this one.

fn wrap_before(ui: &mut Ui) -> egui::Id {
    let key = ui.next_auto_id().with("wrap_sz");
    if ui.layout().main_wrap && ui.layout().is_horizontal() {
        if let Some(w) = ui.ctx().data(|d| d.get_temp::<f32>(key)) {
            let at_row_start = ui.cursor().min.x <= ui.max_rect().min.x + 1.0;
            if !at_row_start && w > ui.available_size_before_wrap().x {
                ui.end_row();
            }
        }
    }
    key
}

fn wrap_after(ui: &Ui, key: egui::Id, rect: egui::Rect) {
    ui.ctx().data_mut(|d| d.insert_temp(key, rect.width()));
}

// ── Animated building blocks ───────────────────────────────────

/// Card with a soft gradient wash in `accent` from the left, and a glow that fades in under the mouse.
/// `sel` makes the wash and outline stronger (selected rows).
fn card<R>(ui: &mut Ui, accent: egui::Color32, sel: bool, margin: Margin, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    card_ex(ui, accent, sel, false, margin, add)
}

/// Same as `card`; `alt` makes it a shade brighter, for every other row of a list
fn card_ex<R>(ui: &mut Ui, accent: egui::Color32, sel: bool, alt: bool, margin: Margin, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    let wk = wrap_before(ui);
    let idx = ui.painter().add(egui::Shape::Noop);
    let inner = Frame::new().corner_radius(8).inner_margin(margin).show(ui, |ui| ui.with_layout(Layout::top_down(Align::Min), add).inner);
    let rect = inner.response.rect;
    wrap_after(ui, wk, rect);
    let hovered = ui.rect_contains_pointer(rect);
    let h = ui.ctx().animate_bool_with_time(inner.response.id.with("hov"), hovered, 0.16);
    let s = ui.ctx().animate_bool_with_time(inner.response.id.with("sel"), sel, 0.22);
    let base = theme::mix(theme::card(), theme::card_hi(), (h * 0.55 + s * 0.45).max(if alt { 0.32 } else { 0.0 }));
    let wash = if theme::pal().flat { egui::Color32::TRANSPARENT } else { accent.gamma_multiply(0.11 + 0.09 * h + 0.14 * s) };
    let mut shapes = vec![egui::Shape::rect_filled(rect, 8, base), theme::grad_shape(rect, 8.0, wash, egui::Color32::TRANSPARENT, egui::vec2(1.0, 0.25))];
    let edge = 0.45 * h + 0.55 * s;
    if edge > 0.01 {
        shapes.push(egui::Shape::rect_stroke(rect, 8, egui::Stroke::new(1.0, accent.gamma_multiply(edge)), egui::StrokeKind::Inside));
    }
    ui.painter().set(idx, egui::Shape::Vec(shapes));
    inner
}

/// Row of tabs with a green gradient pill that slides over to the selected one.
/// `before(ui, i)` can draw something in front of tab i (a platform badge). Returns each tab's rect.
fn tab_strip<T: PartialEq + Copy>(ui: &mut Ui, id: &str, cur: &mut T, items: &[(T, &str, Option<icons::Ico>)], big: bool, mut before: impl FnMut(&mut Ui, usize)) -> Vec<egui::Rect> {
    let base = egui::Id::new(("tabs", id));
    let pill = ui.painter().add(egui::Shape::Noop);
    let mut rects = Vec::new();
    let mut sel = None;
    let size = if big { 15.0 } else { 14.0 };
    let margin = if big { Margin::symmetric(13, 5) } else { Margin::symmetric(9, 4) };
    ui.horizontal_wrapped(|ui| {
        for (i, (t, n, ico)) in items.iter().enumerate() {
            before(ui, i);
            let on = *cur == *t;
            let key = base.with(i);
            // Hover uses last frame's rect, so the text colour can fade before it's drawn
            let last: Option<egui::Rect> = ui.ctx().data(|d| d.get_temp(key));
            let hovered = last.map(|r| ui.rect_contains_pointer(r)).unwrap_or(false);
            let h = ui.ctx().animate_bool_with_time(key.with("h"), hovered && !on, 0.15);
            let col = if on { egui::Color32::WHITE } else { theme::mix(theme::muted(), theme::text(), h) };
            let wk = wrap_before(ui);
            let under = ui.painter().add(egui::Shape::Noop);
            let resp = Frame::new()
                .inner_margin(margin)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if let Some(ic) = ico {
                            icons::icon(ui, *ic, col, size - 1.0, "");
                        }
                        ui.add(egui::Label::new(RichText::new(*n).size(size).color(col)).selectable(false));
                    });
                })
                .response
                .interact(Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let r = resp.rect;
            wrap_after(ui, wk, r);
            ui.ctx().data_mut(|d| d.insert_temp(key, r));
            if h > 0.01 {
                let rad = if big { r.height() / 2.0 } else { 7.0 };
                ui.painter().set(under, egui::Shape::rect_filled(r, rad as u8, theme::wash().gamma_multiply(0.10 * h)));
            }
            if resp.clicked() {
                *cur = *t;
            }
            if on {
                sel = Some(r);
            }
            rects.push(r);
        }
    });
    if let Some(r) = sel {
        // No sliding: the pill sits on the selected tab straight away
        let rr = r;
        let rad = if big { rr.height() / 2.0 } else { 7.0 };
        ui.painter().set(
            pill,
            egui::Shape::Vec(vec![
                theme::glow_shape(rr.center(), rr.width() * 0.8, theme::wash().gamma_multiply(0.10)),
                theme::grad_shape(rr, rad, theme::pill_a(), theme::pill_b(), egui::vec2(0.35, 1.0)),
                egui::Shape::rect_stroke(r, (if big { r.height() / 2.0 } else { 7.0 }) as u8, egui::Stroke::new(1.0_f32, theme::pill_edge()), egui::StrokeKind::Inside),
            ]),
        );
    }
    rects
}

/// A number that counts up the first time it shows, and glides to new values after that
fn anim_num(ui: &Ui, id: egui::Id, v: u64) -> u64 {
    let ctx = ui.ctx();
    let seen = id.with("seen");
    if !ctx.data(|d| d.get_temp::<bool>(seen)).unwrap_or(false) {
        ctx.animate_value_with_time(id, 0.0, 0.7);
        ctx.data_mut(|d| d.insert_temp(seen, true));
    }
    let a = ctx.animate_value_with_time(id, v as f32, 0.7);
    if (a - v as f32).abs() <= (v as f32 * 1e-6).max(0.5) {
        v
    } else {
        a.max(0.0) as u64
    }
}

/// Title-bar window button: 0 minimize, 1 maximize, 2 close, 3 restore
fn win_button(ui: &mut Ui, kind: u8) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(44.0, 30.0), Sense::click());
    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    let p = ui.painter();
    let close = kind == 2;
    if h > 0.01 {
        let bg = if close { egui::Color32::from_rgb(0xC4, 0x2B, 0x1C) } else { theme::card_hi() };
        p.rect_filled(rect.shrink2(egui::vec2(2.0, 1.0)), 6, bg.gamma_multiply(h));
    }
    let col = theme::mix(theme::muted(), if close { egui::Color32::WHITE } else { theme::text() }, h);
    let c = rect.center();
    let st = egui::Stroke::new(1.2_f32, col);
    match kind {
        0 => {
            p.line_segment([c + egui::vec2(-5.0, 0.0), c + egui::vec2(5.0, 0.0)], st);
        }
        1 => {
            p.rect_stroke(egui::Rect::from_center_size(c, egui::vec2(10.0, 10.0)), 2, st, egui::StrokeKind::Inside);
        }
        3 => {
            p.rect_stroke(egui::Rect::from_center_size(c + egui::vec2(-1.5, 1.5), egui::vec2(8.0, 8.0)), 2, st, egui::StrokeKind::Inside);
            p.line_segment([c + egui::vec2(-0.5, -4.5), c + egui::vec2(4.5, -4.5)], st);
            p.line_segment([c + egui::vec2(4.5, -4.5), c + egui::vec2(4.5, 0.5)], st);
        }
        _ => {
            p.line_segment([c + egui::vec2(-5.0, -5.0), c + egui::vec2(5.0, 5.0)], st);
            p.line_segment([c + egui::vec2(-5.0, 5.0), c + egui::vec2(5.0, -5.0)], st);
        }
    }
    resp
}

/// Without Windows' frame the window needs its own resize edges (and a thin border)
fn window_edges(ctx: &egui::Context) {
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)) {
        return;
    }
    let r = ctx.screen_rect();
    ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("win_border"))).rect_stroke(r, 0, egui::Stroke::new(1.0_f32, theme::line()), egui::StrokeKind::Inside);
    let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    let m = 6.0;
    let (l, rt, t, b) = (p.x <= r.left() + m, p.x >= r.right() - m, p.y <= r.top() + m, p.y >= r.bottom() - m);
    use egui::{CursorIcon as C, ResizeDirection as D};
    let dir = match (l, rt, t, b) {
        (true, _, true, _) => Some((D::NorthWest, C::ResizeNwSe)),
        (_, true, true, _) => Some((D::NorthEast, C::ResizeNeSw)),
        (true, _, _, true) => Some((D::SouthWest, C::ResizeNeSw)),
        (_, true, _, true) => Some((D::SouthEast, C::ResizeNwSe)),
        (true, _, _, _) => Some((D::West, C::ResizeHorizontal)),
        (_, true, _, _) => Some((D::East, C::ResizeHorizontal)),
        (_, _, true, _) => Some((D::North, C::ResizeVertical)),
        (_, _, _, true) => Some((D::South, C::ResizeVertical)),
        _ => None,
    };
    if let Some((d, c)) = dir {
        ctx.set_cursor_icon(c);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(d));
        }
    }
}

/// On/off switch with a sliding knob and the theme's gradient when on
fn toggle(ui: &mut Ui, on: &mut bool) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(egui::vec2(40.0, 22.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.16);
    let p = ui.painter();
    p.rect_filled(rect, 11, theme::card_hi());
    if t > 0.01 {
        p.add(theme::grad_shape(rect, 11.0, theme::pill_a().gamma_multiply(t), theme::pill_b().gamma_multiply(t), egui::vec2(1.0, 0.4)));
    }
    p.rect_stroke(rect, 11, egui::Stroke::new(1.0_f32, theme::line()), egui::StrokeKind::Inside);
    let x = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), t);
    p.circle_filled(egui::pos2(x, rect.center().y), 8.0, theme::mix(theme::muted(), egui::Color32::WHITE, t));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Switch with a label next to it (clicking the label flips it too). Used instead of checkboxes.
fn switch(ui: &mut Ui, on: &mut bool, label: impl Into<egui::WidgetText>) -> egui::Response {
    ui.horizontal(|ui| {
        let r = toggle(ui, on);
        let l = ui.add(egui::Label::new(label).sense(Sense::click()).selectable(false)).on_hover_cursor(egui::CursorIcon::PointingHand);
        let mut both = r.union(l.clone());
        if l.clicked() && ui.is_enabled() {
            *on = !*on;
            both.mark_changed();
        }
        both
    })
    .inner
}

/// Long list inside the page's own scrolling: only the rows on screen are drawn, the rest is
/// empty space of the right height (so the whole page scrolls, and huge lists stay fast).
/// `row_h` is one row's height without the gap egui adds after it.
fn virtual_rows(ui: &mut Ui, row_h: f32, n: usize, mut draw: impl FnMut(&mut Ui, std::ops::Range<usize>)) {
    let full = row_h + ui.spacing().item_spacing.y;
    let top = ui.cursor().top();
    let clip = ui.clip_rect();
    let first = (((clip.top() - top) / full).floor().max(0.0) as usize).min(n);
    let last = ((((clip.bottom() - top) / full).ceil().max(0.0)) as usize + 1).min(n).max(first);
    if first > 0 {
        ui.add_space(first as f32 * full);
    }
    draw(ui, first..last);
    if last < n {
        ui.add_space((n - last) as f32 * full);
    }
}

/// Look of the centred pop-ups (the rest of the window is dimmed behind them)
fn modal_frame(ctx: &egui::Context) -> Frame {
    Frame::popup(&ctx.style()).fill(theme::panel()).stroke(egui::Stroke::new(1.0_f32, theme::line())).corner_radius(14).inner_margin(Margin::same(20))
}

/// Shimmering placeholder block while something loads
fn skeleton(ui: &mut Ui, size: egui::Vec2, r: f32) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    theme::shimmer(ui, rect, r);
}

/// A few shimmering text lines of different lengths
fn skeleton_lines(ui: &mut Ui, n: usize, width: f32) {
    for i in 0..n {
        skeleton(ui, egui::vec2(width * [1.0, 0.78, 0.55][i % 3], 12.0), 6.0);
        ui.add_space(3.0);
    }
}

/// Small on/off chip with a coloured dot (filters)
fn filter_chip(ui: &mut Ui, on: bool, label: &str, col: egui::Color32) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(label.to_string(), egui::FontId::proportional(12.5), if on { theme::text() } else { theme::muted() });
    let size = egui::vec2(galley.size().x + 28.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    if on {
        p.rect_filled(rect, 12, col.gamma_multiply(0.20));
        p.rect_stroke(rect, 12, egui::Stroke::new(1.0_f32, col.gamma_multiply(0.6)), egui::StrokeKind::Inside);
    } else {
        p.rect_stroke(rect, 12, egui::Stroke::new(1.0_f32, theme::line()), egui::StrokeKind::Inside);
    }
    p.circle_filled(egui::pos2(rect.left() + 12.0, rect.center().y), 4.0, if on { col } else { col.gamma_multiply(0.4) });
    p.galley(egui::pos2(rect.left() + 20.0, rect.center().y - galley.size().y / 2.0), galley, theme::text());
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// One setting: title and a short explanation on the left, the control on the right
fn setting_row(ui: &mut Ui, title: &str, desc: &str, control: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 240.0).max(220.0);
        ui.vertical(|ui| {
            ui.set_width(w);
            ui.label(RichText::new(title).strong());
            if !desc.is_empty() {
                ui.label(RichText::new(desc).small().color(theme::muted()));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
    ui.add_space(4.0);
}

/// A settings group: icon, title and what it's for, then its rows
fn settings_section(ui: &mut Ui, ico: icons::Ico, title: &str, desc: &str, accent: egui::Color32, add: impl FnOnce(&mut Ui)) {
    card(ui, accent, false, Margin::same(16), |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), Sense::hover());
            ui.painter().rect_filled(rect, 9, accent.gamma_multiply(0.16));
            icons::paint(&ui.painter_at(rect), rect.center(), 19.0, ico, accent);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).size(17.0).strong());
                ui.label(RichText::new(desc).small().color(theme::muted()));
            });
        });
        ui.add_space(10.0);
        add(ui);
    });
    ui.add_space(10.0);
}

/// What each notification category covers, in plain words
fn cat_desc(c: Cat) -> &'static str {
    match c {
        Cat::Friends => "Friends added, removed or banned",
        Cat::Counts => "New and lost followers, follow count changes",
        Cat::Profile => "Username, display name, bio, account bans",
        Cat::Groups => "Joined or left a group, role changes",
        Cat::Avatar => "Changed what they wear",
        Cat::Badges => "Earned a badge",
        Cat::Trading => "Your trades, limiteds gained or lost",
        Cat::Presence => "Came online, went offline, joined a game",
        Cat::Discord => "Discord friends and servers (removed you, kicked…)",
        Cat::DiscordLive => "Discord status, games, music and voice of watched people",
        Cat::Me => "Your account: friend requests, new logins, Robux sales",
        Cat::System => "Started or stopped tracking someone",
    }
}

/// 90 → "1 min 30 s"
fn human_secs(s: u64) -> String {
    match (s / 60, s % 60) {
        (0, x) => format!("{x} s"),
        (m, 0) => format!("{m} min"),
        (m, x) => format!("{m} min {x} s"),
    }
}

/// Big animated number with a label, on a card washed in `accent`
fn stat_tile(ui: &mut Ui, id: impl std::hash::Hash, v: Option<u64>, prefix: &str, label: &str, value_col: egui::Color32, accent: egui::Color32) {
    let id = egui::Id::new(("stat", id));
    card(ui, accent, false, Margin::symmetric(14, 8), |ui| {
        ui.vertical(|ui| {
            let txt = match v {
                Some(v) => format!("{prefix}{}", num(anim_num(ui, id, v))),
                None => "…".to_string(),
            };
            ui.label(RichText::new(txt).size(19.0).strong().color(value_col));
            ui.label(RichText::new(label).small().color(theme::muted()));
        });
    });
}

/// Things clicked in lists that change links (applied after drawing)
enum LinkAct {
    Link(String, u64),
    Unlink(String),
    Reject(String, u64),
    Open(u64),
}

#[derive(PartialEq, Clone, Copy)]
enum TTab {
    Inbound,
    Outbound,
    Completed,
    Inactive,
    Limiteds,
}

#[derive(PartialEq, Clone, Copy)]
enum PTab {
    Overview,
    Activity,
    Inventory,
    Friends,
    Followers,
    Following,
    Groups,
    Avatar,
    Watch,
}

#[derive(PartialEq, Clone, Copy)]
enum Range {
    Day,
    Week,
    Month,
    All,
}

struct App {
    sh: SharedRef,
    wake: Arc<Wake>,
    tab: Tab,
    ptab: PTab,
    selected: Option<u64>,
    add_text: String,
    f_person: Option<u64>,
    f_cats: BTreeSet<Cat>,
    f_search: String,
    f_range: Range,
    f_limit: usize,
    friend_search: String,
    confirm_remove: Option<u64>,
    cookie_text: String,
    dc_id: String,
    dc_label: String,
    start_minimized: bool,
    first_frame: bool,
    /// Loaded profile pictures: id → (url, texture)
    heads: HashMap<u64, (String, egui::TextureHandle)>,
    head_fail: HashSet<String>,
    dc_search: String,
    trade_tab: TTab,
    trade_person: Option<u64>,
    /// Items whose sales history was already requested
    item_req: HashSet<u64>,
    /// Friend rows with Info open, and bios already requested
    info_open: HashSet<u64>,
    card_req: HashSet<u64>,
    /// Item icons loaded from items\\<id>.png (miss = icons_version when it failed)
    item_tex: HashMap<u64, egui::TextureHandle>,
    item_miss: HashMap<u64, u64>,
    /// Headshots for Info cards
    card_tex: HashMap<u64, egui::TextureHandle>,
    /// Unread counters, recomputed every frame
    unread: HashMap<&'static str, usize>,
    unread_people: HashMap<u64, usize>,
    unread_sig: u64,
    last_title: String,
    /// Join date / account age display formats (click to cycle)
    date_mode: u8,
    age_mode: u8,
    /// Full inventory of the person open in the Inventory tab (dropped when you leave)
    inv_view: Option<(u64, Arc<Mutex<InvLoad>>)>,
    inv_search: String,
    inv_filter: u8,
    inv_sort: u8,
    inv_cache_key: String,
    inv_idx: Vec<usize>,
    /// Full-body avatar picture (dropped when you leave the Avatar tab)
    avatar_tex: Option<(u64, u64, egui::TextureHandle)>,
    avatar_req: HashSet<u64>,
    /// Item icons needed this frame (handed to the icon thread)
    icons_wanted: BTreeSet<u64>,
    /// What's on screen, to unload heavy stuff when it changes
    last_view: Option<(u8, u8, Option<u64>)>,
    /// Profile card window
    card_for: Option<u64>,
    /// Outfit / avatar-history pictures (dropped when you leave the Avatar tab)
    pic_tex: HashMap<String, Option<egui::TextureHandle>>,
    sel_outfit: Option<u64>,
    /// Friends/followers list, sorted once (key, rows)
    list_cache: (String, Vec<(u64, FriendSeen, String)>),
    /// Me tab: sub-tab, People view (0 friends, 1 followers, 2 requests, 3 names), filters, open chat
    mtab: me_tab::MTab,
    me_view: u8,
    me_removed_only: bool,
    me_chat: Option<String>,
    me_chat_search: String,
    me_tx_filter: u8,
    me_tx_search: String,
    me_dc_filter: u8,
    /// Fade/slide when the view changes: what's on screen, and since when
    view_sig: u64,
    view_since: f64,
    /// Settings page tab, and whether the cookie box is open while already connected
    stab: u8,
    cookie_edit: bool,
    /// Height of the profile pane (long lists inside it are at most this tall)
    pane_h: f32,
    /// "Which account is yours": username to check and the words to put in the bio
    verify_name: String,
    verify_words: String,
}

impl App {
    fn new(sh: SharedRef, wake: Arc<Wake>, start_minimized: bool) -> Self {
        {
            // First run with counters: start with nothing unread
            let mut s = sh.lock().unwrap();
            if s.state.seen_tabs.is_empty() {
                let last = s.state.next_event_id;
                for k in TAB_KEYS {
                    s.state.seen_tabs.insert(k.to_string(), last);
                }
                let ids: Vec<u64> = s.state.people.iter().map(|p| p.id).collect();
                for id in ids {
                    s.state.seen_people.insert(id, last);
                }
            }
        }
        let selected = sh.lock().unwrap().state.people.iter().find(|p| !p.hidden).map(|p| p.id);
        App {
            sh,
            wake,
            tab: Tab::Timeline,
            ptab: PTab::Overview,
            selected,
            add_text: String::new(),
            f_person: None,
            f_cats: Cat::ALL.into_iter().collect(),
            f_search: String::new(),
            f_range: Range::All,
            f_limit: 150,
            friend_search: String::new(),
            confirm_remove: None,
            cookie_text: String::new(),
            dc_id: String::new(),
            dc_label: String::new(),
            start_minimized,
            first_frame: true,
            heads: HashMap::new(),
            head_fail: HashSet::new(),
            dc_search: String::new(),
            trade_tab: TTab::Inbound,
            trade_person: None,
            item_req: HashSet::new(),
            info_open: HashSet::new(),
            card_req: HashSet::new(),
            item_tex: HashMap::new(),
            item_miss: HashMap::new(),
            card_tex: HashMap::new(),
            unread: HashMap::new(),
            unread_people: HashMap::new(),
            unread_sig: u64::MAX,
            last_title: String::new(),
            date_mode: 0,
            age_mode: 0,
            inv_view: None,
            inv_search: String::new(),
            inv_filter: 0,
            inv_sort: 0,
            inv_cache_key: String::new(),
            inv_idx: Vec::new(),
            avatar_tex: None,
            avatar_req: HashSet::new(),
            icons_wanted: BTreeSet::new(),
            last_view: None,
            card_for: None,
            pic_tex: HashMap::new(),
            sel_outfit: None,
            list_cache: (String::new(), Vec::new()),
            mtab: me_tab::MTab::People,
            me_view: 0,
            me_removed_only: false,
            me_chat: None,
            me_chat_search: String::new(),
            me_tx_filter: 0,
            me_tx_search: String::new(),
            me_dc_filter: 0,
            view_sig: 0,
            view_since: 0.0,
            stab: 0,
            cookie_edit: false,
            pane_h: 600.0,
            verify_name: String::new(),
            verify_words: String::new(),
        }
    }
}

// ── Frame loop ─────────────────────────────────────────────────

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.first_frame {
            self.first_frame = false;
            if self.start_minimized {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
        }
        ctx.request_repaint_after(Duration::from_secs(3));

        let sh = self.sh.clone();
        let mut s = sh.lock().unwrap();

        // Close button minimizes so checks keep running
        if ctx.input(|i| i.viewport().close_requested()) && s.state.settings.keep_running {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }

        // ── Unread counters ──
        let latest = s.events.last().map(|e| e.id).unwrap_or(0);
        let sig = s.events.len() as u64 + s.state.seen_tabs.values().sum::<u64>() + s.state.seen_people.values().sum::<u64>();
        if sig != self.unread_sig {
            self.unread_sig = sig;
            self.unread.clear();
            self.unread_people.clear();
            let seen_tl = s.state.seen_tabs.get("timeline").copied().unwrap_or(0);
            for e in s.events.iter().rev().take(5000) {
                if e.kind == Kind::Tracking {
                    continue;
                }
                if e.id > seen_tl {
                    *self.unread.entry("timeline").or_default() += 1;
                }
                if let Some(k) = event_tab(e) {
                    if e.id > s.state.seen_tabs.get(k).copied().unwrap_or(0) {
                        *self.unread.entry(k).or_default() += 1;
                    }
                }
                if e.source == Source::Roblox && e.id > s.state.seen_people.get(&e.person_id).copied().unwrap_or(0) {
                    *self.unread_people.entry(e.person_id).or_default() += 1;
                }
            }
        }
        // Viewing a tab (or a person) marks it read
        let mut seen_changed = false;
        if let Some(k) = tab_key(self.tab) {
            let cur = s.state.seen_tabs.entry(k.to_string()).or_default();
            if *cur < latest {
                *cur = latest;
                seen_changed = true;
            }
        }
        if self.tab == Tab::People {
            if let Some(pid) = self.selected {
                let cur = s.state.seen_people.entry(pid).or_default();
                if *cur < latest {
                    *cur = latest;
                    seen_changed = true;
                }
            }
        }
        if seen_changed {
            save_state(&s.state);
        }
        let total = self.unread.get("timeline").copied().unwrap_or(0);
        let title = if total > 0 { format!("({total}) Watchtower") } else { "Watchtower".to_string() };
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }

        // Leaving a view drops its pictures and big lists (they reload from disk/net when you come back)
        let view = (self.tab as u8, self.ptab as u8, self.selected);
        if self.last_view != Some(view) {
            self.last_view = Some(view);
            self.item_tex.clear();
            self.item_miss.clear();
            self.card_tex.clear();
            self.item_req.clear();
            s.item_hist.clear();
            if !(self.tab == Tab::People && self.ptab == PTab::Inventory) {
                self.inv_view = None;
                self.inv_idx = Vec::new();
                self.inv_cache_key.clear();
            }
            if !(self.tab == Tab::People && self.ptab == PTab::Avatar) {
                self.avatar_tex = None;
                self.pic_tex.clear();
                self.sel_outfit = None;
            }
            if !(self.tab == Tab::People && matches!(self.ptab, PTab::Friends | PTab::Followers | PTab::Following)) {
                self.list_cache = (String::new(), Vec::new());
            }
        }

        theme::paint_background(ctx);
        self.top_bar(ctx, &mut s);
        if self.nav(ctx, &mut s) {
            save_state(&s.state);
        }

        // New view: fade in and slide up a little
        let sig = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (self.tab as u8, self.ptab as u8, self.mtab as u8, self.selected, self.stab).hash(&mut h);
            h.finish()
        };
        let time = ctx.input(|i| i.time);
        if sig != self.view_sig {
            self.view_sig = sig;
            self.view_since = time;
        }

        let mut changed = false;
        egui::CentralPanel::default()
            .frame(Frame::new().inner_margin(Margin::same(14)))
            .show(ctx, |ui| {
                match self.tab {
                Tab::Timeline => self.timeline(ui, &mut s),
                Tab::Me => changed |= self.me_tab(ui, &mut s),
                Tab::People => changed |= self.people(ui, &mut s),
                Tab::Trading => self.trading(ui, &mut s),
                Tab::DcLive => changed |= self.discord(ui, &mut s, true),
                Tab::DcSetup => {
                    self.tab = Tab::Settings;
                    self.stab = 3;
                }
                Tab::Settings => changed |= self.settings(ui, &mut s),
                }
            });
        self.profile_card_window(ctx, &mut s);
        changed |= self.stop_tracking_modal(ctx, &mut s);
        window_edges(ctx);
        // Hand missing item icons to the icon thread
        for a in std::mem::take(&mut self.icons_wanted) {
            if !s.icon_failed.contains(&a) {
                s.icon_want.insert(a);
            }
        }
        if changed {
            save_state(&s.state);
        }
    }
}

// ── Top bar ────────────────────────────────────────────────────

impl App {
    fn top_bar(&mut self, ctx: &egui::Context, s: &mut Shared) {
        let top = egui::TopBottomPanel::top("top").frame(Frame::new().inner_margin(Margin { left: 14, right: 2, top: 3, bottom: 3 })).show(ctx, |ui| {
            // The bar is the window's title bar: empty parts move the window, double-click maximizes.
            // Registered first, so the tabs and buttons drawn after it get the clicks.
            let drag = ui.interact(ui.max_rect(), egui::Id::new("titlebar"), Sense::click_and_drag());
            if drag.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            if drag.double_clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
            }
            ui.horizontal(|ui| {
                // Logo drawn in a box as tall as the bar, so it lines up with the title
                let (r, _) = ui.allocate_exact_size(egui::vec2(22.0, 30.0), Sense::hover());
                icons::paint(&ui.painter_at(r), r.center(), 19.0, icons::Ico::Tower, theme::accent());
                ui.add(egui::Label::new(RichText::new("Watchtower").size(16.0).strong().color(theme::accent())).selectable(false));
                // Window buttons on the far right, Settings cog just before them
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if win_button(ui, 2).on_hover_text("Close").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if win_button(ui, if maximized { 3 } else { 1 }).on_hover_text(if maximized { "Restore" } else { "Maximize" }).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                    }
                    if win_button(ui, 0).on_hover_text("Minimize").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                    ui.add_space(8.0);
                    let on = self.tab == Tab::Settings;
                    let r = icons::icon(ui, icons::Ico::Cog, if on { theme::text() } else { theme::muted() }, 19.0, "Settings");
                    let r = r.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if r.clicked() {
                        self.tab = if on { Tab::Timeline } else { Tab::Settings };
                    }
                });
            });
        });
        let lines = ctx.layer_painter(egui::LayerId::background());
        theme::fade_line(&lines, top.response.rect.left_bottom(), top.response.rect.width(), theme::accent().gamma_multiply(0.45));
        // Status bar at the bottom (so it never overlaps the tabs)
        let bottom = egui::TopBottomPanel::bottom("status").frame(Frame::new().inner_margin(Margin::symmetric(16, 5))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(!s.checking, Button::new("Check now")).clicked() {
                        self.wake.poke();
                    }
                    let status = if s.checking {
                        "Checking…".to_string()
                    } else {
                        match (s.next_cycle, s.last_cycle) {
                            (Some(n), Some(l)) => format!("Last check {}  ·  next in {} s", fmt_time(l), (n - now()).max(0)),
                            _ => "Starting…".to_string(),
                        }
                    };
                    ui.label(RichText::new(status).color(theme::muted()));
                    if !s.status.is_empty() {
                        ui.label(RichText::new(&s.status).color(theme::AMBER));
                    }
                });
            });
        });
        theme::fade_line(&lines, bottom.response.rect.left_top(), bottom.response.rect.width(), theme::wash().gamma_multiply(0.35));
    }
}

// ── Left navigation ────────────────────────────────────────────

impl App {
    /// Tabs down the left side, grouped by platform, with a pill that slides to the open one.
    /// The top button folds it down to icons only (remembered between runs). Returns true when that changed.
    fn nav(&mut self, ctx: &egui::Context, s: &mut Shared) -> bool {
        let mut changed = false;
        // Narrow window: icons only, whatever the setting says
        let narrow = ctx.screen_rect().width() < 1000.0;
        let open = ctx.animate_bool_with_time(egui::Id::new("nav_open"), !(s.state.settings.nav_collapsed || narrow), 0.2);
        let width = egui::lerp(62.0..=196.0, open);
        let panel = egui::SidePanel::left("nav").resizable(false).exact_width(width).frame(Frame::new().inner_margin(Margin { left: 10, right: 12, top: 8, bottom: 10 })).show(ctx, |ui| {
            // Fold / unfold button
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if s.state.settings.nav_collapsed { "Show names" } else { "Icons only" });
            let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.15);
            if h > 0.01 {
                ui.painter().rect_filled(rect, 9, theme::wash().gamma_multiply(0.10 * h));
            }
            let col = theme::mix(theme::muted(), theme::text(), h);
            let c = egui::pos2(rect.left() + 20.0, rect.center().y);
            for dy in [-5.0, 0.0, 5.0] {
                ui.painter().line_segment([c + egui::vec2(-7.0, dy), c + egui::vec2(7.0, dy)], egui::Stroke::new(1.6_f32, col));
            }
            if resp.clicked() {
                s.state.settings.nav_collapsed = !s.state.settings.nav_collapsed;
                changed = true;
            }
            ui.add_space(4.0);

            let groups: [(Option<Source>, Vec<(Tab, &str, icons::Ico)>); 3] = [
                (None, vec![(Tab::Timeline, "Timeline", icons::Ico::Bubble), (Tab::Me, "Me", icons::Ico::Shield)]),
                (Some(Source::Roblox), vec![(Tab::People, "People", icons::Ico::Group), (Tab::Trading, "Trading", icons::Ico::Trade)]),
                (Some(Source::Discord), vec![(Tab::DcLive, "Live", icons::Ico::StatusOn)]),
            ];
            let pill = ui.painter().add(egui::Shape::Noop);
            let mut sel: Option<egui::Rect> = None;
            let text_a = ((open - 0.35) / 0.65).clamp(0.0, 1.0);
            for (src, items) in groups {
                if let Some(src) = src {
                    ui.add_space(10.0);
                    if text_a > 0.5 {
                        ui.horizontal(|ui| {
                            ui.add_space(6.0);
                            source_badge(ui, src);
                        });
                    } else {
                        // Folded: a short line instead of the platform badge
                        let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 14.0), Sense::hover());
                        ui.painter().line_segment([egui::pos2(r.left() + 8.0, r.center().y), egui::pos2(r.right() - 8.0, r.center().y)], egui::Stroke::new(1.0_f32, theme::line()));
                    }
                    ui.add_space(2.0);
                }
                for (t, name, ico) in items {
                    let on = self.tab == t;
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), Sense::click());
                    let mut resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if text_a < 0.5 {
                        resp = resp.on_hover_text(name);
                    }
                    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered() && !on, 0.15);
                    if h > 0.01 {
                        ui.painter().rect_filled(rect, 9, theme::wash().gamma_multiply(0.10 * h));
                    }
                    let col = if on { egui::Color32::WHITE } else { theme::mix(theme::muted(), theme::text(), h) };
                    let ic = egui::pos2(rect.left() + 20.0, rect.center().y);
                    icons::paint(&ui.painter_at(rect), ic, 16.0, ico, col);
                    if text_a > 0.01 {
                        ui.painter_at(rect).text(egui::pos2(rect.left() + 38.0, rect.center().y), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(15.0), col.gamma_multiply(text_a));
                    }
                    // Unread: a count on the right, or a dot on the icon when folded
                    let n = tab_key(t).and_then(|k| self.unread.get(k).copied()).unwrap_or(0);
                    if n > 0 && !on {
                        let a = ui.ctx().animate_bool_with_time(egui::Id::new(("navdot", t as u8)), true, 0.25);
                        if text_a > 0.5 {
                            let txt = if n > 99 { "99+".to_string() } else { n.to_string() };
                            let w = 10.0 + 7.0 * txt.len() as f32;
                            let b = egui::Rect::from_center_size(egui::pos2(rect.right() - 8.0 - w / 2.0, rect.center().y), egui::vec2(w, 18.0));
                            ui.painter().add(theme::glow_shape(b.center(), 16.0 * a, theme::RED.gamma_multiply(0.3 * a)));
                            ui.painter().rect_filled(b, 9, theme::RED.gamma_multiply(a));
                            ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, txt, egui::FontId::proportional(11.5), egui::Color32::WHITE.gamma_multiply(a));
                        } else {
                            let d = ic + egui::vec2(8.0, -7.0);
                            ui.painter().circle(d, 4.0 * a, theme::RED, egui::Stroke::new(1.5_f32, theme::bg()));
                        }
                    }
                    if resp.clicked() {
                        self.tab = t;
                    }
                    if on {
                        sel = Some(rect);
                    }
                    ui.add_space(2.0);
                }
            }
            if let Some(r) = sel {
                // No sliding: the pill sits on the selected tab straight away
                let rr = r;
                ui.painter().set(
                    pill,
                    egui::Shape::Vec(vec![
                        theme::glow_shape(egui::pos2(rr.left() + 30.0, rr.center().y), 90.0, theme::wash().gamma_multiply(0.10)),
                        theme::grad_shape(rr, 9.0, theme::pill_a(), theme::pill_b(), egui::vec2(1.0, 0.6)),
                                egui::Shape::rect_stroke(r, 9, egui::Stroke::new(1.0_f32, theme::pill_edge()), egui::StrokeKind::Inside),
                    ]),
                );
            }
        });
        // Faint line between the navigation and the page
        let r = panel.response.rect;
        let p = ctx.layer_painter(egui::LayerId::background());
        p.add(theme::grad_shape(egui::Rect::from_min_max(egui::pos2(r.right() - 1.0, r.top()), egui::pos2(r.right(), r.bottom())), 0.0, theme::line(), egui::Color32::TRANSPARENT, egui::vec2(0.0, 1.0)));
        changed
    }
}

// ── Coloured date / time lines ─────────────────────────────────

enum P<'a> {
    T(&'a str),
    At(i64),
}

fn rt(s: &str, small: bool) -> RichText {
    let r = RichText::new(s);
    if small {
        r.small()
    } else {
        r
    }
}

/// "Today" / "Yesterday" for recent dates, otherwise the date
fn rel_date(ts: i64) -> String {
    let d = local(ts).date_naive();
    let today = local(now()).date_naive();
    if d == today {
        "Today".into()
    } else if Some(d) == today.pred_opt() {
        "Yesterday".into()
    } else {
        fmt_date(ts)
    }
}

/// "~ 5 min", "~ 3 h", "~ 2 d"…
fn ago(ts: i64) -> String {
    let d = (now() - ts).max(0);
    match d {
        0..=44 => "~ now".into(),
        45..=3599 => format!("~ {} min", (d + 30) / 60),
        3600..=86_399 => format!("~ {} h", (d + 1800) / 3600),
        86_400..=604_799 => format!("~ {} d", d / 86_400),
        604_800..=5_183_999 => format!("~ {} wk", d / 604_800),
        5_184_000..=31_535_999 => format!("~ {} mo", d / 2_592_000),
        _ => format!("~ {} y", d / 31_536_000),
    }
}

/// Text in grey, dates in orange, times in cyan
fn stamp_line(ui: &mut Ui, parts: &[P], small: bool) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for p in parts {
            match p {
                P::T(t) => {
                    ui.label(rt(t, small).color(theme::muted()));
                }
                P::At(ts) => {
                    let d = rel_date(*ts);
                    let col = if d == "Today" || d == "Yesterday" { theme::rel() } else { theme::date() };
                    ui.label(rt(&d, small).color(col)).on_hover_text(fmt_full(*ts));
                    ui.label(rt(&fmt_time(*ts), small).monospace().color(theme::time()));
                }
            }
        }
    });
}

fn when_parts(e: &Event) -> Vec<P<'static>> {
    if let Some(x) = e.exact {
        let label = if e.source == Source::Discord { "Exact time:" } else { "Exact time from Roblox:" };
        vec![P::T(label), P::At(x), P::T("·  noticed"), P::At(e.at)]
    } else if let Some(a) = e.after {
        vec![P::T("Happened between"), P::At(a), P::T("and"), P::At(e.at)]
    } else {
        vec![P::T("Noticed"), P::At(e.at)]
    }
}

// ── Status and profile pictures ────────────────────────────────

/// Blue = online, green = in a game, orange = in Studio, grey = offline/unknown
fn status_of(p: &Person, st: &State) -> (egui::Color32, String) {
    if !p.watch.presence {
        return (theme::STATUS_OFFLINE, "Status not watched".into());
    }
    match &p.snap.presence {
        None => (theme::STATUS_OFFLINE, "Status unknown yet".into()),
        Some(pr) => match pr.kind {
            1 => (theme::STATUS_ONLINE, "Online".into()),
            2 => {
                let name = if pr.location.is_empty() || pr.location == "Website" {
                    pr.universe.and_then(|u| st.games.get(&u).cloned()).unwrap_or_default()
                } else {
                    pr.location.clone()
                };
                (theme::STATUS_GAME, if name.is_empty() { "In a game".into() } else { format!("In game: {name}") })
            }
            3 => (theme::STATUS_STUDIO, "In Roblox Studio".into()),
            _ => (theme::STATUS_OFFLINE, "Offline".into()),
        },
    }
}

/// Round picture (or initial) with a status dot in the corner
fn avatar(ui: &mut Ui, tex: Option<&egui::TextureHandle>, label: &str, size: f32, status: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), Sense::hover());
    let painter = ui.painter_at(rect.expand(2.0));
    painter.circle_filled(rect.center(), size / 2.0, theme::card());
    match tex {
        Some(t) => {
            egui::Image::from_texture(egui::load::SizedTexture::from_handle(t)).corner_radius((size / 2.0) as u8).paint_at(ui, rect);
        }
        None => {
            let first = label.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, first, egui::FontId::proportional(size * 0.45), theme::muted());
        }
    }
    let r = (size * 0.14).max(5.0);
    let c = rect.right_bottom() - egui::vec2(r, r);
    painter.circle(c, r, status, egui::Stroke::new(2.5, theme::panel()));
}

/// Item picture (or an empty rounded square while it loads)
/// Fixed-width tiles in rows that fit the pane. egui Frames don't wrap inside
/// horizontal_wrapped (they run off the right edge), so the rows are built by hand.
/// `tile_w` is the tile's full outer width (content width + both inner margins).
fn tile_grid(ui: &mut Ui, n: usize, tile_w: f32, mut tile: impl FnMut(&mut Ui, usize)) {
    let gap = ui.spacing().item_spacing.x;
    let cols = (((ui.available_width() + gap) / (tile_w + gap)).floor() as usize).max(1);
    let mut start = 0;
    while start < n {
        ui.horizontal_top(|ui| {
            for i in start..(start + cols).min(n) {
                tile(ui, i);
            }
        });
        start += cols;
    }
}

fn icon_box(ui: &mut Ui, tex: Option<&egui::TextureHandle>, size: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), Sense::hover());
    match tex {
        Some(t) => {
            ui.painter().rect_filled(rect, 6, theme::bg());
            egui::Image::from_texture(egui::load::SizedTexture::from_handle(t)).corner_radius(6).paint_at(ui, rect.shrink(2.0));
        }
        // Picture not there yet: shimmer
        None => theme::shimmer(ui, rect, 6.0),
    }
    resp
}

impl App {
    fn item_icon(&mut self, ctx: &egui::Context, asset: u64, ver: u64) -> Option<egui::TextureHandle> {
        if let Some(t) = self.item_tex.get(&asset) {
            return Some(t.clone());
        }
        if self.item_miss.get(&asset) == Some(&ver) {
            return None;
        }
        let img = std::fs::read(icon_path(asset)).ok().and_then(|b| image::load_from_memory(&b).ok()).map(|i| i.to_rgba8());
        match img {
            Some(img) => {
                let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                let t = ctx.load_texture(format!("item{asset}"), ci, egui::TextureOptions::LINEAR);
                self.item_tex.insert(asset, t.clone());
                Some(t)
            }
            None => {
                self.item_miss.insert(asset, ver);
                self.icons_wanted.insert(asset);
                None
            }
        }
    }

    /// "Joined Roblox <date> · <age>": click the date or the age to switch formats
    fn join_line(&mut self, ui: &mut Ui, created: i64, extra: &str) {
        let secs = (now() - created).max(0) as f64;
        let days = secs / 86_400.0;
        let (y, rem) = ((days / 365.2425).floor(), days % 365.2425);
        let (m, d) = ((rem / 30.436875).floor(), (rem % 30.436875).floor());
        let age = match self.age_mode % 6 {
            0 => format!("{:.1} yrs", days / 365.2425),
            1 => format!("{} months", num((days / 30.436875) as u64)),
            2 => format!("{} weeks", num((days / 7.0) as u64)),
            3 => format!("{} days", num(days as u64)),
            4 => format!("{} hours", num((secs / 3600.0) as u64)),
            _ => format!("{y} y {m} m {d} d"),
        };
        let hint = "Click to change format";
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new("Joined Roblox").small().color(theme::muted()));
            let mut clicked_date = false;
            match self.date_mode % 4 {
                0 => {
                    let d = rel_date(created);
                    let col = if d == "Today" || d == "Yesterday" { theme::rel() } else { theme::date() };
                    clicked_date |= ui.add(egui::Label::new(RichText::new(d).small().color(col)).sense(Sense::click())).on_hover_text(format!("{}\n{hint}", fmt_full(created))).clicked();
                    clicked_date |= ui.add(egui::Label::new(RichText::new(fmt_time(created)).small().monospace().color(theme::time())).sense(Sense::click())).on_hover_text(hint).clicked();
                }
                mode => {
                    let txt = match mode {
                        1 => local(created).format("%-d %B %Y").to_string(),
                        2 => local(created).format("%Y-%m-%d").to_string(),
                        _ => format!("{y} years, {m} months ago"),
                    };
                    clicked_date |= ui.add(egui::Label::new(RichText::new(txt).small().color(theme::date())).sense(Sense::click())).on_hover_text(hint).clicked();
                }
            }
            if clicked_date {
                self.date_mode = self.date_mode.wrapping_add(1);
            }
            ui.label(RichText::new("·").small().color(theme::muted()));
            if ui.add(egui::Label::new(RichText::new(age).small().strong().color(theme::text())).sense(Sense::click())).on_hover_text(hint).clicked() {
                self.age_mode = self.age_mode.wrapping_add(1);
            }
            if !extra.is_empty() {
                ui.label(RichText::new(extra).small().color(theme::muted()));
            }
        });
    }

    /// Headshot for an Info card (any Roblox user, file saved by load_user_card)
    fn card_head(&mut self, ctx: &egui::Context, id: u64) -> Option<egui::TextureHandle> {
        if let Some(t) = self.card_tex.get(&id) {
            return Some(t.clone());
        }
        let img = std::fs::read(head_path(id)).ok().and_then(|b| image::load_from_memory(&b).ok()).map(|i| i.to_rgba8())?;
        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
        let t = ctx.load_texture(format!("card{id}"), ci, egui::TextureOptions::LINEAR);
        self.card_tex.insert(id, t.clone());
        Some(t)
    }

    fn head(&mut self, ctx: &egui::Context, p: &Person) -> Option<egui::TextureHandle> {
        let url = p.headshot_url.as_ref()?;
        if let Some((u, t)) = self.heads.get(&p.id) {
            if u == url {
                return Some(t.clone());
            }
        }
        if self.head_fail.contains(url) {
            return None;
        }
        let loaded = std::fs::read(head_path(p.id)).ok().and_then(|b| image::load_from_memory_with_format(&b, image::ImageFormat::Png).ok()).map(|i| i.to_rgba8());
        let Some(img) = loaded else {
            self.head_fail.insert(url.clone());
            return None;
        };
        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
        let t = ctx.load_texture(format!("head{}", p.id), ci, egui::TextureOptions::LINEAR);
        self.heads.insert(p.id, (url.clone(), t.clone()));
        Some(t)
    }
}

// ── Tags: icons for friend / verified / banned, pills for the rest ──

#[derive(Clone, Copy)]
enum Icon {
    Friend,
    Verified,
    Banned,
}

enum Tag {
    Pill(&'static str, egui::Color32),
    /// Plain bold text, no outline
    Text(&'static str, egui::Color32),
    Icon(Icon),
}

fn pill_list(st: &State, id: u64) -> Vec<Tag> {
    let mut out = Vec::new();
    let me = st.people.iter().find(|p| p.me);
    if me.is_some_and(|m| m.id == id) {
        out.push(Tag::Text("YOU", theme::RED));
    } else if me.and_then(|m| m.snap.friends.as_ref()).is_some_and(|f| f.contains_key(&id)) {
        out.push(Tag::Icon(Icon::Friend));
    }
    if let Some(f) = st.flags.get(&id) {
        if f.verified {
            out.push(Tag::Icon(Icon::Verified));
        }
        if f.banned {
            out.push(Tag::Icon(Icon::Banned));
        } else if f.deleted {
            out.push(Tag::Pill("Deleted", theme::muted()));
        } else if f.inactive {
            out.push(Tag::Pill("Unavailable", theme::muted()));
        }
        if f.admin {
            out.push(Tag::Pill("Roblox Admin", theme::gold()));
        }
    }
    out
}

/// Small vector icons (16 px), drawn so they look the same on every PC
fn draw_icon(ui: &mut Ui, icon: Icon) {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
    let p = ui.painter_at(rect);
    let c = rect.center();
    match icon {
        Icon::Friend => {
            // Two people, the back one dimmer
            let back = theme::text().gamma_multiply(0.5);
            for (dx, col) in [(3.0, back), (-2.0, theme::text())] {
                p.circle_filled(c + egui::vec2(dx, -3.2), 2.6, col);
                p.circle_filled(c + egui::vec2(dx, 7.4), 4.8, col);
            }
        }
        Icon::Verified => {
            // Scalloped seal: a core circle plus 8 bumps around it
            p.circle_filled(c, 5.6, theme::VERIFIED);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                p.circle_filled(c + egui::vec2(a.cos(), a.sin()) * 5.2, 2.3, theme::VERIFIED);
            }
            let pts = [c + egui::vec2(-3.0, 0.1), c + egui::vec2(-0.8, 2.3), c + egui::vec2(3.1, -2.1)];
            p.line_segment([pts[0], pts[1]], egui::Stroke::new(1.7, egui::Color32::WHITE));
            p.line_segment([pts[1], pts[2]], egui::Stroke::new(1.7, egui::Color32::WHITE));
        }
        Icon::Banned => {
            p.circle_stroke(c, 6.2, egui::Stroke::new(2.0, theme::RED));
            p.line_segment([c + egui::vec2(-4.3, -4.3), c + egui::vec2(4.3, 4.3)], egui::Stroke::new(2.0, theme::RED));
        }
    }
    resp.on_hover_text(match icon {
        Icon::Friend => "Your friend",
        Icon::Verified => "Verified",
        Icon::Banned => "Banned",
    });
}

fn draw_pills(ui: &mut Ui, list: &[Tag]) {
    for tag in list {
        match tag {
            Tag::Icon(i) => draw_icon(ui, *i),
            Tag::Pill(text, col) => text_pill(ui, text, *col),
            Tag::Text(text, col) => {
                ui.label(RichText::new(*text).small().strong().color(*col));
            }
        }
    }
}

fn text_pill(ui: &mut Ui, text: &str, col: egui::Color32) {
    let wk = wrap_before(ui);
    let r = Frame::new()
        .stroke(egui::Stroke::new(1.0, col))
        .corner_radius(10)
        .inner_margin(Margin::symmetric(7, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().strong().color(col));
        });
    wrap_after(ui, wk, r.response.rect);
}

// ── Source badge, Discord status pill, device icons ────────────

/// Small filled tag saying where an event came from
fn source_badge(ui: &mut Ui, src: Source) {
    let (text, fill, fg) = match src {
        Source::Roblox => ("ROBLOX", egui::Color32::from_rgb(0xE8, 0xEC, 0xF0), egui::Color32::from_rgb(0x10, 0x14, 0x18)),
        Source::Discord => ("DISCORD", theme::cat_color(Cat::Discord), egui::Color32::WHITE),
    };
    let wk = wrap_before(ui);
    let r = Frame::new().fill(fill).corner_radius(4).inner_margin(Margin::symmetric(5, 0)).show(ui, |ui| {
        ui.label(RichText::new(text).size(10.0).strong().color(fg));
    });
    wrap_after(ui, wk, r.response.rect);
}

/// Discord status as a pill with a dot (Online / Idle / Do Not Disturb / Offline)
fn status_pill(ui: &mut Ui, col: egui::Color32, label: &str) {
    let wk = wrap_before(ui);
    let r = Frame::new()
        .fill(theme::inset())
        .corner_radius(10)
        .inner_margin(Margin::symmetric(7, 1))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, col);
                ui.label(RichText::new(label).small().strong().color(col));
            });
        });
    wrap_after(ui, wk, r.response.rect);
}

/// Desktop / mobile / browser icons, drawn (16 px)
fn device_icon(ui: &mut Ui, device: &str, col: egui::Color32) {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
    let p = ui.painter_at(rect);
    let c = rect.center();
    let st = egui::Stroke::new(1.5, col);
    let tip = match device {
        "desktop" => {
            let screen = egui::Rect::from_center_size(c + egui::vec2(0.0, -1.5), egui::vec2(12.0, 8.0));
            p.rect_stroke(screen, 1, st, egui::StrokeKind::Inside);
            p.line_segment([c + egui::vec2(0.0, 2.5), c + egui::vec2(0.0, 5.0)], st);
            p.line_segment([c + egui::vec2(-3.5, 5.5), c + egui::vec2(3.5, 5.5)], st);
            "Desktop app"
        }
        "mobile" => {
            let phone = egui::Rect::from_center_size(c, egui::vec2(7.5, 13.0));
            p.rect_stroke(phone, 2, st, egui::StrokeKind::Inside);
            p.circle_filled(c + egui::vec2(0.0, 4.2), 0.9, col);
            "Phone"
        }
        _ => {
            p.circle_stroke(c, 6.0, st);
            p.line_segment([c + egui::vec2(-6.0, 0.0), c + egui::vec2(6.0, 0.0)], st);
            let pts: Vec<egui::Pos2> = (0..24)
                .map(|i| {
                    let a = i as f32 / 24.0 * std::f32::consts::TAU;
                    c + egui::vec2(a.cos() * 2.6, a.sin() * 6.0)
                })
                .collect();
            p.add(egui::Shape::closed_line(pts, st));
            "Browser"
        }
    };
    resp.on_hover_text(tip);
}

// ── Links: icon + underline, opens in the browser ──────────────

fn ext_link(ui: &mut Ui, text: &str, url: &str) -> egui::Response {
    let r = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            icons::icon(ui, icons::Ico::Link, theme::LINK, 12.0, "");
            ui.add(egui::Label::new(RichText::new(text).small().color(theme::LINK).underline()).sense(Sense::click()))
        })
        .inner
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(url);
    if r.clicked() {
        sys::open(url);
    }
    r
}

// ── Inventory filters ──────────────────────────────────────────

/// Filter group for a Roblox asset type
fn inv_group(t: u32) -> u8 {
    match t {
        8 | 41 => 1,                                   // hats & hair
        42..=47 | 76 | 77 => 2,                        // accessories
        2 | 11 | 12 | 64..=72 => 3,                    // clothing
        17 | 18 | 79 => 4,                             // faces & heads
        19 => 5,                                       // gear
        61 => 6,                                       // emotes
        _ => 0,                                        // unknown: only under All
    }
}

fn type_name(t: u32) -> &'static str {
    match t {
        8 => "Hat",
        41 => "Hair",
        42 => "Face accessory",
        43 => "Neck",
        44 => "Shoulder",
        45 => "Front",
        46 => "Back",
        47 => "Waist",
        2 => "T-shirt",
        11 => "Shirt",
        12 => "Pants",
        64 => "T-shirt (3D)",
        65 => "Shirt (3D)",
        66 => "Pants (3D)",
        67 => "Jacket",
        68 => "Sweater",
        69 => "Shorts",
        70 => "Left shoe",
        71 => "Right shoe",
        72 => "Dress / skirt",
        76 => "Eyebrows",
        77 => "Eyelashes",
        17 => "Head",
        18 => "Face",
        79 => "Dynamic head",
        19 => "Gear",
        61 => "Emote",
        _ => "Item",
    }
}

const INV_FILTERS: [(u8, &str, icons::Ico); 8] = [
    (0, "All", icons::Ico::All),
    (7, "Limiteds", icons::Ico::Star),
    (1, "Hats & hair", icons::Ico::Hat),
    (2, "Accessories", icons::Ico::Diamond),
    (3, "Clothing", icons::Ico::Shirt),
    (4, "Faces & heads", icons::Ico::Face),
    (5, "Gear", icons::Ico::Sword),
    (6, "Emotes", icons::Ico::Emote),
];

// ── Event row (shared by Timeline and person Activity) ─────────

fn event_row(ui: &mut Ui, e: &Event, show_person: bool, i: usize) {
    // Row wash in the same colour as the event's icon
    let col = icons::for_event(e).1;
    card_ex(ui, col, false, i % 2 == 1, Margin::symmetric(10, 7), |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            icons::event_tile(ui, e);
            ui.vertical(|ui| {
                // "~ 5 min" by default; click for the exact time and the "happened between" line
                let fid = egui::Id::new(("evfull", e.id));
                let full = ui.ctx().data(|d| d.get_temp::<bool>(fid)).unwrap_or(false);
                let t = e.shown_time();
                ui.horizontal_wrapped(|ui| {
                    let label = if full { fmt_time(t) } else { ago(t) };
                    let tip = if full { "Click to shorten".to_string() } else { format!("{}\nClick to show the exact time", fmt_full(t)) };
                    let r = ui.add(egui::Label::new(RichText::new(label).monospace().strong().color(if full { theme::time() } else { theme::rel() })).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip);
                    if r.clicked() {
                        ui.ctx().data_mut(|d| d.insert_temp(fid, !full));
                    }
                    source_badge(ui, e.source);
                    ui.label(RichText::new(e.kind.cat().label()).small().color(theme::cat_color(e.kind.cat())));
                    if show_person {
                        ui.label(RichText::new(&e.person).strong());
                    }
                    // Long ones (big avatar changes…) show a short version, with Show all to expand
                    match short_text(&e.text) {
                        Some(short) => {
                            let lid = egui::Id::new(("evlong", e.id));
                            let open = ui.ctx().data(|d| d.get_temp::<bool>(lid)).unwrap_or(false);
                            ui.label(if open { e.text.as_str() } else { short.as_str() });
                            let r = ui.add(egui::Label::new(RichText::new(if open { "Show less" } else { "Show all" }).small().color(theme::LINK).underline()).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
                            if r.clicked() {
                                ui.ctx().data_mut(|d| d.insert_temp(lid, !open));
                            }
                        }
                        None => {
                            ui.label(&e.text);
                        }
                    }
                    if let Some(l) = &e.link {
                        ext_link(ui, "Open", l);
                    }
                });
                if full {
                    stamp_line(ui, &when_parts(e), true);
                }
            });
        });
    });
}

fn day_header(ui: &mut Ui, ts: i64) {
    ui.add_space(8.0);
    let rel = rel_date(ts);
    let text = if rel == "Today" || rel == "Yesterday" { rel } else { fmt_day(ts) };
    // Day headers are structure, not data: plain text colour
    ui.label(RichText::new(text).size(15.0).strong().color(theme::text())).on_hover_text(fmt_day(ts));
    ui.add_space(2.0);
}

// ── Timeline tab ───────────────────────────────────────────────

impl App {
    fn timeline(&mut self, ui: &mut Ui, s: &mut Shared) {
        // ── Search, and one Filters dropdown for everything else ──
        let all_cats: BTreeSet<Cat> = Cat::ALL.into_iter().collect();
        let person_name = |id: u64| s.state.people.iter().find(|p| p.id == id).map(|p| p.label()).unwrap_or_else(|| format!("{id}"));
        let active = self.f_person.is_some() as usize + (self.f_range != Range::All) as usize + (self.f_cats != all_cats) as usize;
        let popup_id = ui.make_persistent_id("timeline_filters");
        ui.horizontal(|ui| {
            icons::icon(ui, icons::Ico::Search, theme::muted(), 15.0, "");
            ui.add(TextEdit::singleline(&mut self.f_search).hint_text("Search names, games, groups…").desired_width(280.0));
            let label = if active > 0 { format!("Filters · {active}  ▾") } else { "Filters  ▾".to_string() };
            let btn = ui.add(Button::new(label).selected(active > 0));
            if btn.clicked() {
                ui.memory_mut(|m| m.toggle_popup(popup_id));
            }
            egui::popup_below_widget(ui, popup_id, &btn, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                // Two columns: who on the left, when + what on the right
                ui.set_width(500.0);
                let head = |ui: &mut Ui, t: &str| {
                    ui.label(RichText::new(t).size(11.0).strong().color(theme::muted()));
                };
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(170.0);
                        head(ui, "WHO");
                        ScrollArea::vertical().id_salt("flt_people").max_height(190.0).show(ui, |ui| {
                            if ui.selectable_label(self.f_person.is_none(), "Everyone").clicked() {
                                self.f_person = None;
                            }
                            for p in &s.state.people {
                                if ui.selectable_label(self.f_person == Some(p.id), p.label()).on_hover_text(format!("@{}", p.name)).clicked() {
                                    self.f_person = Some(p.id);
                                }
                            }
                        });
                    });
                    ui.add_space(14.0);
                    ui.vertical(|ui| {
                        head(ui, "WHEN");
                        tab_strip(ui, "flt_range", &mut self.f_range, &[(Range::Day, "24 h", None), (Range::Week, "7 days", None), (Range::Month, "30 days", None), (Range::All, "All", None)], false, |_, _| {});
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            head(ui, "WHAT");
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("None").clicked() {
                                    self.f_cats.clear();
                                }
                                if ui.small_button("All").clicked() {
                                    self.f_cats = all_cats.clone();
                                }
                            });
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);
                            for c in Cat::ALL {
                                let on = self.f_cats.contains(&c);
                                if filter_chip(ui, on, c.label(), theme::cat_color(c)).clicked() {
                                    if on {
                                        self.f_cats.remove(&c);
                                    } else {
                                        self.f_cats.insert(c);
                                    }
                                }
                            }
                        });
                    });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.add_enabled(active > 0, Button::new("Reset filters")).clicked() {
                        self.f_person = None;
                        self.f_range = Range::All;
                        self.f_cats = all_cats.clone();
                    }
                });
            });
            // What's filtered, in a few words
            if active > 0 {
                let mut bits = Vec::new();
                if let Some(id) = self.f_person {
                    bits.push(person_name(id));
                }
                match self.f_range {
                    Range::Day => bits.push("last 24 h".into()),
                    Range::Week => bits.push("last 7 days".into()),
                    Range::Month => bits.push("last 30 days".into()),
                    Range::All => {}
                }
                if self.f_cats != all_cats {
                    bits.push(format!("{} of {} kinds", self.f_cats.len(), all_cats.len()));
                }
                ui.label(RichText::new(bits.join("  ·  ")).small().color(theme::muted()));
                if ui.small_button("Clear").clicked() {
                    self.f_person = None;
                    self.f_range = Range::All;
                    self.f_cats = all_cats.clone();
                }
            }
        });
        ui.separator();

        let cutoff = match self.f_range {
            Range::Day => now() - 86_400,
            Range::Week => now() - 7 * 86_400,
            Range::Month => now() - 30 * 86_400,
            Range::All => i64::MIN,
        };
        let q = self.f_search.to_lowercase();
        let matches: Vec<&Event> = s
            .events
            .iter()
            .rev()
            .filter(|e| self.f_person.is_none_or(|p| e.person_id == p))
            .filter(|e| self.f_cats.contains(&e.kind.cat()))
            .filter(|e| e.shown_time() >= cutoff)
            .filter(|e| q.is_empty() || e.text.to_lowercase().contains(&q) || e.person.to_lowercase().contains(&q))
            .collect();

        if matches.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Nothing here yet").size(17.0));
                ui.label(RichText::new("Add someone in \"Roblox people\". Changes show up here with the exact date and time.").color(theme::muted()));
            });
            return;
        }

        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let mut last_day = String::new();
            for (ri, e) in matches.iter().take(self.f_limit).enumerate() {
                let day = fmt_day(e.shown_time());
                if day != last_day {
                    day_header(ui, e.shown_time());
                    last_day = day;
                }
                event_row(ui, e, true, ri);
            }
            if matches.len() > self.f_limit {
                ui.add_space(6.0);
                if ui.button(format!("Show more ({} hidden)", matches.len() - self.f_limit)).clicked() {
                    self.f_limit += 150;
                }
            }
        });
    }
}

// ── Roblox people tab ──────────────────────────────────────────

impl App {
    fn people(&mut self, ui: &mut Ui, s: &mut Shared) -> bool {
        let mut changed = false;
        let ctx = ui.ctx().clone();
        let texs: HashMap<u64, Option<egui::TextureHandle>> = s.state.people.iter().map(|p| (p.id, self.head(&ctx, p))).collect();
        let compact = s.state.settings.people_compact;
        let mut toggle_compact = false;
        let mut clicked = None;
        if compact {
            // Small: profile pictures with their status dot only
            egui::SidePanel::left("people_list_small").resizable(false).exact_width(70.0).frame(Frame::new().inner_margin(Margin { right: 8, ..Default::default() })).show_inside(ui, |ui| {
                ui.vertical_centered(|ui| {
                    if ui.small_button("»").on_hover_text("Show names").clicked() {
                        toggle_compact = true;
                    }
                    if ui.small_button("+").on_hover_text("Track someone").clicked() {
                        toggle_compact = true;
                    }
                });
                ui.separator();
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    for (ri, p) in s.state.people.iter().filter(|p| !p.hidden).enumerate() {
                        let sel = self.selected == Some(p.id);
                        let (col, txt) = status_of(p, &s.state);
                        let r = card_ex(ui, theme::wash(), sel, ri % 2 == 1, Margin::same(5), |ui| {
                            avatar(ui, texs.get(&p.id).and_then(|t| t.as_ref()), &p.label(), 42.0, col);
                        });
                        let resp = r.response.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("{}  @{}\n{txt}", p.label(), p.name));
                        if self.selected != Some(p.id) && self.unread_people.get(&p.id).copied().unwrap_or(0) > 0 {
                            unread_dot(ui, resp.rect);
                        }
                        if resp.clicked() {
                            clicked = Some(p.id);
                        }
                        ui.add_space(3.0);
                    }
                });
            });
        } else {
        egui::SidePanel::left("people_list").resizable(true).default_width(if ctx.screen_rect().width() < 1100.0 { 210.0 } else { 260.0 }).min_width(170.0).max_width(380.0).frame(Frame::new().inner_margin(Margin { right: 12, ..Default::default() })).show_inside(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Track someone").strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("«").on_hover_text("Pictures only").clicked() {
                        toggle_compact = true;
                    }
                });
            });
            let resp = ui.add(TextEdit::singleline(&mut self.add_text).hint_text("Username, user ID or profile link").desired_width(f32::INFINITY));
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Add").clicked() || enter) && !self.add_text.trim().is_empty() {
                let text = std::mem::take(&mut self.add_text);
                s.add_msg = Some("Looking up…".into());
                let (sh, wake) = (self.sh.clone(), self.wake.clone());
                std::thread::spawn(move || worker::add_person(sh, wake, text));
            }
            if let Some(m) = &s.add_msg {
                ui.label(RichText::new(m).small().color(theme::muted()));
            }
            ui.add_space(8.0);
            ui.separator();
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for (ri, p) in s.state.people.iter().filter(|p| !p.hidden).enumerate() {
                    let sel = self.selected == Some(p.id);
                    let resp = card_ex(ui, theme::wash(), sel, ri % 2 == 1, Margin::symmetric(10, 8), |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (col, txt) = status_of(p, &s.state);
                                avatar(ui, texs.get(&p.id).and_then(|t| t.as_ref()), &p.label(), 40.0, col);
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(p.label()).strong());
                                        draw_pills(ui, &pill_list(&s.state, p.id));
                                        if p.last_error.is_some() {
                                            ui.label(RichText::new("!").strong().color(theme::AMBER)).on_hover_text("Some parts failed, see the person's page");
                                        }
                                    });
                                    ui.label(RichText::new(format!("@{}", p.name)).small().color(theme::muted()));
                                    ui.label(RichText::new(txt).small().color(col));
                                });
                            });
                        })
                        .response
                        .interact(Sense::click());
                    if self.selected != Some(p.id) && self.unread_people.get(&p.id).copied().unwrap_or(0) > 0 {
                        unread_dot(ui, resp.rect);
                    }
                    let resp = match p.snap.bio.as_deref().filter(|b| !b.trim().is_empty()) {
                        Some(b) => resp.on_hover_text(b),
                        None => resp,
                    };
                    if resp.clicked() {
                        clicked = Some(p.id);
                    }
                    ui.add_space(4.0);
                }
            });
        });
        }
        if let Some(id) = clicked {
            self.selected = Some(id);
            self.confirm_remove = None;
        }
        if toggle_compact {
            s.state.settings.people_compact = !s.state.settings.people_compact;
            changed = true;
        }

        if self.selected.is_some_and(|id| s.state.people.iter().any(|p| p.id == id && p.hidden)) {
            self.selected = s.state.people.iter().find(|p| !p.hidden).map(|p| p.id);
        }
        let Some(id) = self.selected else {
            ui.label(RichText::new("Add a Roblox user on the left.").color(theme::muted()));
            return changed;
        };
        let Some(idx) = s.state.people.iter().position(|p| p.id == id) else {
            self.selected = None;
            return changed;
        };
        // The whole profile (header, tabs and the tab's content) scrolls as one
        self.pane_h = ui.available_height();
        ScrollArea::vertical().id_salt(("person_scroll", id)).auto_shrink(false).show(ui, |ui| {
            Frame::new().inner_margin(Margin { left: 16, right: 8, ..Default::default() }).show(ui, |ui| {
                changed |= self.person_detail(ui, s, idx);
            });
        });
        changed
    }

    fn person_detail(&mut self, ui: &mut Ui, s: &mut Shared, idx: usize) -> bool {
        // Never grow wider than the pane (long names/pills used to push the tabs off-screen)
        ui.set_max_width(ui.available_width());
        let mut changed = false;
        let mut remove = false;
        {
            let tex = self.head(ui.ctx(), &s.state.people[idx]);
            let my_pills = pill_list(&s.state, s.state.people[idx].id);
            let (col, txt) = status_of(&s.state.people[idx], &s.state);
            let inv = s.state.people[idx].snap.limiteds.as_ref().map(|l| inv_totals(l, &s.roli));
            let rid = s.state.people[idx].id;
            let linked_dc: Option<(String, DcLive, bool)> =
                s.state.links.iter().find(|(_, r)| **r == rid).map(|(d, _)| (d.clone(), s.state.dc_live.get(d).cloned().unwrap_or_default(), s.state.link_auto.contains(d)));
            let p = &mut s.state.people[idx];

            // ── 1. Header: picture, name, pills, status, actions ──
            ui.horizontal(|ui| {
                avatar(ui, tex.as_ref(), &p.label(), 88.0, col);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.heading(RichText::new(p.label()).strong());
                        draw_pills(ui, &my_pills);
                        // Settings for this person: a framed cog, so it doesn't look like a status icon
                        let on = self.ptab == PTab::Watch;
                        let wk = wrap_before(ui);
                        let r = Frame::new()
                            .fill(if on { theme::card_hi() } else { theme::card() })
                            .stroke(egui::Stroke::new(1.0_f32, theme::line()))
                            .corner_radius(6)
                            .inner_margin(Margin::same(3))
                            .show(ui, |ui| {
                                icons::icon(ui, icons::Ico::Cog, if on { theme::text() } else { theme::muted() }, 15.0, "");
                            });
                        wrap_after(ui, wk, r.response.rect);
                        let r = r.response.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Settings for this person: what to watch, notifications, \"this is me\", linked Discord");
                        if r.clicked() {
                            self.ptab = if on { PTab::Overview } else { PTab::Watch };
                        }
                    });
                    ui.label(RichText::new(format!("@{}  ·  ID {}", p.name, p.id)).color(theme::muted()));
                    if let Some((dc, l, auto)) = &linked_dc {
                        ui.horizontal_wrapped(|ui| {
                            source_badge(ui, Source::Discord);
                            let shown = if l.username.is_empty() { dc.clone() } else if l.display.is_empty() { format!("@{}", l.username) } else { format!("{} (@{})", l.display, l.username) };
                            ui.label(RichText::new(shown).small().strong());
                            let (c, lab) = theme::dc_status(&l.status);
                            status_pill(ui, c, lab);
                            for d in &l.devices {
                                device_icon(ui, d, c);
                            }
                            if let Some(a) = l.activities.first() {
                                ui.label(RichText::new(a).small().color(theme::muted()));
                            }
                            if *auto {
                                ui.label(RichText::new("auto-linked").small().color(theme::muted()));
                            }
                        });
                    }
                    ui.horizontal_wrapped(|ui| {
                        card(ui, theme::wash(), false, Margin::symmetric(10, 3), |ui| {
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
                                ui.painter().circle_filled(r.center(), 5.0, col);
                                ui.label(RichText::new(&txt).strong().color(col));
                            });
                        });
                        if let Some(pr) = p.snap.presence.as_ref().filter(|pr| pr.kind == 2 && p.watch.presence) {
                            if let Some(place) = pr.place {
                                ext_link(ui, "Open game", &format!("https://www.roblox.com/games/{place}"));
                                if let Some(gid) = &pr.game_id {
                                    ext_link(ui, "Join their server", &format!("roblox://experiences/start?placeId={place}&gameInstanceId={gid}"));
                                }
                            }
                        }
                    });
                });
            });
            // Actions on their own row, so they never squeeze the name in narrow windows
            ui.horizontal_wrapped(|ui| {
                ext_link(ui, "Roblox profile", &worker::profile(p.id));
                ext_link(ui, "Rolimons", &format!("https://www.rolimons.com/player/{}", p.id));
                if ui.button("Stop tracking").clicked() {
                    self.confirm_remove = Some(p.id);
                }
            });
            ui.add_space(6.0);

        }
        if remove {
            s.state.people.remove(idx);
            self.selected = s.state.people.iter().find(|p| !p.hidden).map(|p| p.id);
            self.confirm_remove = None;
            return true;
        }

        ui.add_space(6.0);
        let items = [
            (PTab::Overview, "Overview", Some(icons::Ico::Radar)),
            (PTab::Activity, "Activity", Some(icons::Ico::Bubble)),
            (PTab::Inventory, "Inventory", Some(icons::Ico::All)),
            (PTab::Avatar, "Avatar", Some(icons::Ico::Shirt)),
            (PTab::Friends, "Friends", Some(icons::Ico::FriendAdd)),
            (PTab::Followers, "Followers", Some(icons::Ico::Follow)),
            (PTab::Following, "Following", Some(icons::Ico::Unfollow)),
            (PTab::Groups, "Groups", Some(icons::Ico::Group)),
        ];
        tab_strip(ui, "ptabs", &mut self.ptab, &items, false, |_, _| {});
        ui.separator();

        // Long lists (friends, inventory) are part of the page scroll too; only their visible rows are drawn
        changed |= self.ptab_content(ui, s, idx);
        changed
    }

    fn ptab_content(&mut self, ui: &mut Ui, s: &mut Shared, idx: usize) -> bool {
        let mut changed = false;
        let pid = s.state.people[idx].id;
        match self.ptab {
            PTab::Overview => {
                let inv = s.state.people[idx].snap.limiteds.as_ref().map(|l| inv_totals(l, &s.roli));
                let p = &s.state.people[idx];
                // ── 2. Bio ──
                let bio = p.snap.bio.clone().unwrap_or_default();
                card(ui, theme::wash(), false, Margin::symmetric(12, 8), |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("BIO").size(10.0).strong().color(theme::muted()));
                    if bio.trim().is_empty() {
                        ui.label(RichText::new("No bio").italics().color(theme::muted()));
                    } else {
                        ui.label(&bio);
                    }
                });
                ui.add_space(6.0);

                // ── 3. Stat tiles (numbers count up, each washed in the colour of what it is) ──
                ui.horizontal_wrapped(|ui| {
                    let pid = p.id;
                    stat_tile(ui, (pid, "fr"), p.snap.friends.as_ref().map(|f| f.len() as u64), "", "friends", theme::text(), theme::cat_color(Cat::Friends));
                    stat_tile(ui, (pid, "fo"), p.snap.followers, "", "followers", theme::text(), theme::cat_color(Cat::Counts));
                    stat_tile(ui, (pid, "fg"), p.snap.followings, "", "following", theme::text(), theme::cat_color(Cat::Counts));
                    stat_tile(ui, (pid, "gr"), p.snap.groups.as_ref().map(|g| g.len() as u64), "", "groups", theme::text(), theme::cat_color(Cat::Groups));
                    stat_tile(ui, (pid, "va"), inv.map(|i| i.1), "", "value", theme::gold(), theme::gold());
                    stat_tile(ui, (pid, "ra"), inv.map(|i| i.0), "", "RAP", theme::rap(), theme::rap());
                });
                ui.add_space(4.0);

                // ── 4. Dates ──
                if let Some(c) = p.snap.created {
                    self.join_line(ui, c, "");
                }
                match p.last_check {
                    Some(l) => stamp_line(ui, &[P::T("Tracking since"), P::At(p.added), P::T("·  last check"), P::At(l)], true),
                    None => stamp_line(ui, &[P::T("Tracking since"), P::At(p.added)], true),
                }
                if let Some(e) = &p.last_error {
                    ui.label(RichText::new(format!("Some parts failed: {e}")).small().color(theme::AMBER));
                }

                // Last few things that happened
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("RECENT").size(11.0).strong().color(theme::muted()));
                    if ui.link(RichText::new("See all").small().underline()).clicked() {
                        self.ptab = PTab::Activity;
                    }
                });
                let recent: Vec<&Event> = s.events.iter().rev().filter(|e| e.person_id == pid && e.source == Source::Roblox && e.kind != Kind::Tracking).take(6).collect();
                if recent.is_empty() {
                    ui.label(RichText::new("Nothing has changed yet. New things show up here and in Activity.").small().color(theme::muted()));
                }
                for (ri, e) in recent.iter().enumerate() {
                    event_row(ui, e, false, ri);
                }
            }
            PTab::Inventory => {
                self.inventory_tab(ui, s, pid);
            }
            PTab::Activity => {
                let list: Vec<&Event> = s.events.iter().rev().filter(|e| e.person_id == pid && e.source == Source::Roblox).take(400).collect();
                ui.vertical(|ui| {
                    let mut last_day = String::new();
                    for (ri, e) in list.iter().enumerate() {
                        let day = fmt_day(e.shown_time());
                        if day != last_day {
                            day_header(ui, e.shown_time());
                            last_day = day;
                        }
                        event_row(ui, e, false, ri);
                    }
                });
            }
            PTab::Friends | PTab::Followers | PTab::Following => {
                let (count, empty_msg, before, between, which) = {
                    let p = &s.state.people[idx];
                    match self.ptab {
                        PTab::Friends => (None, "friends", "Already friends when tracking started:", "Became friends between", 0u8),
                        PTab::Followers => (p.snap.followers, "followers", "Already following them when tracking started:", "Started following them between", 1),
                        _ => (p.snap.followings, "followed accounts", "Already followed when tracking started:", "They followed between", 2),
                    }
                };
                let p = &s.state.people[idx];
                let map = match which {
                    0 => &p.snap.friends,
                    1 => &p.snap.follower_list,
                    _ => &p.snap.following_list,
                };
                let Some(map) = map else {
                    let msg = match count {
                        Some(c) if c > 3000 => format!("{c} {empty_msg}, too many to list. Only the count is tracked."),
                        _ => format!("The {empty_msg} list loads on the next check (needs \"Followers and following\" on in Settings)."),
                    };
                    ui.label(RichText::new(msg).color(theme::muted()));
                    return changed;
                };
                // Search row
                ui.horizontal(|ui| {
                    icons::icon(ui, icons::Ico::Search, theme::muted(), 16.0, "");
                    ui.add(TextEdit::singleline(&mut self.friend_search).hint_text("Search by name").desired_width(260.0));
                    ui.label(RichText::new("newest first · click a name for their profile card").small().color(theme::muted()));
                });
                // Rebuild the sorted list only when something changed
                let q = self.friend_search.to_lowercase();
                let key = format!("{pid}|{which}|{q}|{}|{}", map.len(), s.state.names.len());
                if self.list_cache.0 != key {
                    let mut rows: Vec<(u64, FriendSeen, String)> = map
                        .iter()
                        .map(|(i, f)| (*i, f.clone(), s.state.who(*i)))
                        .filter(|r| q.is_empty() || r.2.to_lowercase().contains(&q))
                        .collect();
                    rows.sort_by(|a, b| b.1.since.cmp(&a.1.since).then(a.2.to_lowercase().cmp(&b.2.to_lowercase())));
                    self.list_cache = (key, rows);
                }
                let rows = std::mem::take(&mut self.list_cache.1);
                ui.label(RichText::new(format!("{} {empty_msg}", num(rows.len() as u64))).small().color(theme::muted()));
                let st = &s.state;
                virtual_rows(ui, 46.0, rows.len(), |ui, range| {
                    let start = range.start;
                    for (k, (fid, seen, name)) in rows[range].iter().enumerate() {
                        card_ex(ui, theme::wash(), false, (start + k) % 2 == 1, Margin::symmetric(10, 5), |ui| {
                            ui.set_width(ui.available_width());
                            ui.set_height(36.0);
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        let r = ui.add(egui::Label::new(RichText::new(name).strong()).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Open profile card");
                                        if r.clicked() {
                                            self.card_for = Some(*fid);
                                        }
                                        draw_pills(ui, &pill_list(st, *fid));
                                        if !seen.before_tracking {
                                            ui.label(RichText::new("NEW").small().strong().color(theme::cat_color(Cat::Friends)));
                                        }
                                    });
                                    if seen.before_tracking {
                                        stamp_line(ui, &[P::T(before), P::At(seen.since)], true);
                                    } else if let Some(a) = seen.after {
                                        stamp_line(ui, &[P::T(between), P::At(a), P::T("and"), P::At(seen.since)], true);
                                    } else {
                                        stamp_line(ui, &[P::T("First seen"), P::At(seen.since)], true);
                                    }
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ext_link(ui, "Roblox", &worker::profile(*fid));
                                    if ui.small_button("Card").on_hover_text("Profile card: picture, counts, bio, join date").clicked() {
                                        self.card_for = Some(*fid);
                                    }
                                });
                            });
                        });
                        ui.add_space(4.0);
                    }
                });
                self.list_cache.1 = rows;
            }
            PTab::Groups => {
                let p = &s.state.people[idx];
                match &p.snap.groups {
                    None => {
                        ui.label(RichText::new("Groups load on the next check.").color(theme::muted()));
                    }
                    Some(g) => {
                        let mut list: Vec<(u64, GroupSnap)> = g.iter().map(|(k, v)| (*k, v.clone())).collect();
                        list.sort_by(|a, b| b.1.rank.cmp(&a.1.rank).then(a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase())));
                        // Member counts, verified badges and icons load when you open the tab
                        if s.group_req.insert(pid) {
                            worker::load_groups(self.sh.clone(), pid, list.iter().map(|(k, _)| *k).collect());
                        }
                        let ver = s.groups_ver;
                        let ctx = ui.ctx().clone();
                        ui.label(RichText::new(format!("{} groups  ·  click one to open it on Roblox", list.len())).small().color(theme::muted()));
                        ui.add_space(4.0);
                        tile_grid(ui, list.len(), 236.0, |ui, i| {
                            let (gid, g) = &list[i];
                            let owner = g.rank == 255;
                            let tex = self.pic(&ctx, format!("grp{gid}:{ver}"), group_icon_path(*gid));
                            let info = s.group_info.get(gid).copied();
                            let r = card(ui, if owner { theme::gold() } else { theme::cat_color(Cat::Groups) }, false, Margin::same(8), |ui| {
                                ui.set_width(220.0);
                                ui.horizontal(|ui| {
                                    icon_box(ui, tex.as_ref(), 56.0);
                                    ui.vertical(|ui| {
                                        ui.set_max_width(152.0);
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            ui.add(egui::Label::new(RichText::new(&g.name).strong()).truncate().selectable(false));
                                            if info.is_some_and(|i| i.1) {
                                                draw_icon(ui, Icon::Verified);
                                            }
                                        });
                                        ui.horizontal_wrapped(|ui| {
                                            text_pill(ui, &g.role, if owner { theme::gold() } else { theme::cat_color(Cat::Groups) });
                                            ui.label(RichText::new(format!("rank {}", g.rank)).small().color(theme::muted()));
                                        });
                                        match info.and_then(|i| i.0) {
                                            Some(m) => {
                                                ui.label(RichText::new(format!("{} members", num(m))).small().color(theme::muted()));
                                            }
                                            None => skeleton(ui, egui::vec2(90.0, 11.0), 5.0),
                                        }
                                    });
                                });
                            });
                            let r = r.response.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("{}\n{} (rank {})", g.name, g.role, g.rank));
                            if r.clicked() {
                                sys::open(&format!("https://www.roblox.com/communities/{gid}"));
                            }
                        });
                    }
                }
            }
            PTab::Avatar => {
                self.avatar_tab(ui, s, idx);
            }
            PTab::Watch => {
                {
                    let other_me = s.state.people.iter().find(|q| q.me && q.id != pid).map(|q| format!("{} (@{})", q.label(), q.name));
                    let p = &mut s.state.people[idx];
                    let allowed = other_me.is_none() || p.me;
                    let r = ui.add_enabled_ui(allowed, |ui| switch(ui, &mut p.me, "This is me (used for \"Your friend\" icons, trades and the Me tab)")).inner;
                    let r = match &other_me {
                        Some(o) => r.on_disabled_hover_text(format!("{o} is already marked as you. Only one account can be you, so untick it on their Settings first.")),
                        None => r,
                    };
                    changed |= r.changed();
                    changed |= switch(ui, &mut p.notify, "Notifications for this person").changed();
                    ui.separator();
                }
                // Linked Discord account
                {
                    let rid = s.state.people[idx].id;
                    let cur = s.state.links.iter().find(|(_, r)| **r == rid).map(|(d, _)| d.clone());
                    let name_of = |d: &str| s.state.dc_live.get(d).map(|l| if l.display.is_empty() { format!("@{}", l.username) } else { format!("{} (@{})", l.display, l.username) }).unwrap_or_else(|| d.to_string());
                    let mut opts: Vec<(String, String)> = s.state.dc_live.keys().map(|d| (d.clone(), name_of(d))).collect();
                    opts.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
                    let mut pick: Option<Option<String>> = None;
                    ui.horizontal(|ui| {
                        ui.label("Their Discord account:");
                        egui::ComboBox::from_id_salt(("dclink", rid)).selected_text(cur.as_deref().map(name_of).unwrap_or_else(|| "Not linked".into())).width(240.0).show_ui(ui, |ui| {
                            if ui.selectable_label(cur.is_none(), "Not linked").clicked() {
                                pick = Some(None);
                            }
                            for (d, n) in &opts {
                                if ui.selectable_label(cur.as_deref() == Some(d), n).clicked() {
                                    pick = Some(Some(d.clone()));
                                }
                            }
                        });
                    });
                    ui.label(RichText::new("Links also happen by themselves when their Roblox game starts and stops on Discord and Roblox at the same times (3+ matches).").small().color(theme::muted()));
                    match pick {
                        Some(Some(d)) => {
                            s.link(&d, rid, false);
                            changed = true;
                        }
                        Some(None) => {
                            if let Some(d) = cur {
                                s.unlink(&d);
                                changed = true;
                            }
                        }
                        None => {}
                    }
                    ui.separator();
                }
                let w = &mut s.state.people[idx].watch;
                ui.label(RichText::new("Turning something off stops checking it. Turning it back on starts fresh (no fake events).").small().color(theme::muted()));
                for (v, n) in [
                    (&mut w.friends, "Friends added and removed"),
                    (&mut w.counts, "Followers and following (who, plus counts)"),
                    (&mut w.profile, "Username, display name, bio, bans"),
                    (&mut w.groups, "Groups joined, left, role changes"),
                    (&mut w.avatar, "Avatar items put on and taken off"),
                    (&mut w.badges, "Badges earned (exact time from Roblox)"),
                    (&mut w.presence, "Online, offline, which game, Studio"),
                    (&mut w.limiteds, "Limited items gained and lost (public inventory)"),
                ] {
                    changed |= switch(ui, v, n).changed();
                }
            }
        }
        changed
    }
}

// ── Discord tab (not connected yet) ────────────────────────────

impl App {
    fn discord(&mut self, ui: &mut Ui, s: &mut Shared, live: bool) -> bool {
        let mut changed = false;
        let blurple = theme::cat_color(Cat::Discord);
        let connected = s.bridge_last.is_some_and(|t| now() - t < 150);
        let (dot, state) = if !s.state.settings.dc_bridge_enabled {
            (theme::muted(), "off")
        } else if connected {
            (theme::STATUS_GAME, "connected")
        } else {
            (theme::AMBER, "waiting for the plugin")
        };
        ui.horizontal(|ui| {
            ui.heading(RichText::new("Discord").color(blurple));
            ui.label(RichText::new(format!("●  {state}")).color(dot));
            if let Some(t) = s.bridge_last {
                stamp_line(ui, &[P::T("last heard"), P::At(t)], true);
            }
        });
        if !live {
        card(ui, theme::wash(), false, Margin::same(12), |ui| {
            ui.set_width(ui.available_width());
            ui.label("Watchtower never logs in to Discord. The GlobalNotifyerBridge Vencord plugin inside the real Discord app sends what Discord already tells it to this PC only.");
            if !s.bridge_info.is_empty() {
                ui.label(RichText::new(&s.bridge_info).color(theme::muted()));
            }
        });
        ui.add_space(10.0);

        ui.label(RichText::new("Alerts about your own account").strong());
        ui.label(RichText::new("Every friend removal is logged. Notifications only fire when the other person did it.").small().color(theme::muted()));
        changed |= switch(ui, &mut s.state.settings.dc_requests, "Friend request received").changed();
        changed |= switch(ui, &mut s.state.settings.dc_server_removed, "Removed from a server").changed();
        changed |= switch(ui, &mut s.state.settings.dc_group_removed, "Removed from a group DM").changed();
        ui.horizontal(|ui| {
            changed |= switch(ui, &mut s.state.settings.dc_bridge_enabled, "Listen for the Vencord plugin on port").changed();
            changed |= ui.add(egui::DragValue::new(&mut s.state.settings.dc_bridge_port).range(1024..=65535)).changed();
            ui.label(RichText::new("(these two apply after restarting Watchtower)").small().color(theme::muted()));
        });
        ui.add_space(10.0);

        ui.label(RichText::new("People to watch").strong());
        ui.horizontal(|ui| {
            ui.add(TextEdit::singleline(&mut self.dc_id).hint_text("Discord user ID").desired_width(200.0));
            ui.add(TextEdit::singleline(&mut self.dc_label).hint_text("Name to show").desired_width(160.0));
            let ok = self.dc_id.trim().chars().all(|c| c.is_ascii_digit()) && self.dc_id.trim().len() >= 15;
            if ui.add_enabled(ok, Button::new("Add")).clicked() {
                let label = if self.dc_label.trim().is_empty() { self.dc_id.trim().to_string() } else { self.dc_label.trim().to_string() };
                s.state.discord.push(DiscordWatch { id: self.dc_id.trim().to_string(), label, friend_removed: true, name_change: true, status_alerts: true });
                self.dc_id.clear();
                self.dc_label.clear();
                changed = true;
            }
        });
        ui.label(RichText::new("Watched people also get name-change alerts. Right-click someone in Discord → Copy User ID (needs Developer Mode in Discord settings).").small().color(theme::muted()));
        let mut drop_at = None;
        let live_now = s.state.dc_live.clone();
        for (i, d) in s.state.discord.iter_mut().enumerate() {
            card(ui, theme::wash(), false, Margin::symmetric(10, 6), |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let l = live_now.get(&d.id);
                    let (col, label) = theme::dc_status(l.map(|l| l.status.as_str()).unwrap_or(""));
                    ui.label(RichText::new(&d.label).strong());
                    status_pill(ui, col, label);
                    for dv in l.map(|l| l.devices.clone()).unwrap_or_default() {
                        device_icon(ui, &dv, col);
                    }
                    ui.label(RichText::new(&d.id).small().color(theme::muted()));
                    changed |= switch(ui, &mut d.friend_removed, "Unfriends me").changed();
                    changed |= switch(ui, &mut d.name_change, "Name changes").changed();
                    changed |= switch(ui, &mut d.status_alerts, "Status alerts").changed();
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Remove").clicked() {
                            drop_at = Some(i);
                        }
                    });
                });
            });
        }
        if let Some(i) = drop_at {
            s.state.discord.remove(i);
            changed = true;
        }
        ui.add_space(4.0);
        changed |= switch(ui, &mut s.state.settings.dc_all_friends, "Log status, games, music and voice for all my friends (off = watch list only)")
            .changed();
        ui.label(
            RichText::new("Everything gets logged in the Timeline under \"Discord status\". Notifications only for watched people with Status alerts on.")
                .small()
                .color(theme::muted()),
        );

        }
        if live {
        // ── Live list ──────────────────────────────────────────
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Live").strong());
            let online = s.state.dc_live.values().filter(|l| !matches!(l.status.as_str(), "offline" | "invisible" | "")).count();
            ui.label(RichText::new(format!("{online} online of {}", s.state.dc_live.len())).small().color(theme::muted()));
            ui.add(TextEdit::singleline(&mut self.dc_search).hint_text("Search").desired_width(200.0));
        });
        let watched: HashSet<String> = s.state.discord.iter().map(|w| w.id.clone()).collect();
        let labels: HashMap<String, String> = s.state.discord.iter().map(|w| (w.id.clone(), w.label.clone())).collect();
        let q = self.dc_search.to_lowercase();
        let rank = |st: &str| match st {
            "online" => 0,
            "dnd" => 1,
            "idle" => 2,
            _ => 3,
        };
        let mut rows: Vec<(&String, &DcLive)> = s
            .state
            .dc_live
            .iter()
            .filter(|(id, l)| q.is_empty() || l.username.to_lowercase().contains(&q) || l.display.to_lowercase().contains(&q) || labels.get(*id).is_some_and(|x| x.to_lowercase().contains(&q)))
            .collect();
        rows.sort_by(|a, b| {
            (!watched.contains(a.0)).cmp(&!watched.contains(b.0)).then(rank(&a.1.status).cmp(&rank(&b.1.status))).then(a.1.username.to_lowercase().cmp(&b.1.username.to_lowercase()))
        });
        let mut acts: Vec<LinkAct> = Vec::new();
        let people_opts: Vec<(u64, String)> = s.state.people.iter().map(|p| (p.id, format!("{} (@{})", p.label(), p.name))).collect();
        let sh_ref: &Shared = s;
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for (ri, (id, l)) in rows.into_iter().enumerate() {
                let (col, label) = theme::dc_status(&l.status);
                let _ = &label;
                card_ex(ui, theme::wash(), false, ri % 2 == 1, Margin::symmetric(10, 6), |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 6.0, col);
                        ui.vertical(|ui| {
                            ui.horizontal_wrapped(|ui| {
                                let name = labels.get(id).cloned().unwrap_or_else(|| if l.display.is_empty() { l.username.clone() } else { l.display.clone() });
                                ui.label(RichText::new(name).strong());
                                ui.label(RichText::new(format!("@{}", l.username)).small().color(theme::muted()));
                                if watched.contains(id) {
                                    ui.label(RichText::new("WATCHED").small().strong().color(theme::cat_color(Cat::Discord)));
                                }
                                status_pill(ui, col, label);
                                for d in &l.devices {
                                    device_icon(ui, d, col);
                                }
                            });
                            // Who's who: linked Roblox account, or a guess
                            ui.horizontal_wrapped(|ui| {
                                match sh_ref.state.links.get(id) {
                                    Some(rb) => {
                                        source_badge(ui, Source::Roblox);
                                        let name = sh_ref.state.people.iter().find(|p| p.id == *rb).map(|p| format!("{} (@{})", p.label(), p.name)).unwrap_or_else(|| rb.to_string());
                                        if ui.link(RichText::new(name).small()).on_hover_text("Open their Roblox page").clicked() {
                                            acts.push(LinkAct::Open(*rb));
                                        }
                                        if sh_ref.state.link_auto.contains(id) {
                                            ui.label(RichText::new("auto-linked").small().color(theme::muted()));
                                        }
                                        if ui.small_button("Unlink").clicked() {
                                            acts.push(LinkAct::Unlink(id.clone()));
                                        }
                                    }
                                    None => {
                                        if let Some((rb, score, same)) = sh_ref.link_guess(id) {
                                            let name = sh_ref.state.people.iter().find(|p| p.id == rb).map(|p| format!("@{}", p.name)).unwrap_or_default();
                                            let why = match (score, same) {
                                                (0, _) => "same name".to_string(),
                                                (n, true) => format!("same name, {n} matching game times"),
                                                (n, false) => format!("{n} matching game times"),
                                            };
                                            ui.label(RichText::new(format!("Maybe Roblox {name}? ({why})")).small().color(theme::AMBER));
                                            if ui.small_button("Link").clicked() {
                                                acts.push(LinkAct::Link(id.clone(), rb));
                                            }
                                            if ui.small_button("No").clicked() {
                                                acts.push(LinkAct::Reject(id.clone(), rb));
                                            }
                                        }
                                        egui::ComboBox::from_id_salt(("link", id.as_str())).selected_text(RichText::new("Link to Roblox…").small()).width(150.0).show_ui(ui, |ui| {
                                            for (rid, rname) in &people_opts {
                                                if ui.selectable_label(false, rname).clicked() {
                                                    acts.push(LinkAct::Link(id.clone(), *rid));
                                                }
                                            }
                                        });
                                    }
                                }
                            });
                            for a in &l.activities {
                                let low = a.to_lowercase();
                                let ico = if low.starts_with("listening") {
                                    icons::Ico::Music
                                } else if low.starts_with("streaming") {
                                    icons::Ico::Stream
                                } else if low.starts_with("watching") {
                                    icons::Ico::Eye
                                } else if low.starts_with("custom status") {
                                    icons::Ico::Bubble
                                } else if low.starts_with("competing") {
                                    icons::Ico::Medal
                                } else {
                                    icons::Ico::Game
                                };
                                ui.horizontal(|ui| {
                                    icons::icon(ui, ico, theme::cat_color(Cat::DiscordLive), 15.0, "");
                                    ui.label(RichText::new(a).small().color(theme::text()));
                                });
                            }
                            if let Some(v) = &l.voice {
                                ui.horizontal_wrapped(|ui| {
                                    icons::icon(ui, icons::Ico::VoiceJoin, theme::DC_ONLINE, 16.0, "In voice");
                                    ui.label(RichText::new(v).small().color(theme::DC_ONLINE));
                                    let has = |f: &str| l.vflags.iter().any(|x| x == f);
                                    if has("deaf") {
                                        icons::icon(ui, icons::Ico::HeadOff, theme::text(), 16.0, "Deafened");
                                    } else if has("mute") {
                                        icons::icon(ui, icons::Ico::MicOff, theme::text(), 16.0, "Muted");
                                    } else {
                                        icons::icon(ui, icons::Ico::Mic, theme::text(), 16.0, "Mic on");
                                    }
                                    if has("video") {
                                        icons::icon(ui, icons::Ico::Cam, theme::text(), 16.0, "Camera on");
                                    }
                                    if has("stream") {
                                        icons::icon(ui, icons::Ico::Screen, theme::text(), 16.0, "Screen sharing");
                                    }
                                });
                            }
                            if matches!(l.status.as_str(), "offline" | "invisible") {
                                match l.last_online {
                                    Some(t) => stamp_line(ui, &[P::T("Last seen online"), P::At(t)], true),
                                    None => stamp_line(ui, &[P::T("Offline since at least"), P::At(l.updated)], true),
                                }
                            }
                        });
                    });
                });
                ui.add_space(3.0);
            }
        });
        for a in acts {
            match a {
                LinkAct::Link(d, r) => s.link(&d, r, false),
                LinkAct::Unlink(d) => s.unlink(&d),
                LinkAct::Reject(d, r) => {
                    s.state.link_blocked.insert(format!("{d}|{r}"));
                }
                LinkAct::Open(r) => {
                    self.tab = Tab::People;
                    self.selected = Some(r);
                }
            }
            changed = true;
        }
        }
        changed
    }
}

// ── Value graphs (Rolimons-style) ──────────────────────────────

fn short_date(x: f64) -> String {
    local(x as i64).format("%-d %b").to_string()
}

/// Someone's total RAP and value over time
fn value_graph(ui: &mut Ui, salt: u64, hist: &[ValPoint]) {
    use egui_plot::{Legend, Line, Plot, PlotPoints};
    if hist.len() < 2 {
        ui.label(RichText::new("The graph fills in as Watchtower keeps checking (one point per change or every 30 min). Roblox doesn't share past inventory worth, so it starts from when you began tracking.").small().color(theme::muted()));
        return;
    }
    let rap: PlotPoints = hist.iter().map(|p| [p.t as f64, p.rap as f64]).collect();
    let val: PlotPoints = hist.iter().map(|p| [p.t as f64, p.value as f64]).collect();
    Plot::new(("value_graph", salt))
        .height(190.0)
        .legend(Legend::default())
        .allow_scroll(false)
        .allow_drag(false)
        .allow_zoom(false)
        .allow_boxed_zoom(false)
        .x_axis_formatter(|m, _| short_date(m.value))
        .y_axis_formatter(|m, _| num(m.value.max(0.0) as u64))
        .label_formatter(|name, v| format!("{name}\n{}\n{}", fmt_full(v.x as i64), num(v.y.max(0.0) as u64)))
        .show(ui, |pu| {
            pu.line(Line::new(val).name("Value").color(theme::gold()).width(2.0));
            pu.line(Line::new(rap).name("RAP").color(theme::rap()).width(1.5));
        });
}

/// One limited's average sale price (and daily sales) from Roblox
fn item_graph(ui: &mut Ui, asset: u64, h: &ItemHist) {
    use egui_plot::{Bar, BarChart, Legend, Line, Plot, PlotPoints};
    if h.prices.is_empty() {
        ui.label(RichText::new("Roblox has no recent sales for this item.").small().color(theme::muted()));
        return;
    }
    let price: PlotPoints = h.prices.iter().map(|(t, v)| [*t as f64, *v]).collect();
    let max_p = h.prices.iter().map(|p| p.1).fold(0.0, f64::max).max(1.0);
    let max_v = h.volume.iter().map(|p| p.1).fold(0.0, f64::max).max(1.0);
    // Volume bars scaled to the lower third of the price range
    let bars: Vec<Bar> = h.volume.iter().map(|(t, v)| Bar::new(*t as f64, v / max_v * max_p * 0.3).width(60_000.0)).collect();
    Plot::new(("item_graph", asset))
        .height(170.0)
        .legend(Legend::default())
        .allow_scroll(false)
        .allow_drag(false)
        .allow_zoom(false)
        .allow_boxed_zoom(false)
        .x_axis_formatter(|m, _| short_date(m.value))
        .y_axis_formatter(|m, _| num(m.value.max(0.0) as u64))
        .label_formatter(|name, v| if name.is_empty() { String::new() } else { format!("{name}\n{}\n{}", local(v.x as i64).format("%a %-d %b %Y"), num(v.y.max(0.0) as u64)) })
        .show(ui, |pu| {
            pu.bar_chart(BarChart::new(bars).name("Sales (scaled)").color(theme::muted().gamma_multiply(0.6)));
            pu.line(Line::new(price).name("Average sale price").color(theme::gold()).width(2.0));
        });
}

impl App {
    /// RAP / value summary, graph and item list for one person
    fn value_panel(&mut self, ui: &mut Ui, s: &Shared, pid: u64) {
        let Some(p) = s.state.people.iter().find(|p| p.id == pid) else { return };
        let Some(items) = &p.snap.limiteds else {
            ui.label(RichText::new("Limiteds load on the next check. If it stays empty, their inventory is private.").color(theme::muted()));
            return;
        };
        let (rap, value, count) = inv_totals(items, &s.roli);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(num(value)).size(20.0).strong().color(theme::gold()));
            ui.label(RichText::new("value").color(theme::muted()));
            ui.add_space(10.0);
            ui.label(RichText::new(num(rap)).size(20.0).strong().color(theme::rap()));
            ui.label(RichText::new("RAP").color(theme::muted()));
            ui.add_space(10.0);
            ui.label(RichText::new(count.to_string()).size(20.0).strong());
            ui.label(RichText::new("limiteds").color(theme::muted()));
            if let Some(h) = s.state.value_hist.get(&pid) {
                if let Some(first) = h.iter().find(|x| now() - x.t <= 86_400).or(h.first()) {
                    let d = value as i64 - first.value as i64;
                    let col = if d >= 0 { theme::DC_ONLINE } else { theme::RED };
                    ui.label(RichText::new(format!("{}{} since {}", if d >= 0 { "+" } else { "-" }, num(d.unsigned_abs()), short_date(first.t as f64))).color(col));
                }
            }
            ext_link(ui, "Rolimons profile", &format!("https://www.rolimons.com/player/{pid}"));
        });
        if s.roli.is_empty() {
            ui.label(RichText::new("Rolimons values load on the next check; until then value = RAP.").small().color(theme::muted()));
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("TOTAL VALUE & RAP HISTORY").size(11.0).strong().color(theme::muted()));
            ext_link(ui, "Full history on Rolimons", &format!("https://www.rolimons.com/history/{pid}"));
        });
        value_graph(ui, pid, s.state.value_hist.get(&pid).map(|v| v.as_slice()).unwrap_or(&[]));
        ui.label(
            RichText::new("Poison check: a sudden RAP drop with no trade, or an item whose Owner history has terminated/deleted owners right before this person, is a red flag.")
                .small()
                .color(theme::muted()),
        );

        // Items in and out, newest first
        let changes: Vec<&Event> = s.events.iter().rev().filter(|e| e.person_id == pid && matches!(e.kind, Kind::LimitedGot | Kind::LimitedLost)).take(30).collect();
        if !changes.is_empty() {
            ui.add_space(4.0);
            ui.label(RichText::new("INVENTORY CHANGES").size(11.0).strong().color(theme::muted()));
            for (ri, e) in changes.iter().enumerate() {
                event_row(ui, e, false, ri);
            }
        }
        ui.add_space(6.0);
        ui.label(RichText::new("ITEMS").size(11.0).strong().color(theme::muted()));
        let mut list: Vec<&TradeItem> = items.values().collect();
        list.sort_by_key(|i| std::cmp::Reverse(s.roli.get(&i.asset_id).map(|r| r.default_value.max(0) as u64).unwrap_or(i.rap)));
        for i in list {
            self.item_row(ui, s, i);
        }
    }

    /// One limited: click to open its Rolimons info and price graph
    fn item_row(&mut self, ui: &mut Ui, s: &Shared, i: &TradeItem) {
        let r = s.roli.get(&i.asset_id);
        let val = r.map(|r| r.default_value.max(0) as u64).unwrap_or(i.rap);
        let tex = self.item_icon(ui.ctx(), i.asset_id, s.icons_version);
        let id = ui.make_persistent_id(("item", i.uaid));
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false)
            .show_header(ui, |ui| {
                icon_box(ui, tex.as_ref(), 36.0);
                ui.label(RichText::new(&i.name).strong());
                if let Some(n) = i.serial {
                    ui.label(RichText::new(format!("#{n}")).small().color(theme::muted()));
                }
                ui.label(RichText::new(format!("Value {}", num(val))).color(theme::gold()));
                ui.label(RichText::new(format!("RAP {}", num(i.rap))).color(theme::rap()));
                if r.is_some_and(|r| r.projected) {
                    text_pill(ui, "Projected", theme::RED);
                }
            })
            .body(|ui| {
                ui.horizontal_wrapped(|ui| {
                    if let Some(r) = r {
                        if !r.acronym.is_empty() {
                            text_pill(ui, &r.acronym, theme::text());
                        }
                        if r.value >= 0 {
                            text_pill(ui, &format!("Valued {}", num(r.value as u64)), theme::gold());
                        } else {
                            text_pill(ui, "Not valued (RAP used)", theme::muted());
                        }
                        text_pill(ui, &format!("Demand: {}", r.demand_label()), theme::VERIFIED);
                        text_pill(ui, &format!("Trend: {}", r.trend_label()), theme::cat_color(Cat::Counts));
                        if r.hyped {
                            text_pill(ui, "Hyped", theme::AMBER);
                        }
                        if r.rare {
                            text_pill(ui, "Rare", theme::cat_color(Cat::Groups));
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ext_link(ui, "Owner history (poison check)", &format!("https://www.rolimons.com/uaid/{}", i.uaid));
                    ext_link(ui, "Roblox", &format!("https://www.roblox.com/catalog/{}", i.asset_id));
                    ext_link(ui, "Rolimons", &format!("https://www.rolimons.com/item/{}", i.asset_id));
                });
                match s.item_hist.get(&i.asset_id) {
                    Some(h) if h.error.is_some() => {
                        ui.label(RichText::new(format!("Couldn't load sales: {}", h.error.as_deref().unwrap_or(""))).small().color(theme::AMBER));
                    }
                    Some(h) => {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(format!("{} sales", num(h.sales))).small().color(theme::muted()));
                            if let Some(st) = h.stock {
                                ui.label(RichText::new(format!("·  stock {}", num(st))).small().color(theme::muted()));
                            }
                            if let Some(o) = h.original {
                                ui.label(RichText::new(format!("·  original price R$ {}", num(o))).small().color(theme::muted()));
                            }
                        });
                        item_graph(ui, i.asset_id, h);
                    }
                    None => {
                        if self.item_req.insert(i.asset_id) {
                            worker::load_item(self.sh.clone(), i.asset_id);
                        }
                        ui.label(RichText::new("Loading sales history…").small().color(theme::muted()));
                    }
                }
            });
    }
}

// ── Person: Inventory and Avatar tabs, profile card ────────────

impl App {
    /// The whole tab scrolls; the grid inside is at most one screen tall and scrolls by itself,
    /// so opening the value graph never hides the rest
    fn inventory_tab(&mut self, ui: &mut Ui, s: &mut Shared, pid: u64) {
        // The profile around it already scrolls
        let view_h = self.pane_h;
        self.inventory_body(ui, s, pid, view_h);
    }

    fn inventory_body(&mut self, ui: &mut Ui, s: &mut Shared, pid: u64, view_h: f32) {
        // Value, RAP and limiteds (Rolimons-style), folded away by default
        let title = match s.state.people.iter().find(|p| p.id == pid).and_then(|p| p.snap.limiteds.as_ref()) {
            Some(l) => {
                let (r, v, c) = inv_totals(l, &s.roli);
                format!("Value {}  ·  RAP {}  ·  {c} limiteds  ·  graph & poison check", num(v), num(r))
            }
            None => "Value & limiteds (loading…)".to_string(),
        };
        egui::CollapsingHeader::new(RichText::new(title).strong().color(theme::gold())).id_salt(("val", pid)).show(ui, |ui| {
            self.value_panel(ui, s, pid);
        });
        ui.separator();

        // Full inventory, loaded only while this tab is open
        let slot = match &self.inv_view {
            Some((id, slot)) if *id == pid => slot.clone(),
            _ => {
                let slot = Arc::new(Mutex::new(InvLoad::Loading(0)));
                worker::load_inventory(self.sh.clone(), pid, slot.clone());
                self.inv_view = Some((pid, slot.clone()));
                self.inv_cache_key.clear();
                slot
            }
        };
        let guard = slot.lock().unwrap();
        let items = match &*guard {
            InvLoad::Loading(n) => {
                ui.label(RichText::new(format!("Loading inventory… {n} items so far")).small().color(theme::muted()));
                ui.add_space(4.0);
                let n_tiles = (((ui.available_width() + 8.0) / 120.0).floor().max(1.0) as usize) * 2;
                tile_grid(ui, n_tiles, 120.0, |ui, _| skeleton(ui, egui::vec2(112.0, 150.0), 8.0));
                return;
            }
            InvLoad::Private => {
                ui.label(RichText::new("Their inventory is private, so Roblox doesn't show it.").color(theme::muted()));
                return;
            }
            InvLoad::Failed(e) => {
                let e = e.clone();
                drop(guard);
                ui.label(RichText::new(format!("Couldn't load the inventory: {e}")).color(theme::AMBER));
                if ui.button("Try again").clicked() {
                    self.inv_view = None;
                }
                return;
            }
            InvLoad::Ready(items) => items,
        };
        let limited_ids: HashSet<u64> = s.state.people.iter().find(|p| p.id == pid).and_then(|p| p.snap.limiteds.as_ref()).map(|l| l.values().map(|i| i.asset_id).collect()).unwrap_or_default();

        // ── Toolbar: search, filters with icons, sort ──
        ui.horizontal(|ui| {
            icons::icon(ui, icons::Ico::Search, theme::muted(), 16.0, "");
            ui.add(TextEdit::singleline(&mut self.inv_search).hint_text("Search items").desired_width(220.0));
            egui::ComboBox::from_id_salt("inv_sort")
                .selected_text(["Newest first", "Oldest first", "Name A-Z"][self.inv_sort as usize % 3])
                .width(120.0)
                .show_ui(ui, |ui| {
                    for (i, n) in ["Newest first", "Oldest first", "Name A-Z"].iter().enumerate() {
                        ui.selectable_value(&mut self.inv_sort, i as u8, *n);
                    }
                });
        });
        ui.horizontal_wrapped(|ui| {
            for (f, name, ico) in INV_FILTERS {
                let n = items.iter().filter(|i| f == 0 || (f == 7 && limited_ids.contains(&i.asset_id)) || (f != 7 && inv_group(i.asset_type) == f)).count();
                let on = self.inv_filter == f;
                let col = if on { theme::text() } else { theme::muted() };
                let r = card(ui, theme::wash(), on, Margin::symmetric(8, 3), |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        icons::icon(ui, ico, if f == 7 { theme::gold() } else { col }, 14.0, "");
                        ui.label(RichText::new(format!("{name} {n}")).small().color(col));
                    });
                });
                if r.response.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.inv_filter = f;
                }
            }
        });

        // ── Filtered list, rebuilt only when something changes ──
        let q = self.inv_search.to_lowercase();
        let key = format!("{pid}|{}|{}|{q}|{}|{}", self.inv_filter, self.inv_sort, items.len(), limited_ids.len());
        if key != self.inv_cache_key {
            let f = self.inv_filter;
            let mut idx: Vec<usize> = (0..items.len())
                .filter(|&i| {
                    let it = &items[i];
                    (f == 0 || (f == 7 && limited_ids.contains(&it.asset_id)) || (f != 7 && inv_group(it.asset_type) == f)) && (q.is_empty() || it.name.to_lowercase().contains(&q))
                })
                .collect();
            match self.inv_sort {
                1 => idx.sort_by_key(|&i| items[i].created.unwrap_or(0)),
                2 => idx.sort_by(|&a, &b| items[a].name.to_lowercase().cmp(&items[b].name.to_lowercase())),
                _ => idx.sort_by_key(|&i| std::cmp::Reverse(items[i].created.unwrap_or(0))),
            }
            self.inv_idx = idx;
            self.inv_cache_key = key;
        }
        ui.label(RichText::new(format!("Showing {} of {} items · click an item to open it on Roblox", num(self.inv_idx.len() as u64), num(items.len() as u64))).small().color(theme::muted()));

        // ── Grid: only the visible rows are drawn ──
        let tile = 112.0;
        let gap = 8.0;
        let cols = ((ui.available_width() + gap) / (tile + gap)).floor().max(1.0) as usize;
        let rows = self.inv_idx.len().div_ceil(cols);
        let ver = s.icons_version;
        let idx = std::mem::take(&mut self.inv_idx);
        let _ = view_h;
        virtual_rows(ui, 150.0 + gap, rows, |ui, range| {
            for r in range {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for &i in idx.iter().skip(r * cols).take(cols) {
                        let it = &items[i];
                        let tex = self.item_icon(ui.ctx(), it.asset_id, ver);
                        let limited = limited_ids.contains(&it.asset_id);
                        let resp = card(ui, theme::wash(), false, Margin::same(6), |ui| {
                            ui.set_width(tile - 12.0);
                            ui.set_height(138.0);
                            ui.vertical_centered(|ui| {
                                icon_box(ui, tex.as_ref(), 84.0);
                                ui.add(egui::Label::new(RichText::new(&it.name).small().strong()).truncate());
                                ui.horizontal(|ui| {
                                    if limited {
                                        icons::icon(ui, icons::Ico::Star, theme::gold(), 12.0, "Limited");
                                    }
                                    ui.label(RichText::new(type_name(it.asset_type)).small().color(theme::muted()));
                                });
                            });
                        });
                        let resp = resp.response.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                        let resp = resp.on_hover_text(match it.created {
                            Some(c) => format!("{}\n{}  ·  got it {}", it.name, type_name(it.asset_type), fmt_full(c)),
                            None => format!("{}\n{}", it.name, type_name(it.asset_type)),
                        });
                        if resp.clicked() {
                            sys::open(&format!("https://www.roblox.com/catalog/{}", it.asset_id));
                        }
                    }
                });
                ui.add_space(gap);
            }
        });
        self.inv_idx = idx;
    }

    fn avatar_tab(&mut self, ui: &mut Ui, s: &mut Shared, idx: usize) {
        let pid = s.state.people[idx].id;
        if self.avatar_req.insert(pid) {
            worker::load_avatar(self.sh.clone(), pid);
        }
        let ver = s.avatar_ver.get(&pid).copied().unwrap_or(0);
        if self.avatar_tex.as_ref().map(|(i, v, _)| (*i, *v)) != Some((pid, ver)) {
            self.avatar_tex = std::fs::read(avatar_path(pid))
                .ok()
                .and_then(|b| image::load_from_memory(&b).ok())
                .map(|i| i.to_rgba8())
                .map(|img| {
                    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                    (pid, ver, ui.ctx().load_texture(format!("avatar{pid}"), ci, egui::TextureOptions::LINEAR))
                });
        }
        let wearing: Vec<u64> = s.state.people[idx].snap.avatar.as_ref().map(|a| a.iter().copied().collect()).unwrap_or_default();
        let icons_ver = s.icons_version;
        ui.horizontal_top(|ui| {
            card(ui, theme::wash(), false, Margin::same(8), |ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(300.0, 300.0), Sense::hover());
                match &self.avatar_tex {
                    Some((_, _, t)) => {
                        egui::Image::from_texture(egui::load::SizedTexture::from_handle(t)).paint_at(ui, rect);
                    }
                    None => {
                        theme::shimmer(ui, rect, 8.0);
                    }
                }
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(format!("WEARING NOW  ·  {} items", wearing.len())).size(11.0).strong().color(theme::muted()));
                if wearing.is_empty() {
                    ui.label(RichText::new("Loads on the next check.").small().color(theme::muted()));
                }
                tile_grid(ui, wearing.len(), 94.0, |ui, i| {
                    {
                        let aid = &wearing[i];
                        let tex = self.item_icon(ui.ctx(), *aid, icons_ver);
                        let name = s.state.assets.get(aid).cloned().unwrap_or_else(|| format!("item {aid}"));
                        let resp = card(ui, theme::wash(), false, Margin::same(5), |ui| {
                            ui.set_width(84.0);
                            ui.vertical_centered(|ui| {
                                icon_box(ui, tex.as_ref(), 64.0);
                                ui.add(egui::Label::new(RichText::new(&name).small()).truncate());
                            });
                        });
                        if resp.response.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&name).clicked() {
                            sys::open(&format!("https://www.roblox.com/catalog/{aid}"));
                        }
                    }
                });
                ui.add_space(6.0);
                ext_link(ui, "Open their avatar on Roblox", &format!("https://www.roblox.com/users/{pid}/profile"));
            });
        });
        self.avatar_extras(ui, s, pid);
    }

    /// Any picture file on disk, cached by key (None = not there yet)
    fn pic(&mut self, ctx: &egui::Context, key: String, path: std::path::PathBuf) -> Option<egui::TextureHandle> {
        if let Some(t) = self.pic_tex.get(&key) {
            return t.clone();
        }
        let t = std::fs::read(&path).ok().and_then(|b| image::load_from_memory(&b).ok()).map(|i| i.to_rgba8()).map(|img| {
            let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
            ctx.load_texture(key.clone(), ci, egui::TextureOptions::LINEAR)
        });
        self.pic_tex.insert(key, t.clone());
        t
    }

    /// Saved outfits + the avatars Watchtower saved over time
    fn avatar_extras(&mut self, ui: &mut Ui, s: &mut Shared, pid: u64) {
        let ver = s.avatar_ver.get(&pid).copied().unwrap_or(0);
        let ctx = ui.ctx().clone();

        // ── Saved outfits (folded; the list loads the first time you open it) ──
        ui.add_space(12.0);
        let title = match s.outfits.get(&pid) {
            Some(Some(Ok(l))) => format!("SAVED OUTFITS  ·  {}", l.len()),
            _ => "SAVED OUTFITS".to_string(),
        };
        egui::CollapsingHeader::new(RichText::new(title).size(11.0).strong().color(theme::muted())).id_salt(("outfits_fold", pid)).show(ui, |ui| {
        if !s.outfits.contains_key(&pid) {
            s.outfits.insert(pid, None);
            worker::load_outfits(self.sh.clone(), pid);
        }
        match s.outfits.get(&pid).cloned().flatten() {
            None => {
                let note = s.outfit_note.get(&pid).cloned().unwrap_or_else(|| "Loading saved outfits…".to_string());
                ui.label(RichText::new(note).small().color(theme::muted()));
                tile_grid(ui, 5, 120.0, |ui, _| skeleton(ui, egui::vec2(120.0, 136.0), 8.0));
            }
            Some(Err(e)) => {
                let mut retry = false;
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Couldn't load ({e})")).small().color(theme::muted()));
                    retry = ui.button("Try again").clicked();
                });
                if retry {
                    // Dropping the entry makes the next frame start a fresh load
                    s.outfits.remove(&pid);
                }
            }
            Some(Ok(list)) => {
                if list.is_empty() {
                    ui.label(RichText::new("They haven't saved any outfits (or they're private).").small().color(theme::muted()));
                } else {
                    ui.label(RichText::new("Click one to see what's in it.").small().color(theme::muted()));
                }
                tile_grid(ui, list.len(), 120.0, |ui, i| {
                    {
                        let o = &list[i];
                        let tex = self.pic(&ctx, format!("outfit{}:{ver}", o.id), outfit_path(o.id));
                        let on = self.sel_outfit == Some(o.id);
                        let r = card(ui, theme::wash(), on, Margin::same(5), |ui| {
                            ui.set_width(110.0);
                            ui.vertical_centered(|ui| {
                                icon_box(ui, tex.as_ref(), 100.0);
                                ui.add(egui::Label::new(RichText::new(&o.name).small()).truncate());
                            });
                        });
                        if r.response.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&o.name).clicked() {
                            self.sel_outfit = if on { None } else { Some(o.id) };
                        }
                    }
                });
                if let Some(oid) = self.sel_outfit.filter(|o| list.iter().any(|x| x.id == *o)) {
                    let name = list.iter().find(|x| x.id == oid).map(|x| x.name.clone()).unwrap_or_default();
                    Frame::new().fill(theme::inset()).corner_radius(8).inner_margin(Margin::same(8)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(format!("In \"{name}\"")).strong());
                        match s.outfit_items.get(&oid).cloned() {
                            None => {
                                if self.item_req.insert(oid) {
                                    worker::load_outfit_items(self.sh.clone(), oid);
                                }
                                ui.spinner();
                            }
                            Some(items) => {
                                let icons_ver = s.icons_version;
                                tile_grid(ui, items.len(), 84.0, |ui, i| {
                                    {
                                        let (aid, an) = items[i].clone();
                                        let tex = self.item_icon(&ctx, aid, icons_ver);
                                        let r = card(ui, theme::wash(), false, Margin::same(4), |ui| {
                                            ui.set_width(76.0);
                                            ui.vertical_centered(|ui| {
                                                icon_box(ui, tex.as_ref(), 56.0);
                                                ui.add(egui::Label::new(RichText::new(&an).small()).truncate());
                                            });
                                        });
                                        if r.response.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&an).clicked() {
                                            sys::open(&format!("https://www.roblox.com/catalog/{aid}"));
                                        }
                                    }
                                });
                            }
                        }
                    });
                }
            }
        }
        });

        // ── Avatars over time (saved by Watchtower, folded) ──
        ui.add_space(6.0);
        let mut hist = s.state.avatar_hist.get(&pid).cloned().unwrap_or_default();
        hist.sort_by(|a, b| b.cmp(a));
        egui::CollapsingHeader::new(RichText::new(format!("AVATAR HISTORY  ·  {}", hist.len())).size(11.0).strong().color(theme::muted())).id_salt(("hist_fold", pid)).show(ui, |ui| {
        if hist.is_empty() {
            ui.label(RichText::new("Nothing saved yet. The first picture is taken on the next check, then one every time they change their look. Roblox doesn't keep older avatars, so it starts from now.").small().color(theme::muted()));
        } else {
            ui.label(RichText::new("Saved each time their look changes, newest first.").small().color(theme::muted()));
        }
        tile_grid(ui, hist.len(), 140.0, |ui, i| {
            {
                let t = hist[i];
                let tex = self.pic(&ctx, format!("hist{pid}_{t}"), avatar_hist_path(pid, t));
                card(ui, theme::wash(), false, Margin::same(5), |ui| {
                    ui.set_width(130.0);
                    ui.vertical_centered(|ui| {
                        icon_box(ui, tex.as_ref(), 120.0).on_hover_text(fmt_full(t));
                        stamp_line(ui, &[P::At(t)], true);
                    });
                });
            }
        });
        });
    }

    /// "Stop tracking X?" in the middle of the screen, everything else dimmed
    fn stop_tracking_modal(&mut self, ctx: &egui::Context, s: &mut Shared) -> bool {
        let Some(pid) = self.confirm_remove else { return false };
        let Some(idx) = s.state.people.iter().position(|p| p.id == pid) else {
            self.confirm_remove = None;
            return false;
        };
        let name = s.state.people[idx].label();
        let (mut remove, mut cancel) = (false, false);
        let mr = egui::Modal::new(egui::Id::new("stop_tracking")).backdrop_color(egui::Color32::from_black_alpha(150)).frame(modal_frame(ctx)).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new(format!("Stop tracking {name}?")).size(18.0).strong());
            ui.add_space(4.0);
            ui.label(RichText::new("Watchtower stops checking them. Everything already in the Timeline stays.").color(theme::muted()));
            ui.add_space(14.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(Button::new(RichText::new("Stop tracking").strong().color(egui::Color32::WHITE)).fill(theme::RED)).clicked() {
                    remove = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
        if cancel || mr.should_close() {
            self.confirm_remove = None;
        }
        if remove {
            s.state.people.remove(idx);
            if self.selected == Some(pid) {
                self.selected = s.state.people.iter().find(|p| !p.hidden).map(|p| p.id);
            }
            self.confirm_remove = None;
            return true;
        }
        false
    }

    /// Floating profile card for anyone (opened from friend/follower lists)
    fn profile_card_window(&mut self, ctx: &egui::Context, s: &mut Shared) {
        let Some(id) = self.card_for else { return };
        let mut open = true;
        if !s.user_cards.contains_key(&id) && self.card_req.insert(id) {
            worker::load_user_card(self.sh.clone(), id);
        }
        let mut track = false;
        let mr = egui::Modal::new(egui::Id::new("profile_card")).backdrop_color(egui::Color32::from_black_alpha(150)).frame(modal_frame(ctx)).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Profile card").size(13.0).strong().color(theme::muted()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("✕").on_hover_text("Close (Esc)").clicked() {
                        open = false;
                    }
                });
            });
            ui.add_space(4.0);
            match s.user_cards.get(&id) {
                None => {
                    ui.horizontal(|ui| {
                        skeleton(ui, egui::vec2(56.0, 56.0), 28.0);
                        ui.vertical(|ui| skeleton_lines(ui, 3, 220.0));
                    });
                    ui.add_space(6.0);
                    skeleton_lines(ui, 3, 360.0);
                }
                Some(c) if c.error.is_some() => {
                    ui.label(RichText::new(format!("Couldn't load: {}", c.error.as_deref().unwrap_or(""))).color(theme::AMBER));
                }
                Some(c) => {
                    let c = c.clone();
                    let tex = if c.has_head { self.card_head(ui.ctx(), id) } else { None };
                    ui.horizontal(|ui| {
                        avatar(ui, tex.as_ref(), &c.name, 64.0, if c.banned { theme::RED } else { theme::muted() });
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.horizontal_wrapped(|ui| {
                                let shown = if c.display.is_empty() { c.name.clone() } else { c.display.clone() };
                                ui.label(RichText::new(shown).strong().size(17.0));
                                draw_pills(ui, &pill_list(&s.state, id));
                                if c.banned {
                                    text_pill(ui, "Banned", theme::RED);
                                }
                            });
                            ui.label(RichText::new(format!("@{}  ·  ID {id}", c.name)).small().color(theme::muted()));
                            ui.horizontal_wrapped(|ui| {
                                for (v, n) in [(c.friends, "friends"), (c.followers, "followers"), (c.following, "following")] {
                                    ui.label(RichText::new(v.map(num).unwrap_or_else(|| "?".into())).strong());
                                    ui.label(RichText::new(n).small().color(theme::muted()));
                                    ui.add_space(6.0);
                                }
                            });
                        });
                    });
                    if let Some(t) = c.created {
                        self.join_line(ui, t, "");
                    }
                    Frame::new().fill(theme::inset()).corner_radius(6).inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if c.bio.trim().is_empty() {
                            ui.label(RichText::new("No bio").italics().color(theme::muted()));
                        } else {
                            ui.label(&c.bio);
                        }
                    });
                    ui.horizontal(|ui| {
                        ext_link(ui, "Roblox profile", &worker::profile(id));
                        ext_link(ui, "Rolimons", &format!("https://www.rolimons.com/player/{id}"));
                        if s.state.people.iter().any(|p| p.id == id) {
                            ui.label(RichText::new("Already tracked").small().color(theme::muted()));
                        } else if ui.button("Track them").clicked() {
                            track = true;
                        }
                    });
                }
            }
        });
        if mr.should_close() {
            open = false;
        }
        if track {
            let (sh, wake) = (self.sh.clone(), self.wake.clone());
            std::thread::spawn(move || worker::add_person(sh, wake, id.to_string()));
        }
        if !open {
            self.card_for = None;
            self.card_tex.clear();
        }
    }
}

// ── Trading tab ────────────────────────────────────────────────

fn trade_status_col(status: &str) -> egui::Color32 {
    match status {
        "Open" => theme::VERIFIED,
        "Completed" => theme::DC_ONLINE,
        "Countered" => theme::AMBER,
        "InactiveDeclined" | "Declined" => theme::RED,
        _ => theme::muted(),
    }
}

fn offer_value(o: &TradeOffer, roli: &HashMap<u64, RoliItem>) -> u64 {
    o.items.iter().map(|i| roli.get(&i.asset_id).map(|r| r.default_value.max(0) as u64).unwrap_or(i.rap)).sum::<u64>() + o.robux
}

impl App {
    /// One side of a trade: tinted box with item tiles and totals
    fn offer_box(&mut self, ui: &mut Ui, title: &str, o: Option<&TradeOffer>, tint: egui::Color32, roli: &HashMap<u64, RoliItem>, ver: u64) {
        Frame::new()
            .fill(tint.gamma_multiply(0.07))
            .corner_radius(8)
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(title).size(11.0).strong().color(tint));
                let Some(o) = o else {
                    ui.label(RichText::new("Loading on the next check…").small().color(theme::muted()));
                    return;
                };
                ui.horizontal_wrapped(|ui| {
                    for i in &o.items {
                        let tex = self.item_icon(ui.ctx(), i.asset_id, ver);
                        let r = roli.get(&i.asset_id);
                        let resp = card(ui, theme::wash(), false, Margin::same(6), |ui| {
                            ui.set_width(104.0);
                            ui.vertical_centered(|ui| {
                                icon_box(ui, tex.as_ref(), 64.0);
                                ui.add(egui::Label::new(RichText::new(&i.name).small().strong()).truncate());
                                if let Some(r) = r.filter(|r| r.value >= 0) {
                                    ui.label(RichText::new(format!("Value {}", num(r.value as u64))).small().color(theme::gold()));
                                }
                                ui.label(RichText::new(format!("RAP {}", num(i.rap))).small().color(theme::rap()));
                                if let Some(n) = i.serial {
                                    ui.label(RichText::new(format!("#{n}")).small().color(theme::muted()));
                                }
                                ext_link(ui, "Owners", &format!("https://www.rolimons.com/uaid/{}", i.uaid));
                            });
                        });
                        let tip = match r {
                            Some(r) => format!("{}\nDemand: {}  ·  Trend: {}{}{}{}", i.name, r.demand_label(), r.trend_label(), if r.projected { "\nPROJECTED" } else { "" }, if r.hyped { "\nHyped" } else { "" }, if r.rare { "\nRare" } else { "" }),
                            None => i.name.clone(),
                        };
                        resp.response.on_hover_text(tip);
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("Value {}", num(offer_value(o, roli)))).strong().color(theme::gold()));
                    ui.label(RichText::new(format!("RAP {}", num(o.rap()))).color(theme::rap()));
                    if o.robux > 0 {
                        ui.label(RichText::new(format!("+ R$ {}", num(o.robux))).color(theme::gold()));
                    }
                });
            });
    }
}


impl App {
    fn trading(&mut self, ui: &mut Ui, s: &mut Shared) {
        ui.horizontal(|ui| {
            ui.heading(RichText::new("Trading").color(theme::gold()));
            ext_link(ui, "Open trades on Roblox", "https://www.roblox.com/trades");
        });
        let me = s.state.people.iter().find(|p| p.me).map(|p| p.id);
        if s.state.settings.cookie_enc.is_none() {
            ui.label(RichText::new("Your own trades need the Roblox cookie (Settings). Limiteds work without it.").color(theme::AMBER));
        }
        if me.is_none() {
            ui.label(RichText::new("Tick \"This is me\" on your own account in Roblox People, so the app knows which side of a trade is yours.").color(theme::AMBER));
        }

        ui.horizontal(|ui| {
            for (t, name, b) in [
                (TTab::Inbound, "Inbound", "Inbound"),
                (TTab::Outbound, "Outbound", "Outbound"),
                (TTab::Completed, "Completed", "Completed"),
                (TTab::Inactive, "Inactive", "Inactive"),
            ] {
                let n = s.state.trades.values().filter(|tr| tr.boxed == b).count();
                if ui.selectable_label(self.trade_tab == t, format!("{name} ({n})")).clicked() {
                    self.trade_tab = t;
                }
            }
            if ui.selectable_label(self.trade_tab == TTab::Limiteds, "Limiteds").clicked() {
                self.trade_tab = TTab::Limiteds;
            }
        });
        ui.separator();

        if self.trade_tab == TTab::Limiteds {
            self.limiteds(ui, s, me);
            return;
        }
        let b = match self.trade_tab {
            TTab::Inbound => "Inbound",
            TTab::Outbound => "Outbound",
            TTab::Completed => "Completed",
            _ => "Inactive",
        };
        let mut list: Vec<&Trade> = s.state.trades.values().filter(|t| t.boxed == b).collect();
        list.sort_by(|a, b| b.created.cmp(&a.created));
        if list.is_empty() {
            ui.label(RichText::new("No trades here yet.").color(theme::muted()));
            return;
        }
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for t in list {
                card(ui, theme::wash(), false, Margin::same(10), |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(&t.partner).strong());
                        let col = trade_status_col(&t.status);
                        text_pill(ui, &t.status, col);
                        stamp_line(ui, &[P::T("Sent"), P::At(t.created)], true);
                        if let (Some(e), "Inbound" | "Outbound") = (t.expiration, t.boxed.as_str()) {
                            stamp_line(ui, &[P::T("·  expires"), P::At(e)], true);
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ext_link(ui, "Profile", &worker::profile(t.partner_id));
                        });
                    });
                    let ver = s.icons_version;
                    ui.columns(2, |cols| {
                        self.offer_box(&mut cols[0], "YOU GIVE", t.give.as_ref(), theme::RED, &s.roli, ver);
                        self.offer_box(&mut cols[1], "YOU GET", t.get.as_ref(), theme::DC_ONLINE, &s.roli, ver);
                    });
                    if let (Some(g), Some(r)) = (&t.give, &t.get) {
                        let diff = offer_value(r, &s.roli) as i64 - offer_value(g, &s.roli) as i64;
                        let rdiff = (r.rap() + r.robux) as i64 - (g.rap() + g.robux) as i64;
                        let col = if diff >= 0 { theme::DC_ONLINE } else { theme::RED };
                        let sg = |d: i64| if d >= 0 { "+" } else { "-" };
                        ui.add_space(4.0);
                        card(ui, theme::wash(), false, Margin::symmetric(10, 5), |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let verdict = if diff > 0 { "You win" } else if diff < 0 { "You lose" } else { "Even" };
                                ui.label(RichText::new(format!("{verdict}  {}{} value", sg(diff), num(diff.unsigned_abs()))).strong().color(col));
                                ui.label(RichText::new(format!("·  RAP {}{}", sg(rdiff), num(rdiff.unsigned_abs()))).color(theme::muted()));
                            });
                        });
                    }
                });
                ui.add_space(6.0);
            }
        });
    }

    fn limiteds(&mut self, ui: &mut Ui, s: &mut Shared, me: Option<u64>) {
        if self.trade_person.is_none() {
            self.trade_person = me.or(s.state.people.first().map(|p| p.id));
        }
        // Compare everyone tracked, highest value first
        let mut board: Vec<(u64, String, u64, u64, usize)> = s
            .state
            .people
            .iter()
            .filter_map(|p| p.snap.limiteds.as_ref().map(|l| {
                let (r, v, c) = inv_totals(l, &s.roli);
                (p.id, p.label(), r, v, c)
            }))
            .collect();
        board.sort_by(|a, b| b.3.cmp(&a.3));
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if !board.is_empty() {
                ui.label(RichText::new("Everyone you track").strong());
                for (rank, (id, name, r, v, c)) in board.iter().enumerate() {
                    let sel = self.trade_person == Some(*id);
                    let resp = Frame::new()
                        .fill(if sel { theme::card_hi() } else { theme::card() })
                        .corner_radius(6)
                        .inner_margin(Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("#{}", rank + 1)).monospace().color(theme::muted()));
                                ui.label(RichText::new(name).strong());
                                ui.label(RichText::new(format!("Value {}", num(*v))).color(theme::gold()));
                                ui.label(RichText::new(format!("RAP {}", num(*r))).color(theme::rap()));
                                ui.label(RichText::new(format!("{c} limiteds")).small().color(theme::muted()));
                            });
                        })
                        .response
                        .interact(Sense::click());
                    if resp.clicked() {
                        self.trade_person = Some(*id);
                    }
                    ui.add_space(2.0);
                }
                ui.add_space(8.0);
            }
            let Some(pid) = self.trade_person else {
                ui.label(RichText::new("Track someone in Roblox People first.").color(theme::muted()));
                return;
            };
            let name = s.state.people.iter().find(|p| p.id == pid).map(|p| p.label()).unwrap_or_default();
            ui.heading(RichText::new(name).strong());
            self.value_panel(ui, s, pid);
        });
    }
}

// ── Settings tab ───────────────────────────────────────────────

impl App {
    fn settings(&mut self, ui: &mut Ui, s: &mut Shared) -> bool {
        let mut changed = false;
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            // One centred column with a max width, so lines stay readable on wide windows
            let avail = ui.available_width();
            let w = avail.min(860.0);
            ui.horizontal_top(|ui| {
                ui.add_space(((avail - w) / 2.0).max(0.0));
                ui.vertical(|ui| {
                    ui.set_width(w);
                    changed |= self.settings_page(ui, s);
                });
            });
        });
        changed
    }

    fn settings_page(&mut self, ui: &mut Ui, s: &mut Shared) -> bool {
        let mut changed = false;
        {
            ui.label(RichText::new("Settings").size(24.0).strong());
            ui.label(RichText::new(format!("Watchtower {}  ·  everything saves by itself as you change it.", env!("CARGO_PKG_VERSION"))).small().color(theme::muted()));
            ui.add_space(8.0);
            tab_strip(
                ui,
                "stabs",
                &mut self.stab,
                &[
                    (0u8, "General", Some(icons::Ico::Star)),
                    (1, "Notifications", Some(icons::Ico::Bubble)),
                    (2, "Roblox", Some(icons::Ico::Shield)),
                    (3, "Discord", Some(icons::Ico::Group)),
                    (4, "Your data", Some(icons::Ico::BoxPlus)),
                ],
                false,
                |_, _| {},
            );
            ui.add_space(10.0);
            changed |= self.settings_body(ui, s);
        }
        changed
    }

    fn settings_body(&mut self, ui: &mut Ui, s: &mut Shared) -> bool {
        let mut changed = false;
        let ctx = ui.ctx().clone();

        match self.stab {
            0 => {
        // ── Appearance ──
        settings_section(ui, icons::Ico::Star, "Appearance", "How the app looks. Colours that mean something (dates, times, value, bad events) stay the same in every theme.", theme::wash(), |ui| {
            setting_row(ui, "Light mode", "Every theme has a dark and a light version.", |ui| {
                if toggle(ui, &mut s.state.settings.light).changed() {
                    theme::set_light(s.state.settings.light);
                    theme::apply(&ctx);
                    changed = true;
                }
            });
            setting_row(ui, "UI size", "Makes everything bigger or smaller. Smaller fits more on a small window.", |ui| {
                let mut sc = s.state.settings.ui_scale;
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    tab_strip(ui, "ui_scale", &mut sc, &[(80u16, "80%", None), (90, "90%", None), (100, "100%", None), (110, "110%", None), (125, "125%", None), (150, "150%", None)], false, |_, _| {});
                });
                if sc != s.state.settings.ui_scale {
                    s.state.settings.ui_scale = sc;
                    ctx.set_zoom_factor(sc as f32 / 100.0);
                    changed = true;
                }
            });
            ui.add_space(4.0);
            let cur = s.state.settings.theme.clone();
            let light = s.state.settings.light;
            tile_grid(ui, theme::THEMES.len(), 176.0, |ui, i| {
                let tt = theme::THEMES[i];
                let th = *tt.mode(light);
                let on = cur == tt.key || (cur.is_empty() && i == 0);
                let r = card(ui, th.wash, on, Margin::same(8), |ui| {
                    ui.set_width(160.0);
                    // Little preview of the theme
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(160.0, 70.0), Sense::hover());
                    let p = ui.painter_at(rect);
                    p.rect_filled(rect, 7, th.bg);
                    if th.glow > 0.0 {
                        p.add(theme::glow_shape(rect.left_top(), 150.0, th.bg_top.gamma_multiply((th.glow * 1.5).min(1.0))));
                    }
                    let pf = if th.mono { egui::FontId::monospace(10.5) } else { egui::FontId::proportional(11.0) };
                    p.text(rect.left_top() + egui::vec2(9.0, 8.0), egui::Align2::LEFT_TOP, "Watchtower", pf, th.accent);
                    p.add(theme::grad_shape(egui::Rect::from_min_size(rect.left_top() + egui::vec2(9.0, 30.0), egui::vec2(52.0, 18.0)), 9.0, th.pill_a, th.pill_b, egui::vec2(0.35, 1.0)));
                    p.rect_filled(egui::Rect::from_min_size(rect.left_top() + egui::vec2(70.0, 30.0), egui::vec2(80.0, 30.0)), 5, th.card_hi);
                    p.rect_filled(egui::Rect::from_min_size(rect.left_top() + egui::vec2(76.0, 37.0), egui::vec2(46.0, 4.0)), 2, th.text);
                    p.rect_filled(egui::Rect::from_min_size(rect.left_top() + egui::vec2(76.0, 46.0), egui::vec2(30.0, 4.0)), 2, th.muted);
                    p.rect_stroke(rect, 7, egui::Stroke::new(1.0_f32, th.line), egui::StrokeKind::Inside);
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.add(egui::Label::new(RichText::new(tt.name).strong()).selectable(false));
                        if i == 0 {
                            ui.add(egui::Label::new(RichText::new("Default").small().color(theme::muted())).selectable(false));
                        }
                    });
                    ui.add(egui::Label::new(RichText::new(tt.blurb).small().color(theme::muted())).selectable(false));
                });
                if r.response.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
                    s.state.settings.theme = tt.key.to_string();
                    theme::set(tt.key);
                    theme::apply(&ctx);
                    changed = true;
                }
            });
            ui.add_space(10.0);
            ui.label(RichText::new("DATE AND TIME COLOURS").size(11.0).strong().color(theme::muted()));
            ui.add_space(2.0);
            let st = &mut s.state.settings;
            let mut dt = false;
            let swatch = |c: [u8; 3]| egui::Color32::from_rgb(c[0], c[1], c[2]);
            setting_row(ui, "Dates", "Days like \"3 December\". A soft tint by default so they don't stand out too much.", |ui| {
                if ui.add_enabled(st.date_color != theme::DEFAULT_DATE, Button::new("Reset")).clicked() {
                    st.date_color = theme::DEFAULT_DATE;
                    dt = true;
                }
                dt |= ui.color_edit_button_srgb(&mut st.date_color).changed();
                ui.label(RichText::new("3 December").color(swatch(st.date_color)));
            });
            setting_row(ui, "Times", "Clock times like 14:32.", |ui| {
                if ui.add_enabled(st.time_color != theme::DEFAULT_TIME, Button::new("Reset")).clicked() {
                    st.time_color = theme::DEFAULT_TIME;
                    dt = true;
                }
                dt |= ui.color_edit_button_srgb(&mut st.time_color).changed();
                ui.label(RichText::new("14:32").monospace().color(swatch(st.time_color)));
            });
            if dt {
                theme::set_date_time(st.date_color, st.time_color);
                changed = true;
            }
        });

                let st = &mut s.state.settings;
        // ── Checking ──
        settings_section(ui, icons::Ico::Radar, "Checking", "How often Watchtower looks at Roblox for changes.", theme::cat_color(Cat::Presence), |ui| {
            setting_row(ui, &format!("Check every {}", human_secs(st.interval_secs)), "Shorter is more exact: a change is timed between the two checks around it. Very short times with many people can make Roblox say \"too many requests\".", |ui| {
                changed |= ui.add(egui::Slider::new(&mut st.interval_secs, 30..=1800).show_value(false).logarithmic(true)).changed();
            });
        });

        // ── Window ──
        settings_section(ui, icons::Ico::All, "Window", "What happens when you close the window or start your PC.", theme::wash(), |ui| {
            setting_row(ui, "Keep running when closed", "The × button hides the window and Watchtower keeps checking in the background. Off: × quits the app.", |ui| {
                changed |= toggle(ui, &mut st.keep_running).changed();
            });
            setting_row(ui, "Start with Windows", "Opens minimized when you log in, so you never miss a change.", |ui| {
                if toggle(ui, &mut st.autostart).changed() {
                    sys::set_autostart(st.autostart);
                    changed = true;
                }
            });
        });

            }
            1 => {
        let st = &mut s.state.settings;
        // ── Notifications ──
        settings_section(ui, icons::Ico::Bubble, "Notifications", "Windows pop-ups when something changes. Everything is still saved in the Timeline either way.", theme::cat_color(Cat::Me), |ui| {
            setting_row(ui, "Windows notifications", "Show a pop-up in the corner of the screen.", |ui| {
                changed |= toggle(ui, &mut st.notify).changed();
            });
            setting_row(ui, "Sound", "Play Windows' notification sound with each pop-up.", |ui| {
                changed |= toggle(ui, &mut st.sound).changed();
            });
            setting_row(ui, "Try it", "Sends one test pop-up now.", |ui| {
                if ui.button("Send a test notification").clicked() {
                    sys::toast("Watchtower", "Test notification. Looks good.", st.sound);
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new("WHAT TO NOTIFY ABOUT").size(11.0).strong().color(theme::muted()));
            ui.add_space(2.0);
            for c in Cat::ALL {
                let mut on = st.notify_cats.contains(&c);
                ui.horizontal(|ui| {
                    if toggle(ui, &mut on).changed() {
                        if on {
                            st.notify_cats.insert(c);
                        } else {
                            st.notify_cats.remove(&c);
                        }
                        changed = true;
                    }
                    let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 4.5, theme::cat_color(c));
                    ui.label(RichText::new(c.label()).strong());
                    ui.label(RichText::new(cat_desc(c)).small().color(theme::muted()));
                });
            }
        });

            }
            2 => {
        let st = &mut s.state.settings;
        // ── Roblox account ──
        let has = st.cookie_enc.is_some();
        settings_section(ui, icons::Ico::Shield, "Roblox account", "Optional. Your login cookie lets Watchtower see what only you can see.", theme::gold(), |ui| {
            ui.horizontal(|ui| {
                if has {
                    status_pill(ui, theme::STATUS_GAME, "Connected");
                } else {
                    status_pill(ui, theme::muted(), "Not connected");
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new("Without it: friends, followers, profile, groups, avatar and badges for everyone you track.").small().color(theme::muted()));
            ui.label(RichText::new("With it, also: which game people are in, your trades, and the Me tab (messages, friend requests, logged-in devices, Robux).").small().color(theme::muted()));
            ui.add_space(6.0);
            if has && !self.cookie_edit {
                setting_row(ui, "Your cookie is saved", "Encrypted on this PC. Replace it if you logged out of Roblox or it stopped working.", |ui| {
                    if ui.button(RichText::new("Remove").color(theme::RED)).clicked() {
                        st.cookie_enc = None;
                        changed = true;
                    }
                    if ui.button("Replace").clicked() {
                        self.cookie_edit = true;
                    }
                });
            } else {
                setting_row(ui, if has { "Replace cookie" } else { "Add your cookie" }, "On roblox.com: F12 → Application → Cookies → .ROBLOSECURITY, copy the value.", |ui| {
                    if has && ui.button("Cancel").clicked() {
                        self.cookie_edit = false;
                        self.cookie_text.clear();
                    }
                    if ui.add_enabled(!self.cookie_text.trim().is_empty(), Button::new("Save")).clicked() {
                        let c = self.cookie_text.trim().trim_start_matches(".ROBLOSECURITY=").to_string();
                        st.cookie_enc = sys::protect_hex(&c);
                        self.cookie_text.clear();
                        self.cookie_edit = false;
                        changed = true;
                        self.wake.poke();
                    }
                    ui.add(TextEdit::singleline(&mut self.cookie_text).password(true).hint_text("Paste it here").desired_width(150.0));
                });
            }
            ui.label(RichText::new("The cookie gives full access to your account. It stays on this PC, encrypted with your Windows login, and only ever goes to roblox.com. Never paste it anywhere else.").small().color(theme::AMBER));
        });

            }
            3 => {
        // ── Discord (was the Watch & bridge tab) ──
        card(ui, theme::cat_color(Cat::Discord), false, Margin::same(16), |ui| {
            ui.set_width(ui.available_width());
            changed |= self.discord(ui, s, false);
        });
            }
            _ => {
        // ── Data ──
        settings_section(ui, icons::Ico::BoxPlus, "Your data", "Everything Watchtower saves stays in this folder on your PC.", theme::cat_color(Cat::Counts), |ui| {
            let dir = data_dir();
            ui.label(RichText::new(dir.display().to_string()).monospace().color(theme::muted()));
            ui.label(
                RichText::new(format!(
                    "{} events  ·  {} people tracked  ·  {} chats saved",
                    num(s.events.len() as u64),
                    s.state.people.len(),
                    s.chats.len()
                ))
                .small()
                .color(theme::muted()),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ext_link(ui, "Open data folder", &dir.display().to_string());
                if ui.button("Export history to CSV").clicked() {
                    if let Some(p) = export_csv(&s.events) {
                        sys::open(&p.display().to_string());
                    }
                }
            });
        });
            }
        }
        changed
    }
}
