// ═══════════════════════════════════════════════════════════════
//  worker.rs: background checker. Fetches, compares with the last
//  snapshot, writes events, sends notifications.
// ═══════════════════════════════════════════════════════════════

use crate::model::*;
use crate::roblox::{Api, ApiErr, UserInfo};
use crate::sys;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub type SharedRef = Arc<Mutex<Shared>>;

/// Above this many followers/following, only the count is tracked (paging would take too long)
const FOLLOW_CAP: u64 = 3000;
/// Official Group of Roblox: staff are members, confirmed by the Administrator badge
const ROBLOX_GROUP: u64 = 1200769;

// ── Wake-up signal ("Check now", new person) ───────────────────

#[derive(Default)]
pub struct Wake {
    flag: Mutex<bool>,
    cv: Condvar,
}
impl Wake {
    pub fn poke(&self) {
        *self.flag.lock().unwrap() = true;
        self.cv.notify_all();
    }
    fn sleep(&self, secs: u64) {
        let deadline = Instant::now() + Duration::from_secs(secs);
        let mut f = self.flag.lock().unwrap();
        while !*f {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            f = self.cv.wait_timeout(f, deadline - now).unwrap().0;
        }
        *f = false;
    }
}

// ── Main loop ──────────────────────────────────────────────────

pub fn spawn(sh: SharedRef, wake: Arc<Wake>) {
    std::thread::spawn(move || loop {
        let (ids, interval, cookie) = {
            let mut s = sh.lock().unwrap();
            s.checking = true;
            s.status.clear();
            (s.state.people.iter().map(|p| p.id).collect::<Vec<_>>(), s.state.settings.interval_secs.clamp(30, 3600), s.state.settings.cookie_enc.clone())
        };
        let api = Api::new(cookie.and_then(|c| sys::unprotect_hex(&c)));

        // No "this is me" yet but a cookie: the cookie says which account is yours
        if api.has_cookie() && !sh.lock().unwrap().state.people.iter().any(|p| p.me) {
            if let Ok((id, name, display)) = api.authenticated() {
                mark_me(&sh, id, name, display, "found from your Roblox cookie");
            }
        }

        let mut limited = false;
        refresh_rolimons(&api, &sh);
        for id in &ids {
            if let Err(ApiErr::Limited) = check_person(&api, &sh, *id) {
                limited = true;
                break;
            }
        }
        if !limited {
            if let Err(ApiErr::Limited) = check_presence(&api, &sh) {
                limited = true;
            }
        }
        if !limited {
            if let Err(ApiErr::Limited) = refresh_heads(&api, &sh) {
                limited = true;
            }
        }
        if !limited && api.has_cookie() {
            if let Err(ApiErr::Limited) = check_trades(&api, &sh) {
                limited = true;
            }
        }
        if !limited {
            if let Err(ApiErr::Limited) = check_me(&api, &sh) {
                limited = true;
            }
        }
        if !limited {
            if let Err(ApiErr::Limited) = refresh_item_icons(&api, &sh) {
                limited = true;
            }
        }

        let wait = if limited { (interval * 3).min(900) } else { interval };
        {
            let mut s = sh.lock().unwrap();
            let t = now();
            s.checking = false;
            s.last_cycle = Some(t);
            s.next_cycle = Some(t + wait as i64);
            if limited {
                s.status = "Roblox asked to slow down, next check waits longer".into();
            }
            save_state(&s.state);
            s.repaint();
        }
        wake.sleep(wait);
    });
}

// ── Adding a person ────────────────────────────────────────────

pub fn add_person(sh: SharedRef, wake: Arc<Wake>, input: String) {
    let api = Api::new(None);
    let text = input.trim().trim_start_matches('@').to_string();
    let id_from_link = text.split("/users/").nth(1).map(|r| r.chars().take_while(|c| c.is_ascii_digit()).collect::<String>()).filter(|d| !d.is_empty());
    let found = if let Some(d) = id_from_link.or_else(|| (text.chars().all(|c| c.is_ascii_digit()) && !text.is_empty()).then(|| text.clone())) {
        let id: u64 = d.parse().unwrap_or(0);
        api.user(id).map(|u| Some((id, u.name, u.display)))
    } else {
        api.lookup(&text)
    };

    let mut s = sh.lock().unwrap();
    match found {
        Ok(Some((id, name, display))) => {
            if let Some(p) = s.state.people.iter_mut().find(|p| p.id == id) {
                if p.hidden {
                    // Your own account, so far only used by the Me tab: now listed in People too
                    p.hidden = false;
                    s.add_msg = Some(format!("Added @{name}"));
                    save_state(&s.state);
                } else {
                    s.add_msg = Some(format!("@{name} is already tracked"));
                }
                return;
            }
            let p = Person::new(id, name.clone(), display.clone());
            let label = p.label();
            s.state.people.push(p);
            s.state.names.insert(id, (name.clone(), display));
            s.push_event(Event {
                id: 0,
                at: now(),
                after: None,
                exact: None,
                source: Source::Roblox,
                person_id: id,
                person: label,
                kind: Kind::Tracking,
                text: "Started tracking. First check saves the current state, changes show up after that.".into(),
                link: Some(profile(id)),
            });
            s.add_msg = Some(format!("Added @{name}"));
            save_state(&s.state);
            drop(s);
            wake.poke();
        }
        Ok(None) => s.add_msg = Some(format!("No Roblox user called \"{text}\"")),
        Err(e) => s.add_msg = Some(format!("Lookup failed: {e}")),
    }
}

/// Marks an account as yours ("This is me"), tracking it first if needed
pub fn mark_me(sh: &SharedRef, id: u64, name: String, display: String, how: &str) {
    let mut s = sh.lock().unwrap();
    if !s.state.people.iter().any(|p| p.id == id) {
        // Not added to People: checked quietly for the Me tab only
        let mut p = Person::new(id, name.clone(), display.clone());
        p.hidden = true;
        s.state.people.push(p);
    }
    for p in s.state.people.iter_mut() {
        p.me = p.id == id;
    }
    s.state.names.insert(id, (name.clone(), display));
    s.push_event(Event {
        id: 0,
        at: now(),
        after: None,
        exact: None,
        source: Source::Roblox,
        person_id: id,
        person: "You".into(),
        kind: Kind::Tracking,
        text: format!("@{name} is now marked as you ({how})"),
        link: Some(profile(id)),
    });
    save_state(&s.state);
    s.repaint();
}

/// "Which account is yours" without a cookie: the words must be in that account's bio
pub fn verify_bio(sh: SharedRef, wake: Arc<Wake>, username: String, words: String) {
    std::thread::spawn(move || {
        let api = Api::new(None);
        let result = match api.lookup(username.trim().trim_start_matches('@')) {
            Ok(Some((id, name, display))) => match api.user(id) {
                Ok(u) => {
                    let norm = |x: &str| x.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
                    if norm(&u.bio).contains(&norm(&words)) {
                        mark_me(&sh, id, name.clone(), display, "verified with your bio");
                        wake.poke();
                        (true, format!("Verified: @{name} is you. You can remove the words from your bio now."))
                    } else {
                        (false, format!("The words aren't in @{name}'s bio yet. Roblox can take a minute to show a new bio, so try again shortly."))
                    }
                }
                Err(e) => (false, format!("Couldn't read the bio: {e}")),
            },
            Ok(None) => (false, "No Roblox account with that username.".into()),
            Err(e) => (false, format!("Couldn't look it up: {e}")),
        };
        let mut s = sh.lock().unwrap();
        s.verify_msg = Some(result);
        s.repaint();
    });
}

