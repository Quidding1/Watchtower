// ═══════════════════════════════════════════════════════════════
//  icons.rs: small vector icons, drawn so they look the same
//  everywhere (no emoji font needed). Coordinates are for a 16 px box.
// ═══════════════════════════════════════════════════════════════

use crate::model::{Event, Kind, Source};
use crate::theme;
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};

#[derive(Clone, Copy, PartialEq)]
pub enum Ico {
    Mic,
    MicOff,
    Head,
    HeadOff,
    Cam,
    CamOff,
    Screen,
    ScreenOff,
    VoiceJoin,
    VoiceLeave,
    Game,
    Music,
    Stream,
    Eye,
    Bubble,
    Medal,
    StatusOn,
    StatusIdle,
    StatusDnd,
    StatusOff,
    FriendAdd,
    FriendRemove,
    FriendBan,
    Request,
    Follow,
    Unfollow,
    Pencil,
    Ban,
    Group,
    Shirt,
    Studio,
    Trade,
    BoxPlus,
    BoxMinus,
    Image,
    Door,
    Radar,
    Search,
    Hat,
    Diamond,
    Face,
    Sword,
    Emote,
    Star,
    Cog,
    Link,
    All,
    Shield,
    Robux,
    Tower,
}

// ── Drawing helpers ────────────────────────────────────────────

struct Pen<'a> {
    p: &'a Painter,
    c: Pos2,
    k: f32,
    col: Color32,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.c + Vec2::new(x, y) * self.k
    }
    fn line(&self, a: (f32, f32), b: (f32, f32), w: f32, col: Color32) {
        self.p.line_segment([self.at(a.0, a.1), self.at(b.0, b.1)], Stroke::new(w * self.k, col));
    }
    fn l(&self, a: (f32, f32), b: (f32, f32)) {
        self.line(a, b, 1.6, self.col);
    }
    fn dot(&self, x: f32, y: f32, r: f32, col: Color32) {
        self.p.circle_filled(self.at(x, y), r * self.k, col);
    }
    fn ring(&self, x: f32, y: f32, r: f32, w: f32) {
        self.p.circle_stroke(self.at(x, y), r * self.k, Stroke::new(w * self.k, self.col));
    }
    fn rect(&self, a: (f32, f32), b: (f32, f32), round: f32, fill: bool) {
        let r = Rect::from_two_pos(self.at(a.0, a.1), self.at(b.0, b.1));
        if fill {
            self.p.rect_filled(r, round * self.k, self.col);
        } else {
            self.p.rect_stroke(r, round * self.k, Stroke::new(1.5 * self.k, self.col), egui::StrokeKind::Inside);
        }
    }
    fn poly(&self, pts: &[(f32, f32)], fill: bool) {
        let v: Vec<Pos2> = pts.iter().map(|(x, y)| self.at(*x, *y)).collect();
        if fill {
            self.p.add(Shape::convex_polygon(v, self.col, Stroke::NONE));
        } else {
            self.p.add(Shape::closed_line(v, Stroke::new(1.5 * self.k, self.col)));
        }
    }
    /// Arc around (cx, cy), angles in degrees (0 = right, 90 = down)
    fn arc(&self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) {
        let pts: Vec<Pos2> = (0..=16)
            .map(|i| {
                let a = (a0 + (a1 - a0) * i as f32 / 16.0).to_radians();
                self.at(cx + r * a.cos(), cy + r * a.sin())
            })
            .collect();
        self.p.add(Shape::line(pts, Stroke::new(1.6 * self.k, self.col)));
    }
    /// Red slash with a dark edge, for "off" icons
    fn slash(&self) {
        self.line((-6.5, -6.5), (6.5, 6.5), 3.6, theme::panel());
        self.line((-6.5, -6.5), (6.5, 6.5), 1.8, theme::RED);
    }
    /// Classic user silhouette: round head over a shoulder dome, both inside the 16 px box.
    /// `grow` widens both shapes (used to cut a gap behind an overlapping person).
    fn person_shape(&self, x: f32, col: Color32, grow: f32) {
        self.dot(x, -3.0, 3.0 + grow, col);
        let (cy, r) = (7.0, 5.4 + grow);
        let pts: Vec<Pos2> = (0..=20)
            .map(|i| {
                let a = (180.0 + 180.0 * i as f32 / 20.0_f32).to_radians();
                self.at(x + r * a.cos(), cy + r * a.sin())
            })
            .collect();
        self.p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
    }
    fn person(&self, x: f32, col: Color32) {
        self.person_shape(x, col, 0.0);
    }
    fn mic(&self) {
        self.rect((-2.3, -6.5), (2.3, 1.5), 2.3, true);
        self.arc(0.0, -0.5, 4.6, 0.0, 180.0);
        self.l((0.0, 4.1), (0.0, 6.5));
        self.l((-2.8, 6.5), (2.8, 6.5));
    }
    fn head(&self) {
        self.arc(0.0, 1.0, 5.6, 180.0, 360.0);
        self.rect((-7.0, 0.5), (-3.6, 6.0), 1.2, true);
        self.rect((3.6, 0.5), (7.0, 6.0), 1.2, true);
    }
    fn cam(&self) {
        self.rect((-7.0, -4.0), (2.5, 4.0), 1.5, false);
        self.poly(&[(3.0, 0.0), (7.0, -3.5), (7.0, 3.5)], true);
    }
    fn screen(&self) {
        self.rect((-7.0, -5.5), (7.0, 3.0), 1.0, false);
        self.l((0.0, 3.0), (0.0, 5.5));
        self.l((-3.0, 5.8), (3.0, 5.8));
    }
    fn speaker(&self) {
        self.poly(&[(-6.5, -2.2), (-3.5, -2.2), (0.0, -5.5), (0.0, 5.5), (-3.5, 2.2), (-6.5, 2.2)], true);
    }
}

