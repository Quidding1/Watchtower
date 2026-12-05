// ═══════════════════════════════════════════════════════════════
//  me_tab.rs: the Me tab. Your own account in one place:
//  people (friends, followers, requests, names), Roblox chats,
//  Discord, account security and Robux.
// ═══════════════════════════════════════════════════════════════

use super::*;

#[derive(PartialEq, Clone, Copy)]
pub enum MTab {
    People,
    Messages,
    Discord,
    Security,
    Robux,
}

/// A row of tabs with the sliding green pill
fn chip_row<T: PartialEq + Copy>(ui: &mut Ui, id: &str, cur: &mut T, list: &[(T, &str, Option<icons::Ico>)]) {
    tab_strip(ui, id, cur, list, false, |_, _| {});
}

/// Earned money (mint) and spent money (coral)
const MINT: egui::Color32 = egui::Color32::from_rgb(0x34, 0xD3, 0x99);
const CORAL: egui::Color32 = egui::Color32::from_rgb(0xFB, 0x71, 0x85);

fn note(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).small().color(theme::muted()));
}

fn warn(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).small().color(theme::AMBER));
}

/// Events with day headers, newest first
fn event_list(ui: &mut Ui, list: &[&Event], empty: &str) {
    if list.is_empty() {
        note(ui, empty);
        return;
    }
    let mut last_day = String::new();
    for (ri, e) in list.iter().enumerate() {
        let day = fmt_day(e.shown_time());
        if day != last_day {
            day_header(ui, e.shown_time());
            last_day = day;
        }
        event_row(ui, e, false, ri);
    }
}

/// Lines over time, no zoom or drag (so the page scroll keeps working)
fn line_graph(ui: &mut Ui, salt: &str, lines: Vec<(&str, egui::Color32, Vec<[f64; 2]>)>) {
    use egui_plot::{Legend, Line, Plot, PlotPoints};
    egui_plot::Plot::new(salt)
        .height(170.0)
        .legend(Legend::default())
        .allow_scroll(false)
        .allow_drag(false)
        .allow_zoom(false)
        .allow_boxed_zoom(false)
        .x_axis_formatter(|m, _| short_date(m.value))
        .y_axis_formatter(|m, _| num(m.value.max(0.0) as u64))
        .label_formatter(|name, v| format!("{name}\n{}\n{}", fmt_full(v.x as i64), num(v.y.max(0.0) as u64)))
        .show(ui, |pu| {
            for (name, col, pts) in lines {
                pu.line(Line::new(PlotPoints::from(pts)).name(name).color(col).width(2.0));
            }
        });
    let _ = Plot::new("unused");
}