pub fn profile(id: u64) -> String {
    format!("https://www.roblox.com/users/{id}/profile")
}

// ── One person ─────────────────────────────────────────────────

#[derive(Default)]
struct Fetched {
    user: Option<UserInfo>,
    friends: Option<BTreeSet<u64>>,
    followers: Option<u64>,
    followings: Option<u64>,
    follower_list: Option<BTreeSet<u64>>,
    following_list: Option<BTreeSet<u64>>,
    groups: Option<BTreeMap<u64, GroupSnap>>,
    avatar: Option<BTreeSet<u64>>,
    badges: Option<Vec<(u64, String)>>,
    badge_dates: HashMap<u64, i64>,
    newly_banned: Vec<u64>,
    ban_checked: bool,
    admin_checked: bool,
    limiteds: Option<Vec<TradeItem>>,
    traded: BTreeSet<u64>,
}

struct NewEv {
    kind: Kind,
    text: String,
    exact: Option<i64>,
    link: Option<String>,
}

/// Turns an API result into Option, collects soft errors, stops on rate limits
fn take<T>(r: Result<T, ApiErr>, errs: &mut Vec<String>, what: &str) -> Result<Option<T>, ApiErr> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(ApiErr::Limited) => Err(ApiErr::Limited),
        Err(e) => {
            errs.push(format!("{what}: {e}"));
            Ok(None)
        }
    }
}

fn check_person(api: &Api, sh: &SharedRef, id: u64) -> Result<(), ApiErr> {
    let person = {
        let s = sh.lock().unwrap();
        match s.state.people.iter().find(|p| p.id == id) {
            Some(p) => p.clone(),
            None => return Ok(()),
        }
    };
    let w = person.watch.clone();
    let mut errs = Vec::new();
    let mut f = Fetched { user: take(api.user(id), &mut errs, "profile")?, ..Default::default() };
    if let Some(u) = &f.user {
        sh.lock().unwrap().state.flags.entry(id).or_default().banned = u.banned;
    }

    if w.friends {
        f.friends = take(api.friend_ids(id), &mut errs, "friends")?;
        // Safety net: an empty answer for someone who had friends is almost always a glitch
        if let (Some(new), Some(old)) = (&f.friends, &person.snap.friends) {
            if new.is_empty() && old.len() > 3 {
                errs.push("friends: list came back empty, skipped this time".into());
                f.friends = None;
            }
        }
        // Friends Roblox hides from the normal list (banned, deleted, inactive)
        match api.inactive_friends(id) {
            Ok(list) => {
                if let Some(set) = f.friends.as_mut() {
                    let mut s = sh.lock().unwrap();
                    for (uid, n, d, banned, deleted, verified) in list {
                        set.insert(uid);
                        if !n.is_empty() {
                            s.state.names.insert(uid, (n, d));
                        }
                        let fl = s.state.flags.entry(uid).or_default();
                        fl.inactive = true;
                        fl.banned = banned;
                        fl.deleted = deleted;
                        fl.verified = verified;
                    }
                }
            }
            Err(ApiErr::Limited) => return Err(ApiErr::Limited),
            Err(_) => {} // some accounts need the cookie for this; skip quietly
        }
    }
    if w.counts {
        f.followers = take(api.followers(id), &mut errs, "followers")?;
        f.followings = take(api.followings(id), &mut errs, "following")?;
        // Full lists only when small enough to page through quickly
        if f.followers.is_some_and(|c| c <= FOLLOW_CAP) {
            f.follower_list = take(api.follow_ids(id, "followers"), &mut errs, "follower list")?;
        }
        if f.followings.is_some_and(|c| c <= FOLLOW_CAP) {
            f.following_list = take(api.follow_ids(id, "followings"), &mut errs, "following list")?;
        }
        for (new, old, what) in [(&mut f.follower_list, &person.snap.follower_list, "follower list"), (&mut f.following_list, &person.snap.following_list, "following list")] {
            if let (Some(n), Some(o)) = (new.as_ref(), old) {
                if n.is_empty() && o.len() > 3 {
                    errs.push(format!("{what}: came back empty, skipped this time"));
                    *new = None;
                }
            }
        }
    }

    // ── Names for anyone in the friend / follow lists ──────────
    let mut want: BTreeSet<u64> = BTreeSet::new();
    for set in [&f.friends, &f.follower_list, &f.following_list].into_iter().flatten() {
        want.extend(set.iter().copied());
    }
    for map in [&person.snap.friends, &person.snap.follower_list, &person.snap.following_list].into_iter().flatten() {
        want.extend(map.keys().copied());
    }
    let unknown: Vec<u64> = {
        let s = sh.lock().unwrap();
        want.into_iter().filter(|i| !s.state.names.contains_key(i)).collect()
    };
    if !unknown.is_empty() {
        if let Some(found) = take(api.users_batch(&unknown), &mut errs, "names")? {
            let mut s = sh.lock().unwrap();
            let got: BTreeSet<u64> = found.iter().map(|u| u.0).collect();
            for (i, n, d, verified) in found {
                s.state.names.insert(i, (n, d));
                s.state.flags.entry(i).or_default().verified = verified;
            }
            // Asked for but not returned = deleted account
            for i in unknown.iter().filter(|i| !got.contains(i)) {
                s.state.flags.entry(*i).or_default().deleted = true;
            }
        }
    }

    // ── Ban check for friends (every 10 min) ───────────────────
    let t0 = now();
    if w.friends && person.snap.ban_checked.is_none_or(|c| t0 - c >= 600) {
        if let Some(set) = f.friends.as_ref() {
            let ids: Vec<u64> = set.iter().copied().collect();
            if let Some(ok) = take(api.not_banned(&ids), &mut errs, "ban check")? {
                let first = person.snap.ban_checked.is_none();
                let mut s = sh.lock().unwrap();
                for uid in ids {
                    if !s.state.names.contains_key(&uid) {
                        continue; // deleted, no name to check against
                    }
                    let banned = !ok.contains(&uid);
                    let fl = s.state.flags.entry(uid).or_default();
                    if banned && !fl.banned && !first {
                        f.newly_banned.push(uid);
                    }
                    fl.banned = banned;
                }
                f.ban_checked = true;
            }
        }
    }

    // ── Roblox staff check (every hour) ────────────────────────
    if person.snap.admin_checked.is_none_or(|c| t0 - c >= 3600) {
        let mut cands = vec![id];
        if w.friends {
            if let Some(list) = take(api.friends_in_group(id, ROBLOX_GROUP), &mut errs, "staff check")? {
                cands.extend(list.into_iter().take(15));
            }
        }
        let mut results = Vec::new();
        for c in cands {
            if let Some(a) = take(api.is_admin(c), &mut errs, "staff check")? {
                results.push((c, a));
            }
        }
        let mut s = sh.lock().unwrap();
        for (c, a) in results {
            s.state.flags.entry(c).or_default().admin = a;
        }
        f.admin_checked = true;
    }
    if w.groups {
        f.groups = take(api.groups(id), &mut errs, "groups")?;
    }
    if w.avatar {
        f.avatar = take(api.wearing(id), &mut errs, "avatar")?;
        let unknown: Vec<u64> = {
            let s = sh.lock().unwrap();
            f.avatar.iter().flatten().copied().filter(|a| !s.state.assets.contains_key(a)).take(30).collect()
        };
        for a in unknown {
            if let Some(n) = take(api.asset_name(a), &mut errs, "item names")? {
                sh.lock().unwrap().state.assets.insert(a, n);
            }
        }
    }
    if w.limiteds {
        match api.collectibles(id) {
            Ok(l) => f.limiteds = Some(l),
            Err(ApiErr::Limited) => return Err(ApiErr::Limited),
            Err(ApiErr::Status(403)) | Err(ApiErr::Status(401)) => {} // private inventory
            Err(e) => errs.push(format!("limiteds: {e}")),
        }
    }
    if w.badges {
        f.badges = take(api.recent_badges(id), &mut errs, "badges")?;
        if let (Some(list), Some(known)) = (&f.badges, &person.snap.badges) {
            let new: Vec<u64> = list.iter().map(|b| b.0).filter(|b| !known.contains(b)).collect();
            if let Some(d) = take(api.badge_dates(id, &new), &mut errs, "badge dates")? {
                f.badge_dates = d;
            }
        }
    }

    // Compare and record
    let t = now();
    let mut s = sh.lock().unwrap();
    // Items you gave away in completed trades (to tell a trade from a removal)
    f.traded = if person.me {
        s.state.trades.values().filter(|t| t.boxed == "Completed").filter_map(|t| t.give.as_ref()).flat_map(|o| o.items.iter().map(|i| i.uaid)).collect()
    } else {
        BTreeSet::new()
    };
    let (evs, label, notify, after) = {
        let st = &mut s.state;
        let names = &st.names;
        let assets = &st.assets;
        let Some(p) = st.people.iter_mut().find(|p| p.id == id) else { return Ok(()) };
        let after = p.last_check;
        let evs = apply(p, &f, names, assets, t);
        p.last_check = Some(t);
        p.last_error = if errs.is_empty() { None } else { Some(errs.join(" · ")) };
        (evs, p.label(), p.notify, after)
    };
    let mut made = Vec::new();
    for e in evs {
        made.push(s.push_event(Event { id: 0, at: t, after, exact: e.exact, source: Source::Roblox, person_id: id, person: label.clone(), kind: e.kind, text: e.text, link: e.link }));
    }
    record_value(&mut s, id, t);
    let look_changed = made.iter().any(|e| e.kind == Kind::Avatar) || (w.avatar && f.avatar.is_some() && !s.state.avatar_hist.contains_key(&id));
    let settings = s.state.settings.clone();
    drop(s);
    send_toasts(&settings, notify, &label, &made);
    if look_changed {
        save_avatar_snapshot(api, sh, id, t);
    }
    Ok(())
}