/// Paints an icon centred on `c`, `size` px wide
pub fn paint(p: &Painter, c: Pos2, size: f32, ico: Ico, col: Color32) {
    let pen = Pen { p, c, k: size / 16.0, col };
    match ico {
        Ico::Mic => pen.mic(),
        Ico::MicOff => {
            pen.mic();
            pen.slash();
        }
        Ico::Head => pen.head(),
        Ico::HeadOff => {
            pen.head();
            pen.slash();
        }
        Ico::Cam => pen.cam(),
        Ico::CamOff => {
            pen.cam();
            pen.slash();
        }
        Ico::Screen => {
            pen.screen();
            pen.l((0.0, 1.2), (0.0, -3.2));
            pen.l((-2.2, -1.2), (0.0, -3.4));
            pen.l((2.2, -1.2), (0.0, -3.4));
        }
        Ico::ScreenOff => {
            pen.screen();
            pen.slash();
        }
        Ico::VoiceJoin => {
            pen.speaker();
            pen.arc(0.0, 0.0, 3.2, -50.0, 50.0);
            pen.arc(0.0, 0.0, 6.0, -50.0, 50.0);
        }
        Ico::VoiceLeave => {
            pen.speaker();
            pen.l((2.5, -3.0), (6.8, 3.0));
            pen.l((2.5, 3.0), (6.8, -3.0));
        }
        Ico::Game => {
            pen.rect((-7.5, -4.0), (7.5, 4.5), 4.0, false);
            pen.l((-4.5, 0.3), (-1.5, 0.3));
            pen.l((-3.0, -1.2), (-3.0, 1.8));
            pen.dot(3.2, -0.6, 1.1, col);
            pen.dot(5.0, 1.4, 1.1, col);
        }
        Ico::Music => {
            pen.l((2.5, -6.5), (2.5, 3.5));
            pen.l((2.5, -6.5), (6.5, -4.2));
            pen.dot(-0.2, 3.8, 2.8, col);
        }
        Ico::Stream => {
            pen.dot(0.0, 0.0, 2.0, col);
            pen.arc(0.0, 0.0, 4.6, -40.0, 40.0);
            pen.arc(0.0, 0.0, 4.6, 140.0, 220.0);
            pen.arc(0.0, 0.0, 7.2, -40.0, 40.0);
            pen.arc(0.0, 0.0, 7.2, 140.0, 220.0);
        }
        Ico::Eye => {
            pen.arc(0.0, 5.5, 8.2, 222.0, 318.0);
            pen.arc(0.0, -5.5, 8.2, 42.0, 138.0);
            pen.dot(0.0, 0.0, 2.2, col);
        }
        Ico::Bubble => {
            pen.rect((-7.0, -5.5), (7.0, 3.0), 3.0, false);
            pen.poly(&[(-3.5, 2.6), (-5.0, 6.8), (0.0, 2.6)], true);
        }
        Ico::Medal => {
            pen.l((-3.5, -7.0), (-1.2, -2.0));
            pen.l((3.5, -7.0), (1.2, -2.0));
            pen.dot(0.0, 2.2, 4.5, col);
            pen.dot(0.0, 2.2, 2.0, theme::panel());
        }
        Ico::StatusOn => pen.dot(0.0, 0.0, 5.5, col),
        Ico::StatusIdle => {
            pen.dot(0.0, 0.0, 5.5, col);
            pen.dot(-2.8, -2.8, 3.8, theme::panel());
        }
        Ico::StatusDnd => {
            pen.dot(0.0, 0.0, 5.5, col);
            pen.line((-3.0, 0.0), (3.0, 0.0), 2.2, theme::panel());
        }
        Ico::StatusOff => pen.ring(0.0, 0.0, 4.6, 2.2),
        Ico::FriendAdd | Ico::FriendRemove | Ico::FriendBan | Ico::Follow | Ico::Unfollow => {
            pen.person(-2.6, col);
            match ico {
                Ico::FriendAdd => {
                    pen.line((5.4, -5.6), (5.4, -0.4), 1.9, col);
                    pen.line((2.8, -3.0), (8.0, -3.0), 1.9, col);
                }
                Ico::FriendRemove => pen.line((2.8, -3.0), (8.0, -3.0), 1.9, theme::RED),
                Ico::FriendBan => pen.slash(),
                Ico::Follow => {
                    pen.l((5.0, 1.0), (5.0, -5.5));
                    pen.l((3.0, -3.5), (5.0, -5.7));
                    pen.l((7.0, -3.5), (5.0, -5.7));
                }
                _ => {
                    pen.line((5.0, -5.5), (5.0, 1.0), 1.6, theme::RED);
                    pen.line((3.0, -1.0), (5.0, 1.2), 1.6, theme::RED);
                    pen.line((7.0, -1.0), (5.0, 1.2), 1.6, theme::RED);
                }
            }
        }
        Ico::Request => {
            pen.rect((-7.0, -4.5), (7.0, 4.5), 1.2, false);
            pen.l((-6.5, -4.0), (0.0, 0.8));
            pen.l((6.5, -4.0), (0.0, 0.8));
        }
        Ico::Pencil => {
            pen.line((-4.0, 4.0), (4.5, -4.5), 3.2, col);
            pen.poly(&[(-4.9, 2.6), (-2.6, 4.9), (-6.3, 6.3)], true);
        }
        Ico::Ban => {
            pen.ring(0.0, 0.0, 6.0, 2.0);
            pen.line((-4.2, -4.2), (4.2, 4.2), 2.0, col);
        }
        Ico::Group => {
            let back = col.gamma_multiply(0.55);
            pen.person(-4.5, back);
            pen.person(4.5, back);
            pen.person_shape(0.0, theme::panel(), 1.2);
            pen.person(0.0, col);
        }
        Ico::Shirt => pen.poly(
            &[(-3.0, -6.0), (3.0, -6.0), (7.0, -3.0), (5.0, 0.0), (3.5, -1.0), (3.5, 6.0), (-3.5, 6.0), (-3.5, -1.0), (-5.0, 0.0), (-7.0, -3.0)],
            false,
        ),
        Ico::Studio => {
            pen.poly(&[(0.0, -7.0), (6.0, -3.5), (6.0, 3.5), (0.0, 7.0), (-6.0, 3.5), (-6.0, -3.5)], false);
            pen.l((-6.0, -3.5), (0.0, 0.0));
            pen.l((6.0, -3.5), (0.0, 0.0));
            pen.l((0.0, 0.0), (0.0, 7.0));
        }
        Ico::Trade => {
            pen.l((-6.5, -2.8), (6.0, -2.8));
            pen.l((3.5, -5.3), (6.3, -2.8));
            pen.l((-6.0, 2.8), (6.5, 2.8));
            pen.l((-3.5, 5.3), (-6.3, 2.8));
        }
        Ico::BoxPlus | Ico::BoxMinus => {
            pen.rect((-6.5, -6.5), (6.5, 6.5), 2.0, false);
            pen.l((-3.2, 0.0), (3.2, 0.0));
            if ico == Ico::BoxPlus {
                pen.l((0.0, -3.2), (0.0, 3.2));
            }
        }
        Ico::Image => {
            pen.rect((-7.0, -5.5), (7.0, 5.5), 1.5, false);
            pen.poly(&[(-5.5, 4.0), (-1.5, -1.0), (1.5, 2.0), (3.0, 0.5), (5.5, 4.0)], true);
            pen.dot(3.2, -2.6, 1.3, col);
        }
        Ico::Door => {
            pen.l((-1.0, -6.5), (-6.5, -6.5));
            pen.l((-6.5, -6.5), (-6.5, 6.5));
            pen.l((-6.5, 6.5), (-1.0, 6.5));
            pen.l((-2.5, 0.0), (6.5, 0.0));
            pen.l((3.5, -3.0), (6.7, 0.0));
            pen.l((3.5, 3.0), (6.7, 0.0));
        }
        Ico::Search => {
            pen.ring(-1.5, -1.5, 4.6, 1.8);
            pen.line((1.9, 1.9), (6.3, 6.3), 2.2, col);
        }
        Ico::Hat => {
            pen.poly(&[(-4.0, 2.0), (-3.0, -5.0), (3.0, -5.0), (4.0, 2.0)], true);
            pen.rect((-7.5, 2.0), (7.5, 4.5), 1.2, true);
        }
        Ico::Diamond => {
            pen.poly(&[(-6.5, -2.0), (-3.5, -6.0), (3.5, -6.0), (6.5, -2.0), (0.0, 6.5)], false);
            pen.l((-6.5, -2.0), (6.5, -2.0));
            pen.l((-1.5, -2.0), (0.0, 6.0));
            pen.l((1.5, -2.0), (0.0, 6.0));
        }
        Ico::Face => {
            pen.ring(0.0, 0.0, 6.5, 1.6);
            pen.dot(-2.4, -1.8, 1.1, col);
            pen.dot(2.4, -1.8, 1.1, col);
            pen.arc(0.0, 0.2, 3.4, 20.0, 160.0);
        }
        Ico::Sword => {
            pen.line((-5.5, 5.5), (5.5, -5.5), 2.2, col);
            pen.l((-5.0, 1.0), (-1.0, 5.0));
            pen.line((-6.5, 6.5), (-4.5, 4.5), 2.6, col);
        }
        Ico::Emote => {
            pen.dot(0.0, -5.2, 2.2, col);
            pen.l((0.0, -2.8), (0.0, 2.5));
            pen.l((0.0, -1.5), (-5.0, -5.0));
            pen.l((0.0, -1.5), (5.0, -4.0));
            pen.l((0.0, 2.5), (-3.5, 7.0));
            pen.l((0.0, 2.5), (4.0, 6.5));
        }
        Ico::Star => {
            let pts: Vec<(f32, f32)> = (0..10)
                .map(|i| {
                    let r = if i % 2 == 0 { 7.0 } else { 3.0 };
                    let a = (-90.0 + i as f32 * 36.0_f32).to_radians();
                    (r * a.cos(), r * a.sin() + 0.5)
                })
                .collect();
            // fan fill around the centre (the star isn't convex)
            for i in 0..10 {
                let a = pts[i];
                let b = pts[(i + 1) % 10];
                pen.poly(&[(0.0, 0.5), a, b], true);
            }
        }
        Ico::Tower => {
            // Roof, cabin with a lit window, legs with a brace, ground
            pen.poly(&[(-5.0, -3.6), (5.0, -3.6), (0.0, -7.6)], true);
            pen.rect((-3.8, -3.6), (3.8, 0.6), 1.0, false);
            pen.rect((-2.2, -2.4), (2.2, -0.6), 0.6, true);
            pen.l((-2.8, 0.6), (-4.6, 7.0));
            pen.l((2.8, 0.6), (4.6, 7.0));
            pen.line((-3.2, 2.0), (3.9, 5.6), 1.1, col);
            pen.line((3.2, 2.0), (-3.9, 5.6), 1.1, col);
            pen.l((-6.5, 7.2), (6.5, 7.2));
        }
        Ico::Shield => {
            pen.poly(&[(0.0, -7.0), (6.0, -4.6), (5.4, 1.8), (0.0, 7.0), (-5.4, 1.8), (-6.0, -4.6)], false);
            pen.l((-2.6, -0.2), (-0.6, 2.0));
            pen.l((-0.6, 2.0), (3.0, -2.4));
        }
        Ico::Robux => {
            let hex: Vec<(f32, f32)> = (0..6).map(|i| ((i as f32 * 60.0 + 30.0_f32).to_radians().cos() * 7.0, (i as f32 * 60.0 + 30.0_f32).to_radians().sin() * 7.0)).collect();
            pen.poly(&hex, false);
            pen.rect((-2.4, -2.4), (2.4, 2.4), 0.8, false);
        }
        Ico::Cog => {
            for i in 0..8 {
                let a = (i as f32 * 45.0_f32).to_radians();
                pen.line((a.cos() * 4.2, a.sin() * 4.2), (a.cos() * 7.2, a.sin() * 7.2), 2.8, col);
            }
            pen.dot(0.0, 0.0, 5.0, col);
            pen.dot(0.0, 0.0, 2.2, theme::bg());
        }
        Ico::Link => {
            pen.l((-6.0, -3.0), (-6.0, 6.0));
            pen.l((-6.0, 6.0), (3.0, 6.0));
            pen.l((3.0, 6.0), (3.0, 2.0));
            pen.l((-6.0, -3.0), (-2.0, -3.0));
            pen.l((-1.0, 1.0), (6.0, -6.0));
            pen.l((1.5, -6.2), (6.2, -6.2));
            pen.l((6.2, -6.2), (6.2, -1.5));
        }
        Ico::All => {
            for (x, y) in [(-3.5, -3.5), (3.5, -3.5), (-3.5, 3.5), (3.5, 3.5)] {
                pen.rect((x - 2.6, y - 2.6), (x + 2.6, y + 2.6), 1.0, true);
            }
        }
        Ico::Radar => {
            pen.ring(0.0, 0.0, 6.0, 1.5);
            pen.ring(0.0, 0.0, 3.0, 1.3);
            pen.dot(0.0, 0.0, 1.2, col);
        }
    }
}

