// ═══════════════════════════════════════════════════════════════
//  bridge.rs: tiny local web server for the Vencord plugin.
//  Listens on 127.0.0.1 only (nothing outside this PC can reach it).
//    POST /event  → one Discord event (JSON)
//    POST /ping   → heartbeat every minute
// ═══════════════════════════════════════════════════════════════

use crate::model::*;
use crate::worker::{send_toasts, SharedRef};
use serde::Deserialize;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

// ── Start ──────────────────────────────────────────────────────

pub fn spawn(sh: SharedRef) {
    let (enabled, port) = {
        let s = sh.lock().unwrap();
        (s.state.settings.dc_bridge_enabled, s.state.settings.dc_bridge_port)
    };
    if !enabled {
        sh.lock().unwrap().bridge_info = "Bridge is off (Settings in this tab)".into();
        return;
    }
    std::thread::spawn(move || {
        let listener = match TcpListener::bind(("127.0.0.1", port)) {
            Ok(l) => l,
            Err(e) => {
                sh.lock().unwrap().bridge_info = format!("Couldn't open port {port}: {e}");
                return;
            }
        };
        sh.lock().unwrap().bridge_info = format!("Listening on 127.0.0.1:{port}, waiting for the Vencord plugin");
        for stream in listener.incoming().flatten() {
            let _ = handle(stream, &sh);
        }
    });
}

// ── One request ────────────────────────────────────────────────