/// Keeps a picture of their avatar for the Avatar tab's history
fn save_avatar_snapshot(api: &Api, sh: &SharedRef, id: u64, t: i64) {
    std::thread::sleep(Duration::from_secs(2)); // give Roblox a moment to redraw
    if let Ok(Some(url)) = api.avatar_render(id) {
        if let Ok(b) = api.download(&url) {
            if std::fs::write(avatar_hist_path(id, t), &b).is_ok() {
                let mut s = sh.lock().unwrap();
                s.state.avatar_hist.entry(id).or_default().push(t);
                let _ = std::fs::write(avatar_path(id), &b);
                *s.avatar_ver.entry(id).or_default() += 1;
                s.repaint();
            }
        }
    }
}

// ── Values over time ───────────────────────────────────────────

/// Adds a graph point when the worth changed, or every 30 min
fn record_value(s: &mut Shared, id: u64, t: i64) {
    let Some(items) = s.state.people.iter().find(|p| p.id == id).and_then(|p| p.snap.limiteds.clone()) else { return };
    let (rap, value, count) = inv_totals(&items, &s.roli);
    let hist = s.state.value_hist.entry(id).or_default();
    let changed = hist.last().is_none_or(|l| l.rap != rap || l.value != value || l.count != count as u32);
    let old = hist.last().is_none_or(|l| t - l.t >= 1800);
    if changed || old {
        hist.push(ValPoint { t, rap, value, count: count as u32 });
        if hist.len() > 20_000 {
            hist.drain(..hist.len() - 20_000);
        }
    }
}

/// Rolimons values, every 15 min (their API is rate limited)
fn refresh_rolimons(api: &Api, sh: &SharedRef) {
    let due = sh.lock().unwrap().roli_updated.is_none_or(|u| now() - u >= 900);
    if !due {
        return;
    }
    if let Ok(items) = api.rolimons_items() {
        if let Ok(json) = serde_json::to_string(&items) {
            let _ = std::fs::write(data_dir().join("rolimons.json"), json);
        }
        let mut s = sh.lock().unwrap();
        s.roli = items;
        s.roli_updated = Some(now());
    }
}

/// Item pictures for trades and limiteds (saved in items\\<id>.png, max 60 new per check)
fn refresh_item_icons(api: &Api, sh: &SharedRef) -> Result<(), ApiErr> {
    let want: Vec<u64> = {
        let s = sh.lock().unwrap();
        let mut ids: BTreeSet<u64> = BTreeSet::new();
        for t in s.state.trades.values() {
            for o in [&t.give, &t.get].into_iter().flatten() {
                ids.extend(o.items.iter().map(|i| i.asset_id));
            }
        }
        for p in &s.state.people {
            if let Some(l) = &p.snap.limiteds {
                ids.extend(l.values().map(|i| i.asset_id));
            }
        }
        ids.into_iter().filter(|a| *a != 0 && !icon_path(*a).exists()).take(60).collect()
    };
    if want.is_empty() {
        return Ok(());
    }
    let urls = match api.item_icons(&want) {
        Ok(u) => u,
        Err(ApiErr::Limited) => return Err(ApiErr::Limited),
        Err(_) => return Ok(()),
    };
    let mut got = 0;
    for (id, url) in urls {
        match api.download(&url) {
            Ok(b) => {
                if std::fs::write(icon_path(id), b).is_ok() {
                    got += 1;
                }
            }
            Err(ApiErr::Limited) => return Err(ApiErr::Limited),
            Err(_) => {}
        }
    }
    if got > 0 {
        sh.lock().unwrap().icons_version += 1;
    }
    Ok(())
}

/// Fetches item icons the window asks for (only what's on screen), 100 at a time
pub fn spawn_icon_thread(sh: SharedRef) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(600));
        let batch: Vec<u64> = {
            let mut s = sh.lock().unwrap();
            let b: Vec<u64> = s.icon_want.iter().copied().take(100).collect();
            for id in &b {
                s.icon_want.remove(id);
            }
            b
        };
        if batch.is_empty() {
            continue;
        }
        let api = Api::new(None);
        let urls = api.item_icons(&batch).unwrap_or_default();
        let mut got = 0;
        for id in &batch {
            let ok = urls.get(id).and_then(|u| api.download(u).ok()).is_some_and(|b| std::fs::write(icon_path(*id), b).is_ok());
            if ok {
                got += 1;
            } else {
                sh.lock().unwrap().icon_failed.insert(*id);
            }
        }
        if got > 0 {
            let mut s = sh.lock().unwrap();
            s.icons_version += 1;
            s.repaint();
        }
    });
}