/// Icon as a widget, with a tooltip
pub fn icon(ui: &mut Ui, ico: Ico, col: Color32, size: f32, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint(&ui.painter_at(rect.expand(1.0)), rect.center(), size, ico, col);
    if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}

/// Picks the icon (and its colour) for a timeline event
pub fn for_event(e: &Event) -> (Ico, Color32) {
    let cat = theme::cat_color(e.kind.cat());
    let t = e.text.to_lowercase();
    let pick = |pairs: &[(&str, Ico)], fallback: Ico| pairs.iter().find(|(k, _)| t.contains(k)).map(|p| p.1).unwrap_or(fallback);
    match e.kind {
        Kind::Tracking => (Ico::Radar, theme::muted()),
        Kind::FriendAdded | Kind::DcFriendAdded => (Ico::FriendAdd, cat),
        Kind::FriendRemoved | Kind::DcFriendRemoved => (Ico::FriendRemove, theme::RED),
        Kind::FriendBanned => (Ico::FriendBan, theme::RED),
        Kind::Followers | Kind::Followings => (if t.contains("(+") { Ico::Follow } else { Ico::Unfollow }, cat),
        Kind::FollowerAdded | Kind::FollowingAdded => (Ico::Follow, cat),
        Kind::FollowerRemoved | Kind::FollowingRemoved => (Ico::Unfollow, cat),
        Kind::Username | Kind::DisplayName | Kind::Bio | Kind::DcNameChange => (Ico::Pencil, cat),
        Kind::Banned => (Ico::Ban, theme::RED),
        Kind::GroupJoined | Kind::GroupLeft | Kind::GroupRole => (Ico::Group, cat),
        Kind::Avatar => (Ico::Shirt, cat),
        Kind::Badge => (Ico::Medal, cat),
        Kind::Online => (Ico::StatusOn, theme::STATUS_ONLINE),
        Kind::Offline => (Ico::StatusOff, theme::STATUS_OFFLINE),
        Kind::InGame => (Ico::Game, theme::STATUS_GAME),
        Kind::InStudio => (Ico::Studio, theme::STATUS_STUDIO),
        Kind::DcFriendRequest => (Ico::Request, cat),
        Kind::DcServerRemoved | Kind::DcGroupRemoved => (Ico::Door, if t.contains("you left") { theme::muted() } else { theme::RED }),
        Kind::DcAvatar => (Ico::Image, cat),
        Kind::DcStatus => {
            if t.contains("offline") {
                (Ico::StatusOff, theme::STATUS_OFFLINE)
            } else if t.contains("idle") {
                (Ico::StatusIdle, theme::DC_IDLE)
            } else if t.contains("do not disturb") {
                (Ico::StatusDnd, theme::DC_DND)
            } else {
                (Ico::StatusOn, theme::DC_ONLINE)
            }
        }
        Kind::DcActivity => {
            let ico = pick(
                &[("playing", Ico::Game), ("listening", Ico::Music), ("streaming", Ico::Stream), ("watching", Ico::Eye), ("custom status", Ico::Bubble), ("competing", Ico::Medal)],
                Ico::Game,
            );
            (ico, if t.starts_with("stopped") || t.starts_with("cleared") { theme::muted() } else { cat })
        }
        Kind::DcVoice => {
            let ico = pick(
                &[
                    ("undeafened", Ico::Head),
                    ("deafened", Ico::HeadOff),
                    ("unmuted", Ico::Mic),
                    ("muted", Ico::MicOff),
                    ("camera on", Ico::Cam),
                    ("camera off", Ico::CamOff),
                    ("started screen", Ico::Screen),
                    ("stopped screen", Ico::ScreenOff),
                    ("left voice", Ico::VoiceLeave),
                ],
                Ico::VoiceJoin,
            );
            (ico, if ico == Ico::VoiceLeave { theme::muted() } else { theme::DC_ONLINE })
        }
        Kind::TradeNew | Kind::TradeUpdate => (Ico::Trade, cat),
        Kind::LimitedGot => (Ico::BoxPlus, cat),
        Kind::LimitedLost => (Ico::BoxMinus, theme::RED),
        Kind::MeRequest => (Ico::Request, cat),
        Kind::MeLogin => (Ico::Shield, theme::RED),
        Kind::MeSession => (Ico::Shield, theme::muted()),
        Kind::MeTx => (Ico::Robux, if t.contains("you bought") { theme::muted() } else { theme::gold() }),
    }
}

/// Rounded tile with the event's icon, used at the start of timeline rows
pub fn event_tile(ui: &mut Ui, e: &Event) {
    let (ico, col) = for_event(e);
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
    ui.painter().rect_filled(rect, 7, col.gamma_multiply(0.14));
    paint(&ui.painter_at(rect), rect.center(), 17.0, ico, col);
    let _ = Source::Roblox;
}