impl App {
    pub(crate) fn me_tab(&mut self, ui: &mut Ui, s: &mut Shared) -> bool {
        let Some(idx) = s.state.people.iter().position(|p| p.me) else {
            self.which_account(ui, s);
            return false;
        };
        let me = s.state.people[idx].id;
        let has_cookie = s.state.settings.cookie_enc.is_some();
        let mut changed_me = false;

        // ── Header ──
        let tex = self.head(ui.ctx(), &s.state.people[idx]);
        let (col, txt) = status_of(&s.state.people[idx], &s.state);
        let p = s.state.people[idx].clone();
        ui.horizontal(|ui| {
            avatar(ui, tex.as_ref(), &p.label(), 56.0, col);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.heading(RichText::new(p.label()).strong());
                    ui.label(RichText::new("YOU").strong().color(theme::RED));
                });
                ui.label(RichText::new(format!("@{}  ·  {txt}", p.name)).color(theme::muted()));
                if !has_cookie {
                    warn(ui, "No Roblox cookie set: Messages, friend requests, Security and Robux need it (cog → Settings).");
                }
                let mut shown = !s.state.people[idx].hidden;
                if switch(ui, &mut shown, RichText::new("Also show me in People").small()).changed() {
                    s.state.people[idx].hidden = !shown;
                    changed_me = true;
                }
            });
        });
        if let Some((true, m)) = s.verify_msg.clone() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(m).small().color(theme::STATUS_GAME));
                if ui.small_button("OK").clicked() {
                    s.verify_msg = None;
                }
            });
        }
        ui.add_space(6.0);
        chip_row(
            ui,
            "mtab",
            &mut self.mtab,
            &[
                (MTab::People, "People", Some(icons::Ico::FriendAdd)),
                (MTab::Messages, "Messages", Some(icons::Ico::Bubble)),
                (MTab::Discord, "Discord", Some(icons::Ico::Group)),
                (MTab::Security, "Security", Some(icons::Ico::Shield)),
                (MTab::Robux, "Robux", Some(icons::Ico::Robux)),
            ],
        );
        ui.separator();

        if self.mtab == MTab::Messages {
            self.me_messages(ui, s, me);
            return changed_me;
        }
        ScrollArea::vertical().id_salt("me_scroll").auto_shrink(false).show(ui, |ui| match self.mtab {
            MTab::People => self.me_people(ui, s, idx),
            MTab::Discord => self.me_discord(ui, s),
            MTab::Security => self.me_security(ui, s, me),
            MTab::Robux => self.me_robux(ui, s),
            MTab::Messages => {}
        });
        changed_me
    }

    /// No account marked as yours yet: found from the cookie, or proven with words in your bio
    fn which_account(&mut self, ui: &mut Ui, s: &mut Shared) {
        ScrollArea::vertical().id_salt("which_account").auto_shrink(false).show(ui, |ui| {
            ui.label(RichText::new("Which account is yours?").size(20.0).strong());
            note(ui, "The Me tab shows your own account. Pick one of these two ways to tell Watchtower which one it is.");
            ui.add_space(8.0);

            // 1. From the cookie
            card(ui, theme::gold(), false, Margin::same(14), |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Automatic, with your Roblox cookie").strong());
                if s.state.settings.cookie_enc.is_some() {
                    note(ui, "Your cookie is set, so Watchtower is asking Roblox which account it belongs to. This takes a few seconds.");
                    skeleton(ui, egui::vec2(220.0, 12.0), 6.0);
                } else {
                    note(ui, "Add your cookie in Settings → Roblox and your account is found by itself. The cookie also unlocks Messages, friend requests, Security and Robux.");
                    if ui.button("Open Settings → Roblox").clicked() {
                        self.tab = Tab::Settings;
                        self.stab = 2;
                    }
                }
            });
            ui.add_space(8.0);

            // 2. Words in the bio
            card(ui, theme::cat_color(Cat::Me), false, Margin::same(14), |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Or prove it with your bio (no cookie needed)").strong());
                note(ui, "Put a few random words in your Roblox bio, press Check, then delete them again.");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("1.");
                    ui.add(TextEdit::singleline(&mut self.verify_name).hint_text("Your Roblox username").desired_width(200.0));
                    if ui.add_enabled(!self.verify_name.trim().is_empty(), Button::new(if self.verify_words.is_empty() { "Get my words" } else { "New words" })).clicked() {
                        self.verify_words = verify_words();
                        s.verify_msg = None;
                    }
                });
                if !self.verify_words.is_empty() {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("2.");
                        Frame::new().fill(theme::inset()).corner_radius(8).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                            ui.label(RichText::new(&self.verify_words).monospace().size(16.0).strong());
                        });
                        if ui.button("Copy").clicked() {
                            ui.ctx().copy_text(self.verify_words.clone());
                        }
                    });
                    note(ui, "Paste these words anywhere in your bio (roblox.com → your profile → About) and save.");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("3.");
                        if ui.button("Check my bio").clicked() {
                            s.verify_msg = Some((false, "Checking…".into()));
                            worker::verify_bio(self.sh.clone(), self.wake.clone(), self.verify_name.clone(), self.verify_words.clone());
                        }
                    });
                }
                if let Some((ok, m)) = &s.verify_msg {
                    ui.add_space(4.0);
                    ui.label(RichText::new(m).color(if *ok { theme::STATUS_GAME } else { theme::muted() }));
                }
            });
        });
    }

    // ── People: friends, followers, requests, names ──
    fn me_people(&mut self, ui: &mut Ui, s: &mut Shared, idx: usize) {
        let me = s.state.people[idx].id;
        let p = &s.state.people[idx];
        let pending = s.state.me.requests.as_ref().map(|r| r.len() as u64);
        ui.horizontal_wrapped(|ui| {
            stat_tile(ui, "me_fr", p.snap.friends.as_ref().map(|f| f.len() as u64), "", "friends", theme::text(), theme::cat_color(Cat::Friends));
            stat_tile(ui, "me_fo", p.snap.followers, "", "followers", theme::text(), theme::cat_color(Cat::Counts));
            stat_tile(ui, "me_fg", p.snap.followings, "", "following", theme::text(), theme::cat_color(Cat::Counts));
            stat_tile(ui, "me_rq", pending, "", "friend requests", theme::text(), theme::cat_color(Cat::Me));
        });
        ui.add_space(6.0);
        chip_row(ui, "me_view", &mut self.me_view, &[(0u8, "Friend history", None), (1, "Followers", None), (2, "Friend requests", None), (3, "Name history", None)]);
        ui.add_space(4.0);

        match self.me_view {
            0 => {
                switch(ui, &mut self.me_removed_only, "Only removed friends").on_hover_text("Roblox doesn't say who did the unfriending, so this shows every friend you lost");
                let removed_only = self.me_removed_only;
                let list: Vec<&Event> = s
                    .events
                    .iter()
                    .rev()
                    .filter(|e| e.person_id == me && e.source == Source::Roblox)
                    .filter(|e| if removed_only { matches!(e.kind, Kind::FriendRemoved | Kind::FriendBanned) } else { matches!(e.kind, Kind::FriendAdded | Kind::FriendRemoved | Kind::FriendBanned) })
                    .take(500)
                    .collect();
                event_list(ui, &list, "No friend changes yet. They show up here from the next change on.");
            }
            1 => {
                let h = &s.state.me.follow_hist;
                if h.len() >= 2 {
                    line_graph(
                        ui,
                        "me_follow",
                        vec![
                            ("Followers", theme::cat_color(Cat::Counts), h.iter().map(|x| [x.0 as f64, x.1 as f64]).collect()),
                            ("Following", theme::muted(), h.iter().map(|x| [x.0 as f64, x.2 as f64]).collect()),
                        ],
                    );
                } else {
                    note(ui, "The graph fills in as your follower count changes (it starts from now; Roblox doesn't keep past counts).");
                }
                let list: Vec<&Event> = s
                    .events
                    .iter()
                    .rev()
                    .filter(|e| e.person_id == me && e.source == Source::Roblox && matches!(e.kind, Kind::FollowerAdded | Kind::FollowerRemoved | Kind::Followers | Kind::FollowingAdded | Kind::FollowingRemoved | Kind::Followings))
                    .take(500)
                    .collect();
                event_list(ui, &list, "No follower changes yet.");
            }
            2 => {
                if let Some(e) = &s.state.me.requests_err {
                    warn(ui, &format!("Couldn't load friend requests: {e}"));
                }
                match &s.state.me.requests {
                    None => note(ui, if s.state.settings.cookie_enc.is_some() { "Loads on the next check." } else { "Needs your Roblox cookie (Settings)." }),
                    Some(r) if r.is_empty() => note(ui, "No friend requests waiting."),
                    Some(r) => {
                        let mut rows: Vec<(u64, FriendReq)> = r.iter().map(|(k, v)| (*k, v.clone())).collect();
                        rows.sort_by_key(|(_, v)| std::cmp::Reverse(v.sent.unwrap_or(v.first_seen)));
                        ui.label(RichText::new(format!("WAITING  ·  {}", rows.len())).size(11.0).strong().color(theme::muted()));
                        let mut track: Option<u64> = None;
                        for (ri, (id, r)) in rows.into_iter().enumerate() {
                            card_ex(ui, theme::cat_color(Cat::Me), false, ri % 2 == 1, Margin::symmetric(10, 6), |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let who = if r.display.is_empty() || r.display == r.name { format!("@{}", r.name) } else { format!("{} (@{})", r.display, r.name) };
                                    ui.label(RichText::new(who).strong());
                                    draw_pills(ui, &pill_list(&s.state, id));
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if !s.state.people.iter().any(|q| q.id == id) && ui.small_button("Track them").clicked() {
                                            track = Some(id);
                                        }
                                        ext_link(ui, "Profile", &worker::profile(id));
                                        if ui.small_button("Card").clicked() {
                                            self.card_for = Some(id);
                                        }
                                    });
                                });
                                match r.sent {
                                    Some(t) => stamp_line(ui, &[P::T("Sent"), P::At(t)], true),
                                    None => stamp_line(ui, &[P::T("Seen since"), P::At(r.first_seen)], true),
                                }
                            });
                        }
                        if let Some(id) = track {
                            let (sh, wake) = (self.sh.clone(), self.wake.clone());
                            std::thread::spawn(move || worker::add_person(sh, wake, id.to_string()));
                        }
                    }
                }
                ui.add_space(8.0);
                ui.label(RichText::new("HISTORY").size(11.0).strong().color(theme::muted()));
                let list: Vec<&Event> = s.events.iter().rev().filter(|e| e.kind == Kind::MeRequest).take(300).collect();
                event_list(ui, &list, "New, accepted and gone requests show up here.");
            }
            _ => {
                let p = &s.state.people[idx];
                card(ui, theme::cat_color(Cat::Profile), false, Margin::symmetric(12, 8), |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("NOW").size(10.0).strong().color(theme::muted()));
                    ui.label(RichText::new(format!("{}  (@{})", p.display, p.name)).strong());
                    ui.add_space(4.0);
                    ui.label(RichText::new("PAST USERNAMES (from Roblox, no dates)").size(10.0).strong().color(theme::muted()));
                    let past = &s.state.me.past_names;
                    if past.is_empty() {
                        note(ui, "None, or not loaded yet.");
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            for n in past {
                                text_pill(ui, &format!("@{n}"), theme::muted());
                            }
                        });
                    }
                });
                ui.add_space(6.0);
                let list: Vec<&Event> = s.events.iter().rev().filter(|e| e.person_id == me && matches!(e.kind, Kind::Username | Kind::DisplayName)).take(200).collect();
                event_list(ui, &list, "Name changes from now on show up here with their date.");
            }
        }
    }

    // ── Messages: your Roblox chats, archived on this PC ──
    fn me_messages(&mut self, ui: &mut Ui, s: &mut Shared, me: u64) {
        if let Some(e) = &s.state.me.chats_err {
            warn(ui, &format!("Couldn't load chats: {e}"));
        }
        if s.chats.is_empty() {
            note(ui, if s.state.settings.cookie_enc.is_some() { "Your chats load on the next check (every 2 min). Only chats from the Roblox app and website: in-game chat can't be read." } else { "Needs your Roblox cookie (Settings)." });
            return;
        }
        let q = self.me_chat_search.to_lowercase();
        let mut convs: Vec<&ChatConv> = s
            .chats
            .values()
            .filter(|c| q.is_empty() || c.title(me).to_lowercase().contains(&q) || c.messages.iter().any(|m| m.text.to_lowercase().contains(&q)))
            .collect();
        convs.sort_by_key(|c| std::cmp::Reverse(c.messages.last().and_then(|m| m.at).or(c.updated).unwrap_or(0)));
        let total: usize = s.chats.values().map(|c| c.messages.len()).sum();

        egui::SidePanel::left("me_chat_list").resizable(true).default_width(260.0).min_width(170.0).max_width(400.0).frame(Frame::new().inner_margin(Margin { right: 10, ..Default::default() })).show_inside(ui, |ui| {
            ui.horizontal(|ui| {
                icons::icon(ui, icons::Ico::Search, theme::muted(), 14.0, "");
                ui.add(TextEdit::singleline(&mut self.me_chat_search).hint_text("Search names and messages").desired_width(f32::INFINITY));
            });
            note(ui, &format!("{} chats · {} messages saved on this PC", s.chats.len(), num(total as u64)));
            ui.add_space(4.0);
            ScrollArea::vertical().id_salt("me_chat_list_scroll").auto_shrink(false).show(ui, |ui| {
                for (ri, c) in convs.iter().enumerate() {
                    let on = self.me_chat.as_deref() == Some(c.id.as_str());
                    let last = c.messages.last();
                    let r = card_ex(ui, theme::wash(), on, ri % 2 == 1, Margin::symmetric(8, 6), |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(RichText::new(c.title(me)).strong()).truncate().selectable(false));
                        let preview = last.map(|m| m.text.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| c.preview.clone());
                        ui.add(egui::Label::new(RichText::new(preview).small().color(theme::muted())).truncate().selectable(false));
                        if let Some(t) = last.and_then(|m| m.at).or(c.updated) {
                            ui.label(RichText::new(ago(t)).small().color(theme::rel())).on_hover_text(fmt_full(t));
                        }
                    });
                    if r.response.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.me_chat = Some(c.id.clone());
                    }
                }
            });
        });

        let Some(cid) = self.me_chat.clone() else {
            note(ui, "Pick a chat on the left.");
            return;
        };
        let Some(c) = s.chats.get(&cid) else {
            note(ui, "Pick a chat on the left.");
            return;
        };
        ui.label(RichText::new(c.title(me)).size(16.0).strong());
        match &c.back_cursor {
            Some(b) if b.is_empty() => note(ui, &format!("{} messages · full history saved", c.messages.len())),
            _ => note(ui, &format!("{} messages so far · older ones keep loading a few pages per check", c.messages.len())),
        }
        ui.separator();
        ScrollArea::vertical().id_salt(("me_chat", cid.clone())).auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
            let mut last_day = String::new();
            let width = ui.available_width();
            for m in &c.messages {
                if !q.is_empty() && !m.text.to_lowercase().contains(&q) {
                    continue;
                }
                if let Some(t) = m.at {
                    let day = fmt_day(t);
                    if day != last_day {
                        day_header(ui, t);
                        last_day = day;
                    }
                }
                let mine = m.sender == me;
                let sender = match c.users.get(&m.sender) {
                    Some((n, d)) if !d.is_empty() => format!("{d} (@{n})"),
                    Some((n, _)) => format!("@{n}"),
                    None => s.state.who(m.sender),
                };
                let layout = if mine { Layout::top_down(Align::Max) } else { Layout::top_down(Align::Min) };
                ui.with_layout(layout, |ui| {
                    card(ui, if mine { theme::wash() } else { theme::LINK }, mine, Margin::symmetric(10, 6), |ui| {
                        ui.set_max_width(width * 0.7);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(if mine { "You".to_string() } else { sender }).small().strong().color(if mine { theme::LINK } else { theme::text() }));
                            if let Some(t) = m.at {
                                ui.label(RichText::new(fmt_time(t)).small().monospace().color(theme::time())).on_hover_text(fmt_full(t));
                            }
                        });
                        if m.text.is_empty() {
                            ui.label(RichText::new(if m.deleted { "(deleted)" } else { "(no text)" }).italics().color(theme::muted()));
                        } else {
                            ui.label(&m.text);
                            if m.deleted {
                                ui.label(RichText::new("Deleted on Roblox, kept here").small().color(theme::RED));
                            }
                        }
                    });
                });
                ui.add_space(2.0);
            }
        });
    }

    // ── Discord: who removed you, servers and groups you lost ──
    fn me_discord(&mut self, ui: &mut Ui, s: &mut Shared) {
        let dc: Vec<&Event> = s.events.iter().filter(|e| e.source == Source::Discord && e.kind.cat() == Cat::Discord).collect();
        let removed_you = dc.iter().filter(|e| e.kind == Kind::DcFriendRemoved && e.text.starts_with("Removed you")).count();
        let kicked = dc.iter().filter(|e| matches!(e.kind, Kind::DcServerRemoved | Kind::DcGroupRemoved) && e.text.starts_with("Removed")).count();
        let added = dc.iter().filter(|e| e.kind == Kind::DcFriendAdded).count();
        ui.horizontal_wrapped(|ui| {
            stat_tile(ui, "dc_rm", Some(removed_you as u64), "", "removed you", CORAL, CORAL);
            stat_tile(ui, "dc_add", Some(added as u64), "", "new friends", theme::text(), MINT);
            stat_tile(ui, "dc_kick", Some(kicked as u64), "", "kicked from servers / groups", theme::text(), theme::cat_color(Cat::Discord));
        });
        if s.bridge_last.is_none() {
            warn(ui, "The Vencord plugin hasn't connected since the app started, so new Discord changes aren't coming in right now.");
        }
        ui.add_space(6.0);
        chip_row(ui, "me_dc", &mut self.me_dc_filter, &[(0u8, "All", None), (1, "Removed you", None), (2, "Friends", None), (3, "Servers & groups", None), (4, "Requests", None)]);
        ui.add_space(4.0);
        let f = self.me_dc_filter;
        let list: Vec<&Event> = dc
            .into_iter()
            .rev()
            .filter(|e| match f {
                1 => e.kind == Kind::DcFriendRemoved && e.text.starts_with("Removed you"),
                2 => matches!(e.kind, Kind::DcFriendAdded | Kind::DcFriendRemoved),
                3 => matches!(e.kind, Kind::DcServerRemoved | Kind::DcGroupRemoved),
                4 => e.kind == Kind::DcFriendRequest,
                _ => true,
            })
            .take(500)
            .collect();
        // Show who it was: Discord events carry the person in e.person
        if list.is_empty() {
            note(ui, "Nothing here yet.");
        }
        let mut last_day = String::new();
        for (ri, e) in list.iter().enumerate() {
            let day = fmt_day(e.shown_time());
            if day != last_day {
                day_header(ui, e.shown_time());
                last_day = day;
            }
            event_row(ui, e, true, ri);
        }
    }

    // ── Security: logged-in devices and login history ──
    fn me_security(&mut self, ui: &mut Ui, s: &mut Shared, me: u64) {
        let _ = me;
        if s.state.settings.cookie_enc.is_none() {
            note(ui, "Needs your Roblox cookie (Settings).");
            return;
        }
        if let Some(e) = &s.state.me.sessions_err {
            warn(ui, &format!("Roblox didn't give the device list: {e}. The endpoint isn't public, so it may have changed."));
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("LOGGED-IN DEVICES").size(11.0).strong().color(theme::muted()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ext_link(ui, "Log out other devices on Roblox", "https://www.roblox.com/my/account#!/security");
            });
        });
        match &s.state.me.sessions {
            None => note(ui, "Loads on the next check."),
            Some(m) if m.is_empty() => note(ui, "Roblox returned no devices."),
            Some(m) => {
                let mut rows: Vec<&SessionInfo> = m.values().collect();
                rows.sort_by_key(|x| (std::cmp::Reverse(x.current), std::cmp::Reverse(x.last.unwrap_or(0))));
                let tracking_start = rows.iter().map(|x| x.first_seen).min().unwrap_or(0);
                for (ri, x) in rows.into_iter().enumerate() {
                    let fresh = x.first_seen > tracking_start && now() - x.first_seen < 86_400;
                    card_ex(ui, if fresh { theme::RED } else { theme::wash() }, fresh, ri % 2 == 1, Margin::symmetric(10, 7), |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            icons::icon(ui, icons::Ico::Shield, if fresh { theme::RED } else { theme::muted() }, 18.0, "");
                            ui.vertical(|ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(if x.device.is_empty() { "Unknown device" } else { &x.device }).strong());
                                    if x.current {
                                        text_pill(ui, "This app", theme::STATUS_GAME);
                                    }
                                    if fresh {
                                        text_pill(ui, "NEW", theme::RED);
                                    }
                                });
                                let mut bits = Vec::new();
                                if !x.location.is_empty() {
                                    bits.push(x.location.clone());
                                }
                                if !x.ip.is_empty() {
                                    bits.push(format!("IP {}", x.ip));
                                }
                                if !bits.is_empty() {
                                    ui.label(RichText::new(bits.join("  ·  ")).small().color(theme::muted()));
                                }
                                match x.last {
                                    Some(t) => stamp_line(ui, &[P::T("Last active"), P::At(t), P::T("·  first seen by Watchtower"), P::At(x.first_seen)], true),
                                    None => stamp_line(ui, &[P::T("First seen by Watchtower"), P::At(x.first_seen)], true),
                                }
                            });
                        });
                    });
                }
            }
        }
        ui.add_space(8.0);
        ui.label(RichText::new("LOGIN HISTORY").size(11.0).strong().color(theme::muted()));
        let list: Vec<&Event> = s.events.iter().rev().filter(|e| matches!(e.kind, Kind::MeLogin | Kind::MeSession)).take(300).collect();
        event_list(ui, &list, "New logins and logouts show up here from now on. Any login that isn't you gets a notification.");
    }

    // ── Robux: balance, graph, sales and purchases ──
    fn me_robux(&mut self, ui: &mut Ui, s: &mut Shared) {
        if s.state.settings.cookie_enc.is_none() {
            note(ui, "Needs your Roblox cookie (Settings).");
            return;
        }
        let m = &s.state.me;
        if let Some(e) = &m.robux_err {
            warn(ui, &format!("Couldn't load your balance: {e}"));
        }
        if let Some(e) = &m.tx_err {
            warn(ui, &format!("Couldn't load some transactions: {e}"));
        }
        let month_ago = now() - 30 * 86_400;
        let (mut sold, mut bought) = (0i64, 0i64);
        for t in m.tx.values().filter(|t| t.created.unwrap_or(0) >= month_ago) {
            if t.kind == "Sale" {
                sold += t.amount;
            } else {
                bought += t.amount;
            }
        }
        ui.horizontal_wrapped(|ui| {
            stat_tile(ui, "rb_bal", m.robux, "R$ ", "balance", theme::gold(), theme::gold());
            stat_tile(ui, "rb_in", Some(sold as u64), "+R$ ", "earned, last 30 days", MINT, MINT);
            stat_tile(ui, "rb_out", Some(bought as u64), "−R$ ", "spent, last 30 days", CORAL, CORAL);
        });
        if m.robux_hist.len() >= 2 {
            line_graph(ui, "me_robux", vec![("Robux", theme::gold(), m.robux_hist.iter().map(|x| [x.0 as f64, x.1 as f64]).collect())]);
        } else {
            note(ui, "The balance graph fills in from now on (a point each time it changes).");
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            chip_row(ui, "me_tx", &mut self.me_tx_filter, &[(0u8, "All", None), (1, "Sales", None), (2, "Purchases", None)]);
            icons::icon(ui, icons::Ico::Search, theme::muted(), 14.0, "");
            ui.add(TextEdit::singleline(&mut self.me_tx_search).hint_text("Item or name").desired_width(180.0));
        });
        let q = self.me_tx_search.to_lowercase();
        let f = self.me_tx_filter;
        let mut rows: Vec<&Tx> = m
            .tx
            .values()
            .filter(|t| match f {
                1 => t.kind == "Sale",
                2 => t.kind != "Sale",
                _ => true,
            })
            .filter(|t| q.is_empty() || t.item_name.to_lowercase().contains(&q) || t.agent_name.to_lowercase().contains(&q))
            .collect();
        rows.sort_by_key(|t| std::cmp::Reverse(t.created.unwrap_or(0)));
        if rows.is_empty() {
            note(ui, if m.tx_checked.is_some() { "No transactions here." } else { "Loads on the next check." });
        }
        let mut last_day = String::new();
        for (ri, t) in rows.into_iter().take(400).enumerate() {
            if let Some(c) = t.created {
                let day = fmt_day(c);
                if day != last_day {
                    day_header(ui, c);
                    last_day = day;
                }
            }
            let sale = t.kind == "Sale";
            card_ex(ui, if sale { MINT } else { CORAL }, false, ri % 2 == 1, Margin::symmetric(10, 6), |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), Sense::hover());
                    let c = if sale { theme::gold() } else { theme::muted() };
                    ui.painter().rect_filled(rect, 7, c.gamma_multiply(0.14));
                    icons::paint(&ui.painter_at(rect), rect.center(), 17.0, icons::Ico::Robux, c);
                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            let item = if t.item_name.is_empty() { "Unknown item" } else { t.item_name.as_str() };
                            if t.item_id > 0 && t.item_type.eq_ignore_ascii_case("asset") {
                                ext_link(ui, item, &format!("https://www.roblox.com/catalog/{}", t.item_id));
                            } else {
                                ui.label(RichText::new(item).strong());
                            }
                            if t.pending {
                                text_pill(ui, "Pending", theme::AMBER);
                            }
                        });
                        let who = if t.agent_name.is_empty() { String::new() } else if sale { format!("Bought by {}", t.agent_name) } else { format!("From {}", t.agent_name) };
                        if let Some(c) = t.created {
                            if who.is_empty() {
                                stamp_line(ui, &[P::At(c)], true);
                            } else {
                                stamp_line(ui, &[P::T(&who), P::T("·"), P::At(c)], true);
                            }
                        } else if !who.is_empty() {
                            note(ui, &who);
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (txt, col) = if sale { (format!("+R$ {}", num(t.amount as u64)), MINT) } else { (format!("−R$ {}", num(t.amount as u64)), CORAL) };
                        ui.label(RichText::new(txt).strong().color(col));
                    });
                });
            });
        }
    }
}

/// Four random words and a number for the bio check, like "amber falcon river 4821"
fn verify_words() -> String {
    const WORDS: [&str; 48] = [
        "amber", "falcon", "river", "copper", "maple", "orbit", "velvet", "harbor", "cobalt", "meadow", "lantern", "glacier", "pebble", "thunder", "willow", "ember",
        "canyon", "violet", "anchor", "breeze", "comet", "dune", "fern", "granite", "hollow", "island", "jasper", "kettle", "lagoon", "marble", "nectar", "onyx",
        "prairie", "quartz", "raven", "saffron", "timber", "umber", "valley", "walnut", "zephyr", "cedar", "delta", "echo", "frost", "grove", "haze", "ivory",
    ];
    let mut x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7) | 1;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let mut parts: Vec<String> = (0..4).map(|_| WORDS[(next() % WORDS.len() as u64) as usize].to_string()).collect();
    parts.push(format!("{}", 1000 + next() % 9000));
    parts.join(" ")
}