/// Loads someone's full inventory into `slot` (the Inventory tab drops it when you leave)
pub fn load_inventory(sh: SharedRef, id: u64, slot: Arc<Mutex<InvLoad>>) {
    std::thread::spawn(move || {
        let cookie = sh.lock().unwrap().state.settings.cookie_enc.clone();
        let api = Api::new(cookie.and_then(|c| sys::unprotect_hex(&c)));
        let result = match api.can_view_inventory(id) {
            Ok(false) => InvLoad::Private,
            _ => {
                let progress = |n: usize| {
                    *slot.lock().unwrap() = InvLoad::Loading(n);
                    sh.lock().unwrap().repaint();
                };
                match api.full_inventory(id, &progress) {
                    Ok(items) => InvLoad::Ready(items),
                    Err(ApiErr::Status(403)) => InvLoad::Private,
                    Err(e) => InvLoad::Failed(e.to_string()),
                }
            }
        };
        *slot.lock().unwrap() = result;
        sh.lock().unwrap().repaint();
    });
}

/// Full-body avatar picture, saved to avatars\\<id>.png
pub fn load_avatar(sh: SharedRef, id: u64) {
    std::thread::spawn(move || {
        let api = Api::new(None);
        if let Ok(Some(url)) = api.avatar_render(id) {
            if let Ok(b) = api.download(&url) {
                if std::fs::write(avatar_path(id), b).is_ok() {
                    let mut s = sh.lock().unwrap();
                    *s.avatar_ver.entry(id).or_default() += 1;
                    s.repaint();
                }
            }
        }
    });
}

/// Saved outfits + their pictures (Avatar tab)
/// The caller marks it as loading (it already holds the lock)
pub fn load_outfits(sh: SharedRef, id: u64) {
    std::thread::spawn(move || {
        // With the cookie, Roblox counts the requests against your account instead of the bare IP
        let cookie = sh.lock().unwrap().state.settings.cookie_enc.clone();
        let api = Api::new(cookie.and_then(|c| sys::unprotect_hex(&c)));
        let wait_note = |secs: u64| {
            let mut s = sh.lock().unwrap();
            s.outfit_note.insert(id, format!("Roblox says too many requests, trying again in {secs} s…"));
            s.repaint();
        };
        let res = api.outfits(id, &wait_note).map_err(|e| e.to_string());
        if let Ok(list) = &res {
            let missing: Vec<u64> = list.iter().map(|o| o.id).filter(|o| !outfit_path(*o).exists()).collect();
            if let Ok(urls) = api.outfit_pictures(&missing, &wait_note) {
                for (oid, url) in urls {
                    if let Ok(b) = api.download(&url) {
                        let _ = std::fs::write(outfit_path(oid), b);
                    }
                }
            }
        }
        let mut s = sh.lock().unwrap();
        s.outfit_note.remove(&id);
        s.outfits.insert(id, Some(res));
        *s.avatar_ver.entry(id).or_default() += 1;
        s.repaint();
    });
}

/// Groups tab: member counts, verified badges and icons for one person's groups
/// (the caller marks the person as requested; this only locks inside its thread)
pub fn load_groups(sh: SharedRef, person: u64, ids: Vec<u64>) {
    std::thread::spawn(move || {
        let api = Api::new(None);
        if let Ok(info) = api.group_details(person) {
            let mut s = sh.lock().unwrap();
            s.group_info.extend(info);
            s.groups_ver += 1;
            s.repaint();
        }
        let missing: Vec<u64> = ids.into_iter().filter(|g| !group_icon_path(*g).exists()).collect();
        if let Ok(urls) = api.group_icons(&missing) {
            for (gid, url) in urls {
                if let Ok(b) = api.download(&url) {
                    let _ = std::fs::write(group_icon_path(gid), b);
                }
            }
        }
        let mut s = sh.lock().unwrap();
        s.groups_ver += 1;
        s.repaint();
    });
}

pub fn load_outfit_items(sh: SharedRef, oid: u64) {
    std::thread::spawn(move || {
        let items = Api::new(None).outfit_details(oid).unwrap_or_default();
        let mut s = sh.lock().unwrap();
        s.outfit_items.insert(oid, items);
        s.repaint();
    });
}

/// Bio + join date for anyone, loaded when you open their info
pub fn load_user_card(sh: SharedRef, id: u64) {
    std::thread::spawn(move || {
        let api = Api::new(None);
        let mut card = match api.user(id) {
            Ok(u) => UserCard { name: u.name, display: u.display, bio: u.bio, created: u.created, banned: u.banned, ..Default::default() },
            Err(e) => UserCard { error: Some(e.to_string()), ..Default::default() },
        };
        if card.error.is_none() {
            card.friends = api.friend_count(id).ok();
            card.followers = api.followers(id).ok();
            card.following = api.followings(id).ok();
            card.has_head = head_path(id).exists();
            if !card.has_head {
                if let Some(url) = api.headshots(&[id]).ok().and_then(|m| m.get(&id).cloned()) {
                    if let Ok(b) = api.download(&url) {
                        card.has_head = std::fs::write(head_path(id), b).is_ok();
                    }
                }
            }
        }
        let mut s = sh.lock().unwrap();
        s.user_cards.insert(id, card);
        s.repaint();
    });
}

/// Loads one item's sales history in the background (opened from the UI)
pub fn load_item(sh: SharedRef, asset: u64) {
    std::thread::spawn(move || {
        let cookie = sh.lock().unwrap().state.settings.cookie_enc.clone();
        let api = Api::new(cookie.and_then(|c| sys::unprotect_hex(&c)));
        let h = api.resale(asset).unwrap_or_else(|e| ItemHist { error: Some(e.to_string()), ..Default::default() });
        let mut s = sh.lock().unwrap();
        s.item_hist.insert(asset, h);
        s.repaint();
    });
}

// ── Comparing old and new ──────────────────────────────────────