fn handle(mut st: TcpStream, sh: &SharedRef) -> std::io::Result<()> {
    st.set_read_timeout(Some(Duration::from_secs(3)))?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        let n = st.read(&mut chunk)?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if buf.len() > 16 * 1024 {
            return reply(&mut st, 400, "too big");
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.lines();
    let first = lines.next().unwrap_or_default().to_string();
    let len: usize = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse().ok())
        .unwrap_or(0)
        .min(64 * 1024);
    let mut body = buf[head_end..].to_vec();
    while body.len() < len {
        let n = st.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    let body = String::from_utf8_lossy(&body[..body.len().min(len)]).to_string();

    let mut parts = first.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    match (method, path) {
        ("POST", "/ping") => {
            let info: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
            let mut s = sh.lock().unwrap();
            s.bridge_last = Some(now());
            let mut txt = format!(
                "Plugin sees {} friends and {} servers",
                info["friends"].as_u64().unwrap_or(0),
                info["servers"].as_u64().unwrap_or(0)
            );
            if info["selfDetect"].as_bool() == Some(false) {
                txt.push_str(". It can't tell who unfriended who on this Discord version.");
            }
            s.bridge_info = txt;
            // Tell the plugin who to follow
            let answer = serde_json::json!({
                "watch": s.state.discord.iter().map(|w| w.id.clone()).collect::<Vec<_>>(),
                "all_friends": s.state.settings.dc_all_friends,
            })
            .to_string();
            drop(s);
            reply(&mut st, 200, &answer)
        }
        ("POST", "/state") => {
            // Current status of everyone followed, no events
            let list: Vec<StateIn> = serde_json::from_str(&body).unwrap_or_default();
            let mut s = sh.lock().unwrap();
            s.bridge_last = Some(now());
            for u in list {
                if let Some(l) = u.live {
                    update_live(&mut s.state, &u.user_id, &u.username, &u.display, &l, now());
                }
            }
            s.repaint();
            reply(&mut st, 200, "ok")
        }
        ("POST", "/event") => match serde_json::from_str::<In>(&body) {
            Ok(ev) => {
                record(sh, ev);
                reply(&mut st, 200, "ok")
            }
            Err(_) => reply(&mut st, 400, "bad json"),
        },
        ("GET", "/") => reply(&mut st, 200, "Watchtower bridge"),
        _ => reply(&mut st, 404, "not found"),
    }
}

fn reply(st: &mut TcpStream, code: u16, text: &str) -> std::io::Result<()> {
    let text = text.to_string();
    let status = match code {
        200 => "OK",
        400 => "Bad Request",
        _ => "Not Found",
    };
    write!(st, "HTTP/1.1 {code} {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", text.len(), text)
}

// ── Turning plugin events into Watchtower events ──────────

#[derive(Deserialize, Default)]
#[serde(default)]
struct In {
    kind: String,
    user_id: String,
    username: String,
    display: String,
    old_username: String,
    old_display: String,
    by: String,
    id: String,
    name: String,
    /// Milliseconds, from the plugin's clock when Discord told it
    at: Option<i64>,
    /// Ready-made sentence for status / activity / voice / avatar events
    text: String,
    live: Option<LiveIn>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct LiveIn {
    status: String,
    devices: Vec<String>,
    activities: Vec<ActIn>,
    voice: Option<String>,
    vflags: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ActIn {
    text: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct StateIn {
    user_id: String,
    username: String,
    display: String,
    live: Option<LiveIn>,
}

fn update_live(st: &mut State, id: &str, username: &str, display: &str, l: &LiveIn, at: i64) {
    let e = st.dc_live.entry(id.to_string()).or_default();
    let was_on = !e.status.is_empty() && e.status != "offline" && e.status != "invisible";
    let now_off = l.status.is_empty() || l.status == "offline" || l.status == "invisible";
    if was_on && now_off {
        e.last_online = Some(at);
    }
    if !username.is_empty() {
        e.username = username.to_string();
        e.display = display.to_string();
    }
    e.status = if l.status.is_empty() { "offline".into() } else { l.status.clone() };
    e.devices = l.devices.clone();
    e.activities = l.activities.iter().map(|a| a.text.clone()).collect();
    e.voice = l.voice.clone();
    e.vflags = l.vflags.clone();
    e.updated = at;
}

fn record(sh: &SharedRef, ev: In) {
    let mut s = sh.lock().unwrap();
    s.bridge_last = Some(now());
    let watched = s.state.discord.iter().find(|w| w.id == ev.user_id).cloned();
    let who = match &watched {
        Some(w) => format!("{} (@{})", w.label, ev.username),
        None if !ev.display.is_empty() && ev.display != ev.username => format!("{} (@{})", ev.display, ev.username),
        None => format!("@{}", ev.username),
    };
    let set = s.state.settings.clone();
    let them = ev.by == "them";

    // kind, person label, person id, text, notify?
    let (kind, person, pid, text, notify) = match ev.kind.as_str() {
        "friend_removed" => {
            let text = match ev.by.as_str() {
                "them" => "Removed you as a friend".to_string(),
                "you" => "You removed them as a friend".to_string(),
                "blocked" => "You blocked them".to_string(),
                _ => "No longer friends (couldn't tell who removed who)".to_string(),
            };
            let notify = ev.by != "you" && ev.by != "blocked" && watched.as_ref().is_none_or(|w| w.friend_removed);
            (Kind::DcFriendRemoved, who, &ev.user_id, text, notify)
        }
        "friend_added" => {
            let text = match ev.by.as_str() {
                "them" => "Accepted your friend request",
                "you" => "You accepted their friend request",
                _ => "You're now friends",
            };
            (Kind::DcFriendAdded, who, &ev.user_id, text.to_string(), them)
        }
        "request" => (Kind::DcFriendRequest, who, &ev.user_id, "Sent you a friend request".to_string(), set.dc_requests),
        "server_removed" => {
            let text = if them { "Removed from this server (kicked, banned, or the server was deleted)" } else { "You left this server" };
            (Kind::DcServerRemoved, ev.name.clone(), &ev.id, text.to_string(), them && set.dc_server_removed)
        }
        "group_removed" => {
            let text = if them { "Removed from this group DM" } else { "You left this group DM" };
            (Kind::DcGroupRemoved, ev.name.clone(), &ev.id, text.to_string(), them && set.dc_group_removed)
        }
        "name_change" => {
            // Only for people on the watch list
            let Some(w) = watched.as_ref().filter(|w| w.name_change) else { return };
            let mut bits = Vec::new();
            if ev.old_username != ev.username {
                bits.push(format!("username @{} → @{}", ev.old_username, ev.username));
            }
            if ev.old_display != ev.display {
                bits.push(format!("display name \"{}\" → \"{}\"", ev.old_display, ev.display));
            }
            if bits.is_empty() {
                return;
            }
            (Kind::DcNameChange, w.label.clone(), &ev.user_id, format!("Changed {}", bits.join(", ")), true)
        }
        "dc_status" | "dc_activity" | "dc_voice" | "dc_avatar" => {
            let kind = match ev.kind.as_str() {
                "dc_status" => Kind::DcStatus,
                "dc_activity" => Kind::DcActivity,
                "dc_voice" => Kind::DcVoice,
                _ => Kind::DcAvatar,
            };
            let at = ev.at.map(|ms| ms / 1000).unwrap_or_else(now);
            if let Some(l) = &ev.live {
                update_live(&mut s.state, &ev.user_id, &ev.username, &ev.display, l, at);
            }
            let notify = watched.as_ref().is_some_and(|w| w.status_alerts);
            (kind, who, &ev.user_id, ev.text.clone(), notify)
        }
        _ => return,
    };

    let at = ev.at.map(|ms| ms / 1000);
    let e = s.push_event(Event {
        id: 0,
        at: now(),
        after: None,
        exact: at,
        source: Source::Discord,
        person_id: pid.parse().unwrap_or(0),
        person: person.clone(),
        kind,
        text,
        link: None,
    });
    drop(s);
    if notify {
        if e.kind.cat() == Cat::DiscordLive {
            // Watched people: always, as long as notifications are on
            if set.notify {
                crate::sys::toast(&format!("Discord · {person}"), &e.text, set.sound);
            }
        } else {
            send_toasts(&set, true, &format!("Discord · {person}"), std::slice::from_ref(&e));
        }
    }
}