fn apply(p: &mut Person, f: &Fetched, names: &HashMap<u64, (String, String)>, assets: &HashMap<u64, String>, t: i64) -> Vec<NewEv> {
    let mut out = Vec::new();
    let mut ev = |kind: Kind, text: String, exact: Option<i64>, link: Option<String>| out.push(NewEv { kind, text, exact, link });
    let after = p.last_check;
    let w = p.watch.clone();
    let me = p.me;
    let whose = if me { "Your" } else { "Their" };
    // Who "you" is in follow lines: the person themselves, or "you" for your own account
    let (me_obj, me_subj) = if p.me { ("you".to_string(), "You".to_string()) } else { (p.label(), p.label()) };
    let snap = &mut p.snap;

    // Friends who got banned since the last ban check
    for i in &f.newly_banned {
        ev(Kind::FriendBanned, format!("{whose} friend {} got banned", who(names, *i)), None, Some(crate::worker::profile(*i)));
    }
    if f.ban_checked {
        snap.ban_checked = Some(t);
    }
    if f.admin_checked {
        snap.admin_checked = Some(t);
    }

    // Profile
    if let Some(u) = &f.user {
        if w.profile {
            if let Some(old) = &snap.name {
                if *old != u.name {
                    ev(Kind::Username, format!("Username changed: @{old} → @{}", u.name), None, None);
                }
            }
            if let Some(old) = &snap.display {
                if *old != u.display {
                    ev(Kind::DisplayName, format!("Display name changed: {old} → {}", u.display), None, None);
                }
            }
            if let Some(old) = &snap.bio {
                if *old != u.bio {
                    let txt = if u.bio.trim().is_empty() { "Cleared their bio".to_string() } else { format!("Changed bio to: \"{}\"", short(&u.bio, 180)) };
                    ev(Kind::Bio, txt, None, None);
                }
            }
            if let Some(old) = snap.banned {
                if old != u.banned {
                    ev(Kind::Banned, if u.banned { "Account got banned".into() } else { "Account is no longer banned".into() }, None, None);
                }
            }
        }
        snap.name = Some(u.name.clone());
        snap.display = Some(u.display.clone());
        snap.bio = Some(u.bio.clone());
        snap.banned = Some(u.banned);
        if u.created.is_some() {
            snap.created = u.created;
        }
        p.name = u.name.clone();
        p.display = u.display.clone();
    }

    // Friends
    if let Some(new) = &f.friends {
        match &mut snap.friends {
            None => {
                snap.friends = Some(new.iter().map(|i| (*i, FriendSeen { since: t, after: None, before_tracking: true })).collect());
            }
            Some(map) => {
                let added: Vec<u64> = new.iter().filter(|i| !map.contains_key(i)).copied().collect();
                let removed: Vec<u64> = map.keys().filter(|i| !new.contains(i)).copied().collect();
                for i in added {
                    map.insert(i, FriendSeen { since: t, after, before_tracking: false });
                    ev(Kind::FriendAdded, format!("Became friends with {}", who(names, i)), None, Some(crate::worker::profile(i)));
                }
                for i in removed {
                    map.remove(&i);
                    ev(Kind::FriendRemoved, format!("No longer friends with {}", who(names, i)), None, Some(crate::worker::profile(i)));
                }
            }
        }
    }

    // Followers / following: names when the list is loaded, otherwise just the count
    // Each line says who did what: "X unfollowed you" vs "You unfollowed X"
    // (the old wording, "Unfollowed them: X", read the same both ways round)
    for (list, slot, add_kind, rem_kind, theirs) in [
        (&f.follower_list, &mut snap.follower_list, Kind::FollowerAdded, Kind::FollowerRemoved, true),
        (&f.following_list, &mut snap.following_list, Kind::FollowingAdded, Kind::FollowingRemoved, false),
    ] {
        let line = |added: bool, other: String| match (theirs, added) {
            (true, true) => format!("{other} started following {me_obj}"),
            (true, false) => format!("{other} unfollowed {me_obj}"),
            (false, true) => format!("{me_subj} started following {other}"),
            (false, false) => format!("{me_subj} unfollowed {other}"),
        };
        let Some(new) = list else { continue };
        match slot {
            None => *slot = Some(new.iter().map(|i| (*i, FriendSeen { since: t, after: None, before_tracking: true })).collect()),
            Some(map) => {
                let added: Vec<u64> = new.iter().filter(|i| !map.contains_key(i)).copied().collect();
                let removed: Vec<u64> = map.keys().filter(|i| !new.contains(i)).copied().collect();
                for i in added {
                    map.insert(i, FriendSeen { since: t, after, before_tracking: false });
                    ev(add_kind, line(true, who(names, i)), None, Some(crate::worker::profile(i)));
                }
                for i in removed {
                    map.remove(&i);
                    ev(rem_kind, line(false, who(names, i)), None, Some(crate::worker::profile(i)));
                }
            }
        }
    }
    if let (Some(old), Some(new), None) = (snap.followers, f.followers, &f.follower_list) {
        if old != new {
            ev(Kind::Followers, format!("Followers {old} → {new} ({:+})", new as i64 - old as i64), None, None);
        }
    }
    if let (Some(old), Some(new), None) = (snap.followings, f.followings, &f.following_list) {
        if old != new {
            ev(Kind::Followings, format!("Following {old} → {new} ({:+})", new as i64 - old as i64), None, None);
        }
    }
    if f.followers.is_some() {
        snap.followers = f.followers;
    }
    if f.followings.is_some() {
        snap.followings = f.followings;
    }

    // Groups
    if let Some(new) = &f.groups {
        if let Some(old) = &snap.groups {
            for (gid, g) in new {
                let link = Some(format!("https://www.roblox.com/communities/{gid}"));
                match old.get(gid) {
                    None => ev(Kind::GroupJoined, format!("Joined group {} as {}", g.name, g.role), None, link),
                    Some(o) if o.role != g.role => ev(Kind::GroupRole, format!("Role in {}: {} → {}", g.name, o.role, g.role), None, link),
                    _ => {}
                }
            }
            for (gid, g) in old {
                if !new.contains_key(gid) {
                    ev(Kind::GroupLeft, format!("Left group {}", g.name), None, Some(format!("https://www.roblox.com/communities/{gid}")));
                }
            }
        }
        snap.groups = Some(new.clone());
    }

    // Avatar
    if let Some(new) = &f.avatar {
        if let Some(old) = &snap.avatar {
            let name = |a: &u64| assets.get(a).cloned().unwrap_or_else(|| format!("item {a}"));
            let on: Vec<String> = new.difference(old).map(name).collect();
            let off: Vec<String> = old.difference(new).map(name).collect();
            if !on.is_empty() || !off.is_empty() {
                let mut parts = Vec::new();
                if !on.is_empty() {
                    parts.push(format!("put on {}", on.join(", ")));
                }
                if !off.is_empty() {
                    parts.push(format!("took off {}", off.join(", ")));
                }
                ev(Kind::Avatar, format!("Avatar changed: {}", parts.join("; ")), None, None);
            }
        }
        snap.avatar = Some(new.clone());
    }

    // Limiteds (by user asset id, so the same item twice counts twice)
    if let Some(list) = &f.limiteds {
        let new: BTreeMap<u64, TradeItem> = list.iter().map(|i| (i.uaid, i.clone())).collect();
        if let Some(old) = &snap.limiteds {
            let label = |i: &TradeItem| match i.serial {
                Some(n) => format!("{} #{n}", i.name),
                None => i.name.clone(),
            };
            for (k, i) in &new {
                if !old.contains_key(k) {
                    ev(Kind::LimitedGot, format!("Got limited {} (RAP {})", label(i), num(i.rap)), None, Some(format!("https://www.roblox.com/catalog/{}", i.asset_id)));
                }
            }
            for (k, i) in old {
                if !new.contains_key(k) {
                    let note = if me && !f.traded.contains(k) { ". Not in any of your completed trades: if you didn't sell it, Roblox may have removed it (poisoned)" } else { "" };
                    ev(Kind::LimitedLost, format!("No longer has {} (RAP {}){note}", label(i), num(i.rap)), None, Some(format!("https://www.rolimons.com/uaid/{}", i.uaid)));
                }
            }
        }
        snap.limiteds = Some(new);
    }

    // Badges (with exact award time from Roblox)
    if let Some(list) = &f.badges {
        match &mut snap.badges {
            None => snap.badges = Some(list.iter().map(|b| b.0).collect()),
            Some(known) => {
                for (bid, bname) in list.iter().rev() {
                    if known.insert(*bid) {
                        ev(Kind::Badge, format!("Earned badge \"{bname}\""), f.badge_dates.get(bid).copied(), Some(format!("https://www.roblox.com/badges/{bid}")));
                    }
                }
            }
        }
    }
    out
}

fn short(s: &str, n: usize) -> String {
    let one_line = s.replace(['\n', '\r'], " ");
    if one_line.chars().count() > n {
        format!("{}…", one_line.chars().take(n).collect::<String>())
    } else {
        one_line
    }
}

// ── Presence (one call for everyone) ───────────────────────────

fn check_presence(api: &Api, sh: &SharedRef) -> Result<(), ApiErr> {
    let ids: Vec<u64> = sh.lock().unwrap().state.people.iter().filter(|p| p.watch.presence).map(|p| p.id).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let pres = match api.presence(&ids) {
        Ok(p) => p,
        Err(ApiErr::Limited) => return Err(ApiErr::Limited),
        Err(_) => return Ok(()),
    };
    let mut pres = pres;

    // Game names for anyone in a game (public games endpoint)
    let need: Vec<u64> = {
        let s = sh.lock().unwrap();
        pres.values().filter(|p| p.kind == 2).filter_map(|p| p.universe).filter(|u| !s.state.games.contains_key(u)).collect::<BTreeSet<_>>().into_iter().collect()
    };
    if !need.is_empty() {
        match api.game_names(&need) {
            Ok(names) => sh.lock().unwrap().state.games.extend(names),
            Err(ApiErr::Limited) => return Err(ApiErr::Limited),
            Err(_) => {}
        }
    }
    {
        let s = sh.lock().unwrap();
        for p in pres.values_mut() {
            if p.kind == 2 && (p.location.is_empty() || p.location == "Website") {
                if let Some(n) = p.universe.and_then(|u| s.state.games.get(&u)) {
                    p.location = n.clone();
                }
            }
        }
    }
    let t = now();
    let mut s = sh.lock().unwrap();
    let mut batches = Vec::new();
    for id in ids {
        let Some(new) = pres.get(&id).cloned() else { continue };
        let Some(p) = s.state.people.iter_mut().find(|p| p.id == id) else { continue };
        let after = p.snap.presence_checked;
        let old = p.snap.presence.clone();
        p.snap.presence = Some(new.clone());
        p.snap.presence_checked = Some(t);
        let Some(old) = old else { continue };
        let changed = old.kind != new.kind || (new.kind == 2 && old.place != new.place);
        if !changed {
            continue;
        }
        let game = if new.location.is_empty() || new.location == "Website" { None } else { Some(new.location.clone()) };
        let (kind, text) = match new.kind {
            0 => (Kind::Offline, if old.kind == 2 { "Left the game and went offline".to_string() } else { "Went offline".to_string() }),
            1 => (Kind::Online, if old.kind == 2 { "Left the game, still online".to_string() } else { "Came online".to_string() }),
            2 => (Kind::InGame, match &game {
                Some(g) => format!("Playing {g}"),
                None if api.has_cookie() => "Joined a game (hidden by their privacy settings)".to_string(),
                None => "Joined a game (add your cookie in Settings to see which)".to_string(),
            }),
            _ => (Kind::InStudio, "Opened Roblox Studio".to_string()),
        };
        let link = if new.kind == 2 { new.place.map(|pl| format!("https://www.roblox.com/games/{pl}")) } else { None };
        batches.push((id, p.label(), p.notify, Event { id: 0, at: t, after, exact: None, source: Source::Roblox, person_id: id, person: p.label(), kind, text, link }));
    }
    let mut made = Vec::new();
    for (_, label, notify, e) in batches {
        made.push((label, notify, s.push_event(e)));
    }
    let settings = s.state.settings.clone();
    drop(s);
    for (label, notify, e) in made {
        send_toasts(&settings, notify, &label, std::slice::from_ref(&e));
    }
    Ok(())
}

// ── Your trades ────────────────────────────────────────────────

const BOXES: [&str; 4] = ["Inbound", "Outbound", "Completed", "Inactive"];

fn check_trades(api: &Api, sh: &SharedRef) -> Result<(), ApiErr> {
    let me = sh.lock().unwrap().state.people.iter().find(|p| p.me).map(|p| p.id);
    let Some(me) = me else { return Ok(()) }; // need "This is me" to know which side is yours

    let mut rows = Vec::new();
    for b in BOXES {
        match api.trades(b) {
            Ok(r) => rows.extend(r.into_iter().map(|r| (b, r))),
            Err(ApiErr::Limited) => return Err(ApiErr::Limited),
            Err(_) => return Ok(()), // cookie expired or trades unavailable
        }
    }

    // Which ones need their details (new, moved, or never loaded)
    let need: Vec<u64> = {
        let s = sh.lock().unwrap();
        rows.iter()
            .filter(|(b, r)| match s.state.trades.get(&r.id) {
                None => true,
                Some(t) => t.boxed != *b || t.status != r.status || t.give.is_none(),
            })
            .map(|(_, r)| r.id)
            .take(8)
            .collect()
    };
    let mut details = HashMap::new();
    for id in need {
        match api.trade_detail(id) {
            Ok(d) => {
                details.insert(id, d);
            }
            Err(ApiErr::Limited) => return Err(ApiErr::Limited),
            Err(_) => {}
        }
    }

    let t = now();
    let mut s = sh.lock().unwrap();
    let seeded = s.state.trades_seeded;
    let mut evs = Vec::new();
    for (b, r) in rows {
        let partner = if r.partner_display.is_empty() || r.partner_display == r.partner_name { format!("@{}", r.partner_name) } else { format!("{} (@{})", r.partner_display, r.partner_name) };
        let prev = s.state.trades.get(&r.id).cloned();
        let mut tr = prev.clone().unwrap_or(Trade { id: r.id, first_seen: t, ..Default::default() });
        tr.partner_id = r.partner_id;
        tr.partner = partner.clone();
        tr.created = r.created;
        tr.expiration = r.expiration;
        if let Some((status, offers)) = details.remove(&r.id) {
            for (uid, o) in offers {
                if uid == me {
                    tr.give = Some(o);
                } else {
                    tr.get = Some(o);
                }
            }
            if !status.is_empty() {
                tr.status = status;
            }
        }
        if tr.status.is_empty() {
            tr.status = r.status.clone();
        }
        let moved = prev.as_ref().map(|p| p.boxed.as_str() != b).unwrap_or(true);
        tr.boxed = b.to_string();
        tr.updated = t;

        if seeded && moved {
            let give = tr.give.as_ref().map(|o| o.summary()).unwrap_or_else(|| "?".into());
            let get = tr.get.as_ref().map(|o| o.summary()).unwrap_or_else(|| "?".into());
            let (kind, text, exact) = match b {
                "Inbound" => (Kind::TradeNew, format!("New trade from {partner}: you give {give}, you get {get}"), Some(r.created)),
                "Outbound" => (Kind::TradeNew, format!("You sent a trade to {partner}: you give {give}, you get {get}"), Some(r.created)),
                "Completed" => (Kind::TradeUpdate, format!("Trade with {partner} completed: gave {give}, got {get}"), None),
                _ => (Kind::TradeUpdate, format!("Trade with {partner} is now {}", tr.status.to_lowercase()), None),
            };
            evs.push((kind, text, exact));
        }
        s.state.trades.insert(r.id, tr);
    }
    s.state.trades_seeded = true;

    let mut made = Vec::new();
    let after = s.last_cycle;
    for (kind, text, exact) in evs {
        made.push(s.push_event(Event {
            id: 0,
            at: t,
            after,
            exact,
            source: Source::Roblox,
            person_id: me,
            person: "Trades".into(),
            kind,
            text,
            link: Some("https://www.roblox.com/trades".into()),
        }));
    }
    let settings = s.state.settings.clone();
    drop(s);
    send_toasts(&settings, true, "Roblox trades", &made);
    Ok(())
}

// ── Your own account (Me tab) ──────────────────────────────────

const TX_EVERY: i64 = 300;
const CHATS_EVERY: i64 = 120;
const NAMES_EVERY: i64 = 3600;

fn me_event(s: &mut Shared, me: u64, kind: Kind, text: String, exact: Option<i64>, link: Option<String>) -> Event {
    let after = s.last_cycle;
    s.push_event(Event { id: 0, at: now(), after, exact, source: Source::Roblox, person_id: me, person: "You".into(), kind, text, link })
}

/// Errors other than 429 are kept as a note for the Me tab, not passed up
fn soft<T>(r: Result<T, ApiErr>) -> Result<Result<T, String>, ApiErr> {
    match r {
        Ok(v) => Ok(Ok(v)),
        Err(ApiErr::Limited) => Err(ApiErr::Limited),
        Err(e) => Ok(Err(e.to_string())),
    }
}

fn check_me(api: &Api, sh: &SharedRef) -> Result<(), ApiErr> {
    let (me, followers, followings, names_checked, tx_checked, chats_checked) = {
        let s = sh.lock().unwrap();
        let Some(p) = s.state.people.iter().find(|p| p.me) else { return Ok(()) };
        let m = &s.state.me;
        (p.id, p.snap.followers, p.snap.followings, m.names_checked, m.tx_checked, m.chats_checked)
    };
    let t = now();
    let mut made = Vec::new();

    // Follower graph point (no request, uses the person check that just ran)
    if let (Some(fr), Some(fg)) = (followers, followings) {
        let mut s = sh.lock().unwrap();
        let h = &mut s.state.me.follow_hist;
        if h.last().map(|l| (l.1, l.2) != (fr, fg)).unwrap_or(true) {
            h.push((t, fr, fg));
        }
    }

    // Past usernames (public, once an hour)
    if names_checked.map(|c| t - c >= NAMES_EVERY).unwrap_or(true) {
        if let Ok(list) = soft(api.username_history(me))? {
            let mut s = sh.lock().unwrap();
            s.state.me.past_names = list;
            s.state.me.names_checked = Some(t);
        }
    }

    if !api.has_cookie() {
        return Ok(());
    }

    // Friend requests
    match soft(api.friend_requests())? {
        Ok(list) => {
            // Fill in names the endpoint left out
            let missing: Vec<u64> = {
                let s = sh.lock().unwrap();
                list.iter().filter(|r| r.name.is_empty() && !s.state.names.contains_key(&r.id)).map(|r| r.id).collect()
            };
            let looked = if missing.is_empty() { Vec::new() } else { soft(api.users_batch(&missing))?.unwrap_or_default() };
            let mut s = sh.lock().unwrap();
            for (id, n, d, _) in looked {
                s.state.names.insert(id, (n, d));
            }
            let friends: BTreeSet<u64> = s.state.people.iter().find(|p| p.id == me).and_then(|p| p.snap.friends.as_ref()).map(|f| f.keys().copied().collect()).unwrap_or_default();
            let prev = s.state.me.requests.clone();
            let mut now_map = BTreeMap::new();
            for r in list {
                let (name, display) = if r.name.is_empty() { s.state.names.get(&r.id).cloned().unwrap_or_default() } else { (r.name.clone(), r.display.clone()) };
                if !name.is_empty() {
                    s.state.names.insert(r.id, (name.clone(), display.clone()));
                }
                let first_seen = prev.as_ref().and_then(|p| p.get(&r.id)).map(|o| o.first_seen).unwrap_or(t);
                now_map.insert(r.id, FriendReq { name, display, sent: r.sent, first_seen });
            }
            if let Some(prev) = &prev {
                for (id, r) in &now_map {
                    if !prev.contains_key(id) {
                        let who = s.state.who(*id);
                        made.push(me_event(&mut s, me, Kind::MeRequest, format!("{who} sent you a friend request"), r.sent, Some(profile(*id))));
                    }
                }
                for id in prev.keys() {
                    if !now_map.contains_key(id) {
                        let who = s.state.who(*id);
                        let text = if friends.contains(id) { format!("You accepted {who}'s friend request") } else { format!("{who}'s friend request is gone (you declined it, or they took it back)") };
                        made.push(me_event(&mut s, me, Kind::MeRequest, text, None, Some(profile(*id))));
                    }
                }
            }
            s.state.me.requests = Some(now_map);
            s.state.me.requests_err = None;
        }
        Err(e) => sh.lock().unwrap().state.me.requests_err = Some(e),
    }

    // Logged-in devices
    match soft(api.sessions())? {
        Ok(list) => {
            let mut s = sh.lock().unwrap();
            let prev = s.state.me.sessions.clone();
            let mut now_map = BTreeMap::new();
            for x in list {
                let first_seen = prev.as_ref().and_then(|p| p.get(&x.key)).map(|o| o.first_seen).unwrap_or(t);
                now_map.insert(x.key, SessionInfo { device: x.device, location: x.location, ip: x.ip, last: x.last, current: x.current, first_seen });
            }
            if let Some(prev) = &prev {
                for (k, x) in &now_map {
                    if !prev.contains_key(k) && !x.current {
                        let parts: Vec<&str> = [x.device.as_str(), x.location.as_str()].into_iter().filter(|p| !p.is_empty()).collect();
                        let ip = if x.ip.is_empty() { String::new() } else { format!(" · IP {}", x.ip) };
                        let what = if parts.is_empty() { "unknown device".to_string() } else { parts.join(" · ") };
                        made.push(me_event(&mut s, me, Kind::MeLogin, format!("New login on your account: {what}{ip}"), x.last, Some("https://www.roblox.com/my/account#!/security".into())));
                    }
                }
                for (k, x) in prev {
                    if !now_map.contains_key(k) {
                        let parts: Vec<&str> = [x.device.as_str(), x.location.as_str()].into_iter().filter(|p| !p.is_empty()).collect();
                        let what = if parts.is_empty() { "a device".to_string() } else { parts.join(" · ") };
                        made.push(me_event(&mut s, me, Kind::MeSession, format!("Logged out: {what}"), None, None));
                    }
                }
            }
            s.state.me.sessions = Some(now_map);
            s.state.me.sessions_err = None;
        }
        Err(e) => sh.lock().unwrap().state.me.sessions_err = Some(e),
    }

    // Robux balance
    match soft(api.robux(me))? {
        Ok(r) => {
            let mut s = sh.lock().unwrap();
            let m = &mut s.state.me;
            // A point when it changes, or every 6 h so the graph reaches today
            if m.robux_hist.last().map(|l| l.1 != r || t - l.0 >= 6 * 3600).unwrap_or(true) {
                m.robux_hist.push((t, r));
                if m.robux_hist.len() > 20_000 {
                    m.robux_hist.remove(0);
                }
            }
            m.robux = Some(r);
            m.robux_err = None;
        }
        Err(e) => sh.lock().unwrap().state.me.robux_err = Some(e),
    }

    // Sales and purchases (every 5 min)
    if tx_checked.map(|c| t - c >= TX_EVERY).unwrap_or(true) {
        let seeded = sh.lock().unwrap().state.me.tx_seeded;
        let pages = if seeded { 1 } else { 3 };
        let mut rows = Vec::new();
        let mut err = None;
        for kind in ["Sale", "Purchase"] {
            match soft(api.transactions(me, kind, pages))? {
                Ok(r) => rows.extend(r),
                Err(e) => err = Some(e),
            }
        }
        let mut s = sh.lock().unwrap();
        rows.sort_by_key(|r| r.created.unwrap_or(0));
        for r in rows {
            let known = s.state.me.tx.contains_key(&r.id);
            if seeded && !known {
                let item = if r.item_name.is_empty() { "something".to_string() } else { r.item_name.clone() };
                let link = (r.item_id > 0).then(|| format!("https://www.roblox.com/catalog/{}", r.item_id));
                let text = if r.kind == "Sale" {
                    format!("{} bought your {item} · +R$ {}", if r.agent_name.is_empty() { "Someone".into() } else { r.agent_name.clone() }, num(r.amount as u64))
                } else if r.agent_name.is_empty() {
                    format!("You bought {item} · R$ {}", num(r.amount as u64))
                } else {
                    format!("You bought {item} from {} · R$ {}", r.agent_name, num(r.amount as u64))
                };
                made.push(me_event(&mut s, me, Kind::MeTx, text, r.created, link));
            }
            s.state.me.tx.insert(
                r.id,
                Tx { id: r.id, kind: r.kind, created: r.created, pending: r.pending, agent_id: r.agent_id, agent_type: r.agent_type, agent_name: r.agent_name, item_id: r.item_id, item_name: r.item_name, item_type: r.item_type, amount: r.amount },
            );
        }
        // Keep the newest 3000
        while s.state.me.tx.len() > 3000 {
            let oldest = s.state.me.tx.iter().min_by_key(|(_, x)| x.created.unwrap_or(0)).map(|(k, _)| *k);
            match oldest {
                Some(k) => {
                    s.state.me.tx.remove(&k);
                }
                None => break,
            }
        }
        if err.is_none() {
            s.state.me.tx_seeded = true;
        }
        s.state.me.tx_err = err;
        s.state.me.tx_checked = Some(t);
    }

    // Chats (every 2 min): archive new messages on this PC
    if chats_checked.map(|c| t - c >= CHATS_EVERY).unwrap_or(true) {
        archive_chats(api, sh)?;
        sh.lock().unwrap().state.me.chats_checked = Some(t);
    }

    let settings = sh.lock().unwrap().state.settings.clone();
    send_toasts(&settings, true, "Your Roblox account", &made);
    Ok(())
}

/// Saves your Roblox chats to chats.json. New messages first, then a few pages of older history per run.
fn archive_chats(api: &Api, sh: &SharedRef) -> Result<(), ApiErr> {
    let first_time = sh.lock().unwrap().chats.is_empty();
    let convs = match soft(api.chat_conversations(if first_time { 4 } else { 1 }))? {
        Ok(c) => c,
        Err(e) => {
            sh.lock().unwrap().state.me.chats_err = Some(e);
            return Ok(());
        }
    };
    let mut changed = false;
    let mut fetched = 0;
    let mut err: Option<String> = None;
    for c in convs {
        let (stored_updated, back) = {
            let s = sh.lock().unwrap();
            match s.chats.get(&c.id) {
                Some(x) => (x.updated, x.back_cursor.clone()),
                None => (None, None),
            }
        };
        let needs_new = stored_updated != c.updated || back.is_none();
        let needs_old = matches!(&back, Some(b) if !b.is_empty());
        // Update the list info right away
        {
            let mut s = sh.lock().unwrap();
            let e = s.chats.entry(c.id.clone()).or_insert_with(|| ChatConv { id: c.id.clone(), ..Default::default() });
            e.name = c.name.clone();
            e.kind = c.kind.clone();
            e.participants = c.participants.clone();
            for (k, v) in &c.users {
                e.users.insert(*k, v.clone());
            }
            e.preview = c.preview.clone();
        }
        if (!needs_new && !needs_old) || fetched >= 8 {
            continue;
        }
        fetched += 1;
        let mut pages: Vec<(Vec<crate::roblox::ChatMsgRaw>, String)> = Vec::new();
        let mut set_back: Option<String> = None;
        if needs_new {
            let (msgs, next) = match soft(api.chat_messages(&c.id, ""))? {
                Ok(p) => p,
                Err(e) => {
                    err = Some(e);
                    continue;
                }
            };
            if back.is_none() {
                set_back = Some(next.clone());
            }
            pages.push((msgs, next));
        }
        // Older history: up to 3 pages a run
        let mut cursor = set_back.clone().or(back.clone()).unwrap_or_default();
        for _ in 0..3 {
            if cursor.is_empty() {
                break;
            }
            match soft(api.chat_messages(&c.id, &cursor))? {
                Ok((msgs, next)) => {
                    let done = msgs.is_empty();
                    pages.push((msgs, next.clone()));
                    cursor = if done { String::new() } else { next };
                }
                Err(_) => break,
            }
        }
        let mut s = sh.lock().unwrap();
        let e = s.chats.entry(c.id.clone()).or_default();
        let mut known: BTreeSet<String> = e.messages.iter().map(|m| m.id.clone()).collect();
        for (msgs, _) in pages {
            for m in msgs {
                if let Some(old) = e.messages.iter_mut().find(|x| x.id == m.id) {
                    // Keep the text we saved if Roblox now shows it deleted
                    if m.deleted && !old.deleted {
                        old.deleted = true;
                    }
                    continue;
                }
                if known.insert(m.id.clone()) {
                    e.messages.push(ChatMsg { id: m.id, sender: m.sender, text: m.text, at: m.at, deleted: m.deleted });
                }
            }
        }
        e.messages.sort_by(|a, b| a.at.unwrap_or(0).cmp(&b.at.unwrap_or(0)));
        e.back_cursor = Some(cursor);
        e.updated = c.updated;
        changed = true;
    }
    let mut s = sh.lock().unwrap();
    s.state.me.chats_err = err;
    if changed || first_time {
        save_chats(&s.chats);
    }
    s.repaint();
    Ok(())
}

// ── Profile pictures ───────────────────────────────────────────

fn refresh_heads(api: &Api, sh: &SharedRef) -> Result<(), ApiErr> {
    let people: Vec<(u64, Option<String>)> = sh.lock().unwrap().state.people.iter().map(|p| (p.id, p.headshot_url.clone())).collect();
    if people.is_empty() {
        return Ok(());
    }
    let ids: Vec<u64> = people.iter().map(|p| p.0).collect();
    let urls = match api.headshots(&ids) {
        Ok(u) => u,
        Err(ApiErr::Limited) => return Err(ApiErr::Limited),
        Err(_) => return Ok(()),
    };
    for (id, old) in people {
        let Some(url) = urls.get(&id) else { continue };
        if old.as_deref() == Some(url.as_str()) && head_path(id).exists() {
            continue;
        }
        match api.download(url) {
            Ok(bytes) => {
                if std::fs::write(head_path(id), &bytes).is_ok() {
                    let mut s = sh.lock().unwrap();
                    if let Some(p) = s.state.people.iter_mut().find(|p| p.id == id) {
                        p.headshot_url = Some(url.clone());
                    }
                }
            }
            Err(ApiErr::Limited) => return Err(ApiErr::Limited),
            Err(_) => {}
        }
    }
    Ok(())
}

// ── Notifications ──────────────────────────────────────────────

pub fn send_toasts(settings: &Settings, person_notify: bool, title: &str, evs: &[Event]) {
    if !settings.notify || !person_notify {
        return;
    }
    let list: Vec<&Event> = evs.iter().filter(|e| settings.notify_cats.contains(&e.kind.cat())).collect();
    if list.is_empty() {
        return;
    }
    if list.len() > 4 {
        let last = list.last().unwrap();
        sys::toast(title, &format!("{} changes. Latest: {}", list.len(), short_text(&last.text).unwrap_or_else(|| last.text.clone())), settings.sound);
    } else {
        for e in list {
            sys::toast(title, &short_text(&e.text).unwrap_or_else(|| e.text.clone()), settings.sound);
        }
    }
}
