// ═══════════════════════════════════════════════════════════════
//  roblox.rs: calls to Roblox's web endpoints
// ═══════════════════════════════════════════════════════════════

use crate::model::GroupSnap;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::io::Read;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

// ── Errors ─────────────────────────────────────────────────────

#[derive(Debug)]
pub enum ApiErr {
    Limited,
    Status(u16),
    Net(String),
    Parse,
}

impl std::fmt::Display for ApiErr {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            ApiErr::Limited => write!(f, "Roblox says too many requests"),
            ApiErr::Status(401) => write!(f, "needs the Roblox cookie (Settings)"),
            ApiErr::Status(403) => write!(f, "private or blocked (403)"),
            ApiErr::Status(c) => write!(f, "Roblox answered {c}"),
            ApiErr::Net(e) => write!(f, "network: {e}"),
            ApiErr::Parse => write!(f, "unexpected answer"),
        }
    }
}

pub type R<T> = Result<T, ApiErr>;

// ── Client ─────────────────────────────────────────────────────

pub struct Api {
    agent: ureq::Agent,
    cookie: Option<String>,
    csrf: RefCell<Option<String>>,
}

pub struct UserInfo {
    pub name: String,
    pub display: String,
    pub bio: String,
    pub banned: bool,
    pub created: Option<i64>,
}

pub struct TradeRow {
    pub id: u64,
    pub partner_id: u64,
    pub partner_name: String,
    pub partner_display: String,
    pub created: i64,
    pub expiration: Option<i64>,
    pub status: String,
}

fn ts(v: &Value) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(v.as_str()?).ok().map(|d| d.timestamp())
}

/// A time that may come as an ISO string, unix seconds or unix milliseconds (number or string)
fn tsv(v: &Value) -> Option<i64> {
    let n = v.as_i64().or_else(|| v.as_str().and_then(|t| t.parse::<i64>().ok()));
    match n {
        Some(n) if n > 100_000_000_000 => Some(n / 1000),
        Some(n) if n > 0 => Some(n),
        _ => ts(v),
    }
}

pub struct FriendReqRaw {
    pub id: u64,
    pub name: String,
    pub display: String,
    pub sent: Option<i64>,
}

pub struct SessionRaw {
    pub key: String,
    pub device: String,
    pub location: String,
    pub ip: String,
    pub last: Option<i64>,
    pub current: bool,
}

pub struct TxRaw {
    pub id: u64,
    pub kind: String,
    pub created: Option<i64>,
    pub pending: bool,
    pub agent_id: u64,
    pub agent_type: String,
    pub agent_name: String,
    pub item_id: u64,
    pub item_name: String,
    pub item_type: String,
    pub amount: i64,
}

pub struct ChatConvRaw {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub participants: Vec<u64>,
    pub users: HashMap<u64, (String, String)>,
    pub updated: Option<i64>,
    pub preview: String,
}

pub struct ChatMsgRaw {
    pub id: String,
    pub sender: u64,
    pub text: String,
    pub at: Option<i64>,
    pub deleted: bool,
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl Api {
    pub fn new(cookie: Option<String>) -> Self {
        let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).user_agent("Watchtower/0.1").build();
        Api { agent, cookie: cookie.filter(|c| !c.trim().is_empty()), csrf: RefCell::new(None) }
    }

    pub fn has_cookie(&self) -> bool {
        self.cookie.is_some()
    }

    fn pace() {
        std::thread::sleep(Duration::from_millis(250));
    }

    fn map_err(e: ureq::Error) -> ApiErr {
        match e {
            ureq::Error::Status(429, _) => ApiErr::Limited,
            ureq::Error::Status(c, _) => ApiErr::Status(c),
            other => ApiErr::Net(other.to_string()),
        }
    }

    fn get(&self, url: &str) -> R<Value> {
        Self::pace();
        let mut req = self.agent.get(url);
        if let Some(c) = &self.cookie {
            req = req.set("Cookie", &format!(".ROBLOSECURITY={c}"));
        }
        req.call().map_err(Self::map_err)?.into_json::<Value>().map_err(|_| ApiErr::Parse)
    }

    /// GET without the Roblox cookie (for non-Roblox sites like Rolimons)
    fn get_plain(&self, url: &str) -> R<Value> {
        Self::pace();
        self.agent.get(url).call().map_err(Self::map_err)?.into_json::<Value>().map_err(|_| ApiErr::Parse)
    }

    /// POST with Roblox's x-csrf-token dance (only needed with a cookie)
    fn post(&self, url: &str, body: &Value) -> R<Value> {
        for attempt in 0..2 {
            Self::pace();
            let mut req = self.agent.post(url).set("Content-Type", "application/json");
            if let Some(c) = &self.cookie {
                req = req.set("Cookie", &format!(".ROBLOSECURITY={c}"));
            }
            let token = self.csrf.borrow().clone();
            if let Some(t) = token {
                req = req.set("x-csrf-token", &t);
            }
            match req.send_json(body.clone()) {
                Ok(r) => return r.into_json::<Value>().map_err(|_| ApiErr::Parse),
                Err(ureq::Error::Status(403, r)) if attempt == 0 => match r.header("x-csrf-token") {
                    Some(t) => {
                        *self.csrf.borrow_mut() = Some(t.to_string());
                        continue;
                    }
                    None => return Err(ApiErr::Status(403)),
                },
                Err(e) => return Err(Self::map_err(e)),
            }
        }
        Err(ApiErr::Status(403))
    }

    // ── Users ──────────────────────────────────────────────────

    pub fn user(&self, id: u64) -> R<UserInfo> {
        let v = self.get(&format!("https://users.roblox.com/v1/users/{id}"))?;
        if v["id"].as_u64().is_none() {
            return Err(ApiErr::Parse);
        }
        Ok(UserInfo {
            name: s(&v["name"]),
            display: s(&v["displayName"]),
            bio: s(&v["description"]),
            banned: v["isBanned"].as_bool().unwrap_or(false),
            created: ts(&v["created"]),
        })
    }

    /// The account the cookie belongs to: (id, username, display name)
    pub fn authenticated(&self) -> R<(u64, String, String)> {
        let v = self.get("https://users.roblox.com/v1/users/authenticated")?;
        Ok((v["id"].as_u64().ok_or(ApiErr::Parse)?, s(&v["name"]), s(&v["displayName"])))
    }

    pub fn lookup(&self, username: &str) -> R<Option<(u64, String, String)>> {
        let v = self.post(
            "https://users.roblox.com/v1/usernames/users",
            &json!({ "usernames": [username], "excludeBannedUsers": false }),
        )?;
        Ok(v["data"].as_array().and_then(|a| a.first()).and_then(|u| Some((u["id"].as_u64()?, s(&u["name"]), s(&u["displayName"])))))
    }

    /// Names (+ verified badge) for many users. Deleted users are left out by Roblox.
    pub fn users_batch(&self, ids: &[u64]) -> R<Vec<(u64, String, String, bool)>> {
        let mut out = Vec::new();
        for chunk in ids.chunks(100) {
            let v = self.post("https://users.roblox.com/v1/users", &json!({ "userIds": chunk, "excludeBannedUsers": false }))?;
            for u in v["data"].as_array().into_iter().flatten() {
                if let Some(id) = u["id"].as_u64() {
                    out.push((id, s(&u["name"]), s(&u["displayName"]), u["hasVerifiedBadge"].as_bool().unwrap_or(false)));
                }
            }
        }
        Ok(out)
    }

    /// Of these users, the ones that are NOT banned (Roblox drops banned ones with excludeBannedUsers)
    pub fn not_banned(&self, ids: &[u64]) -> R<BTreeSet<u64>> {
        let mut out = BTreeSet::new();
        for chunk in ids.chunks(100) {
            let v = self.post("https://users.roblox.com/v1/users", &json!({ "userIds": chunk, "excludeBannedUsers": true }))?;
            out.extend(v["data"].as_array().into_iter().flatten().filter_map(|u| u["id"].as_u64()));
        }
        Ok(out)
    }

    /// Friends Roblox hides from the normal list (banned, deleted, inactive)
    /// → (id, name, display, banned, deleted, verified)
    pub fn inactive_friends(&self, id: u64) -> R<Vec<(u64, String, String, bool, bool, bool)>> {
        let v = self.get(&format!("https://friends.roblox.com/v1/users/{id}/friends/inactive"))?;
        let arr = v["data"].as_array().ok_or(ApiErr::Parse)?;
        Ok(arr
            .iter()
            .filter_map(|u| {
                Some((
                    u["id"].as_u64()?,
                    s(&u["name"]),
                    s(&u["displayName"]),
                    u["isBanned"].as_bool().unwrap_or(false),
                    u["isDeleted"].as_bool().unwrap_or(false),
                    u["hasVerifiedBadge"].as_bool().unwrap_or(false),
                ))
            })
            .collect())
    }

    /// Roblox's own profile badges (staff have "Administrator")
    pub fn is_admin(&self, id: u64) -> R<bool> {
        let v = self.get(&format!("https://accountinformation.roblox.com/v1/users/{id}/roblox-badges"))?;
        let arr = v.as_array().ok_or(ApiErr::Parse)?;
        Ok(arr.iter().any(|b| s(&b["name"]).eq_ignore_ascii_case("Administrator")))
    }

    /// Friends of `id` who are in a given group (one call for the whole friend list)
    pub fn friends_in_group(&self, id: u64, group: u64) -> R<Vec<u64>> {
        let v = self.get(&format!("https://groups.roblox.com/v1/users/{id}/friends/groups/roles"))?;
        let mut out = Vec::new();
        for m in v["data"].as_array().into_iter().flatten() {
            let uid = m["user"]["userId"].as_u64().or_else(|| m["user"]["id"].as_u64()).or_else(|| m["user"].as_u64());
            let Some(uid) = uid else { continue };
            let in_group = m["groups"].as_array().into_iter().flatten().any(|g| {
                g["group"]["id"].as_u64().or_else(|| g["id"].as_u64()).or_else(|| g["groupId"].as_u64()) == Some(group)
            });
            if in_group {
                out.push(uid);
            }
        }
        Ok(out)
    }

    // ── Friends and counts ─────────────────────────────────────

    pub fn friend_ids(&self, id: u64) -> R<BTreeSet<u64>> {
        match self.friend_ids_paged(id) {
            Err(ApiErr::Limited) => Err(ApiErr::Limited),
            Err(_) => {
                // Older endpoint as a fallback
                let v = self.get(&format!("https://friends.roblox.com/v1/users/{id}/friends"))?;
                let arr = v["data"].as_array().ok_or(ApiErr::Parse)?;
                Ok(arr.iter().filter_map(|u| u["id"].as_u64()).collect())
            }
            ok => ok,
        }
    }

    fn friend_ids_paged(&self, id: u64) -> R<BTreeSet<u64>> {
        let mut out = BTreeSet::new();
        let mut cursor = String::new();
        for _ in 0..80 {
            let mut url = format!("https://friends.roblox.com/v1/users/{id}/friends/find?limit=50");
            if !cursor.is_empty() {
                url.push_str(&format!("&cursor={}", enc(&cursor)));
            }
            let v = self.get(&url)?;
            let items = v["PageItems"].as_array().ok_or(ApiErr::Parse)?;
            out.extend(items.iter().filter_map(|u| u["id"].as_u64()));
            let next = s(&v["NextCursor"]);
            if v["HasMore"].as_bool() == Some(true) && !next.is_empty() && next != cursor {
                cursor = next;
            } else {
                break;
            }
        }
        Ok(out)
    }

    fn count(&self, url: &str) -> R<u64> {
        self.get(url)?["count"].as_u64().ok_or(ApiErr::Parse)
    }
    pub fn friend_count(&self, id: u64) -> R<u64> {
        self.count(&format!("https://friends.roblox.com/v1/users/{id}/friends/count"))
    }
    pub fn followers(&self, id: u64) -> R<u64> {
        self.count(&format!("https://friends.roblox.com/v1/users/{id}/followers/count"))
    }
    pub fn followings(&self, id: u64) -> R<u64> {
        self.count(&format!("https://friends.roblox.com/v1/users/{id}/followings/count"))
    }

    /// Everyone who follows them (`followers`) or who they follow (`followings`)
    pub fn follow_ids(&self, id: u64, which: &str) -> R<BTreeSet<u64>> {
        let mut out = BTreeSet::new();
        let mut cursor = String::new();
        for _ in 0..40 {
            let mut url = format!("https://friends.roblox.com/v1/users/{id}/{which}?limit=100&sortOrder=Desc");
            if !cursor.is_empty() {
                url.push_str(&format!("&cursor={}", enc(&cursor)));
            }
            let v = self.get(&url)?;
            let items = v["data"].as_array().ok_or(ApiErr::Parse)?;
            out.extend(items.iter().filter_map(|u| u["id"].as_u64()));
            let next = s(&v["nextPageCursor"]);
            if next.is_empty() || next == cursor {
                break;
            }
            cursor = next;
        }
        Ok(out)
    }

    // ── Groups ─────────────────────────────────────────────────

    pub fn groups(&self, id: u64) -> R<BTreeMap<u64, GroupSnap>> {
        let v = self.get(&format!("https://groups.roblox.com/v2/users/{id}/groups/roles"))?;
        let arr = v["data"].as_array().ok_or(ApiErr::Parse)?;
        Ok(arr
            .iter()
            .filter_map(|g| {
                Some((
                    g["group"]["id"].as_u64()?,
                    GroupSnap { name: s(&g["group"]["name"]), role: s(&g["role"]["name"]), rank: g["role"]["rank"].as_u64().unwrap_or(0) },
                ))
            })
            .collect())
    }

    /// Member count and verified badge for each group someone is in (v1 gives these, v2 doesn't)
    pub fn group_details(&self, user: u64) -> R<HashMap<u64, (Option<u64>, bool)>> {
        let v = self.get(&format!("https://groups.roblox.com/v1/users/{user}/groups/roles"))?;
        Ok(v["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|d| {
                let g = &d["group"];
                Some((g["id"].as_u64()?, (g["memberCount"].as_u64(), g["hasVerifiedBadge"].as_bool().unwrap_or(false))))
            })
            .collect())
    }

    /// Group icon picture URLs
    pub fn group_icons(&self, ids: &[u64]) -> R<HashMap<u64, String>> {
        let mut out = HashMap::new();
        for chunk in ids.chunks(100) {
            let list = chunk.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
            let v = self.get(&format!("https://thumbnails.roblox.com/v1/groups/icons?groupIds={list}&size=150x150&format=Png&isCircular=false"))?;
            for t in v["data"].as_array().into_iter().flatten() {
                if let (Some(id), Some(url)) = (t["targetId"].as_u64(), t["imageUrl"].as_str()) {
                    out.insert(id, url.to_string());
                }
            }
        }
        Ok(out)
    }

    // ── Avatar ─────────────────────────────────────────────────

    pub fn wearing(&self, id: u64) -> R<BTreeSet<u64>> {
        let v = self.get(&format!("https://avatar.roblox.com/v1/users/{id}/currently-wearing"))?;
        let arr = v["assetIds"].as_array().ok_or(ApiErr::Parse)?;
        Ok(arr.iter().filter_map(|a| a.as_u64()).collect())
    }

    pub fn asset_name(&self, id: u64) -> R<String> {
        let v = self.get(&format!("https://economy.roblox.com/v2/assets/{id}/details"))?;
        let n = s(&v["Name"]);
        if n.is_empty() {
            Err(ApiErr::Parse)
        } else {
            Ok(n)
        }
    }

    // ── Badges ─────────────────────────────────────────────────

    /// Newest 25 badges, newest first
    pub fn recent_badges(&self, id: u64) -> R<Vec<(u64, String)>> {
        let v = self.get(&format!("https://badges.roblox.com/v1/users/{id}/badges?limit=25&sortOrder=Desc"))?;
        let arr = v["data"].as_array().ok_or(ApiErr::Parse)?;
        Ok(arr.iter().filter_map(|b| Some((b["id"].as_u64()?, s(&b["name"])))).collect())
    }

    /// Exact award times for badges
    pub fn badge_dates(&self, user: u64, ids: &[u64]) -> R<HashMap<u64, i64>> {
        let mut out = HashMap::new();
        if ids.is_empty() {
            return Ok(out);
        }
        let list = ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        let v = self.get(&format!("https://badges.roblox.com/v1/users/{user}/badges/awarded-dates?badgeIds={list}"))?;
        for d in v["data"].as_array().into_iter().flatten() {
            if let (Some(id), Some(t)) = (d["badgeId"].as_u64(), d["awardedDate"].as_str()) {
                if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(t) {
                    out.insert(id, dt.timestamp());
                }
            }
        }
        Ok(out)
    }

    // ── Presence ───────────────────────────────────────────────

    pub fn presence(&self, ids: &[u64]) -> R<HashMap<u64, crate::model::Pres>> {
        let mut out = HashMap::new();
        for chunk in ids.chunks(50) {
            let v = self.post("https://presence.roblox.com/v1/presence/users", &json!({ "userIds": chunk }))?;
            for p in v["userPresences"].as_array().into_iter().flatten() {
                let Some(uid) = p["userId"].as_u64() else { continue };
                let mut kind = p["userPresenceType"].as_u64().unwrap_or(0) as u8;
                if kind > 3 {
                    kind = 0; // invisible counts as offline
                }
                out.insert(
                    uid,
                    crate::model::Pres {
                        kind,
                        place: p["placeId"].as_u64().or_else(|| p["rootPlaceId"].as_u64()),
                        location: s(&p["lastLocation"]),
                        game_id: p["gameId"].as_str().filter(|g| !g.is_empty()).map(String::from),
                        universe: p["universeId"].as_u64(),
                    },
                );
            }
        }
        Ok(out)
    }

    // ── Pictures and game names ────────────────────────────────

    /// Headshot image URLs for several users
    pub fn headshots(&self, ids: &[u64]) -> R<HashMap<u64, String>> {
        let mut out = HashMap::new();
        for chunk in ids.chunks(100) {
            let list = chunk.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
            let v = self.get(&format!("https://thumbnails.roblox.com/v1/users/avatar-headshot?userIds={list}&size=150x150&format=Png&isCircular=false"))?;
            for t in v["data"].as_array().into_iter().flatten() {
                if let (Some(id), Some(url), Some("Completed")) = (t["targetId"].as_u64(), t["imageUrl"].as_str(), t["state"].as_str()) {
                    out.insert(id, url.to_string());
                }
            }
        }
        Ok(out)
    }

    /// Item icon URLs for many assets
    pub fn item_icons(&self, ids: &[u64]) -> R<HashMap<u64, String>> {
        let mut out = HashMap::new();
        for chunk in ids.chunks(100) {
            let list = chunk.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
            let v = self.get(&format!("https://thumbnails.roblox.com/v1/assets?assetIds={list}&size=150x150&format=Png&isCircular=false"))?;
            for t in v["data"].as_array().into_iter().flatten() {
                if let (Some(id), Some(url), Some("Completed")) = (t["targetId"].as_u64(), t["imageUrl"].as_str(), t["state"].as_str()) {
                    out.insert(id, url.to_string());
                }
            }
        }
        Ok(out)
    }

    /// Raw bytes of an image (headshots live on rbxcdn.com)
    pub fn download(&self, url: &str) -> R<Vec<u8>> {
        Self::pace();
        let r = self.agent.get(url).call().map_err(Self::map_err)?;
        let mut buf = Vec::new();
        r.into_reader().take(5_000_000).read_to_end(&mut buf).map_err(|e| ApiErr::Net(e.to_string()))?;
        Ok(buf)
    }

    /// Game names from universe ids
    pub fn game_names(&self, universes: &[u64]) -> R<HashMap<u64, String>> {
        let mut out = HashMap::new();
        for chunk in universes.chunks(50) {
            let list = chunk.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
            let v = self.get(&format!("https://games.roblox.com/v1/games?universeIds={list}"))?;
            for g in v["data"].as_array().into_iter().flatten() {
                if let Some(id) = g["id"].as_u64() {
                    out.insert(id, s(&g["name"]));
                }
            }
        }
        Ok(out)
    }

    // ── Trading (your own trades need the cookie) ──────────────

    /// One trade box: Inbound, Outbound, Completed or Inactive (newest 25)
    pub fn trades(&self, kind: &str) -> R<Vec<TradeRow>> {
        let v = self.get(&format!("https://trades.roblox.com/v1/trades/{kind}?limit=25&sortOrder=Desc"))?;
        let arr = v["data"].as_array().ok_or(ApiErr::Parse)?;
        Ok(arr
            .iter()
            .filter_map(|t| {
                Some(TradeRow {
                    id: t["id"].as_u64()?,
                    partner_id: t["user"]["id"].as_u64().unwrap_or(0),
                    partner_name: s(&t["user"]["name"]),
                    partner_display: s(&t["user"]["displayName"]),
                    created: ts(&t["created"]).unwrap_or(0),
                    expiration: ts(&t["expiration"]),
                    status: s(&t["status"]),
                })
            })
            .collect())
    }

    /// Both sides of a trade → (status, [(user id, offer)])
    pub fn trade_detail(&self, id: u64) -> R<(String, Vec<(u64, crate::model::TradeOffer)>)> {
        let v = self.get(&format!("https://trades.roblox.com/v1/trades/{id}"))?;
        let mut offers = Vec::new();
        for o in v["offers"].as_array().into_iter().flatten() {
            let uid = o["user"]["id"].as_u64().unwrap_or(0);
            let items = o["userAssets"].as_array().into_iter().flatten().map(item).collect();
            offers.push((uid, crate::model::TradeOffer { robux: o["robux"].as_u64().unwrap_or(0), items }));
        }
        Ok((s(&v["status"]), offers))
    }

    /// Limited items someone owns (public inventory only)
    pub fn collectibles(&self, user: u64) -> R<Vec<crate::model::TradeItem>> {
        let mut out = Vec::new();
        let mut cursor = String::new();
        for _ in 0..10 {
            let mut url = format!("https://inventory.roblox.com/v1/users/{user}/assets/collectibles?limit=100&sortOrder=Desc");
            if !cursor.is_empty() {
                url.push_str(&format!("&cursor={}", enc(&cursor)));
            }
            let v = self.get(&url)?;
            out.extend(v["data"].as_array().ok_or(ApiErr::Parse)?.iter().map(|a| crate::model::TradeItem {
                uaid: a["userAssetId"].as_u64().unwrap_or(0),
                asset_id: a["assetId"].as_u64().unwrap_or(0),
                name: s(&a["name"]),
                rap: a["recentAveragePrice"].as_u64().unwrap_or(0),
                serial: a["serialNumber"].as_u64(),
            }));
            let next = s(&v["nextPageCursor"]);
            if next.is_empty() || next == cursor {
                break;
            }
            cursor = next;
        }
        Ok(out)
    }
}

impl Api {
    // ── Values and price history ───────────────────────────────

    /// All Rolimons item data: [name, acronym, rap, value, default_value, demand, trend, projected, hyped, rare]
    pub fn rolimons_items(&self) -> R<HashMap<u64, crate::model::RoliItem>> {
        let v = match self.get_plain("https://api.rolimons.com/items/v2/itemdetails") {
            Ok(v) => v,
            Err(ApiErr::Limited) => return Err(ApiErr::Limited),
            Err(_) => self.get_plain("https://www.rolimons.com/itemapi/itemdetails")?,
        };
        let items = v["items"].as_object().ok_or(ApiErr::Parse)?;
        let mut out = HashMap::new();
        for (id, a) in items {
            let (Ok(id), Some(a)) = (id.parse::<u64>(), a.as_array()) else { continue };
            let n = |i: usize| a.get(i).and_then(|x| x.as_i64()).unwrap_or(-1);
            out.insert(
                id,
                crate::model::RoliItem {
                    name: a.first().map(s).unwrap_or_default(),
                    acronym: a.get(1).map(s).unwrap_or_default(),
                    rap: n(2),
                    value: n(3),
                    default_value: n(4),
                    demand: n(5),
                    trend: n(6),
                    projected: n(7) == 1,
                    hyped: n(8) == 1,
                    rare: n(9) == 1,
                },
            );
        }
        Ok(out)
    }

    /// Roblox's sales history for a limited (about the last 180 days)
    pub fn resale(&self, asset: u64) -> R<crate::model::ItemHist> {
        let v = self.get(&format!("https://economy.roblox.com/v1/assets/{asset}/resale-data"))?;
        let pts = |k: &str| -> Vec<(i64, f64)> {
            let mut p: Vec<(i64, f64)> = v[k].as_array().into_iter().flatten().filter_map(|d| Some((ts(&d["date"])?, d["value"].as_f64()?))).collect();
            p.sort_by_key(|x| x.0);
            p
        };
        Ok(crate::model::ItemHist {
            prices: pts("priceDataPoints"),
            volume: pts("volumeDataPoints"),
            sales: v["sales"].as_u64().unwrap_or(0),
            stock: v["assetStock"].as_u64(),
            remaining: v["numberRemaining"].as_u64(),
            original: v["originalPrice"].as_u64(),
            rap: v["recentAveragePrice"].as_u64().unwrap_or(0),
            error: None,
        })
    }
}

impl Api {
    // ── Full inventory and avatar render ───────────────────────

    pub fn can_view_inventory(&self, id: u64) -> R<bool> {
        Ok(self.get(&format!("https://inventory.roblox.com/v1/users/{id}/can-view-inventory"))?["canView"].as_bool().unwrap_or(false))
    }

    /// Everything wearable they own (max ~3000 items). `progress` gets the count so far.
    pub fn full_inventory(&self, id: u64, progress: &dyn Fn(usize)) -> R<Vec<crate::model::InvItem>> {
        const TYPES: &str = "Hat,HairAccessory,FaceAccessory,NeckAccessory,ShoulderAccessory,FrontAccessory,BackAccessory,WaistAccessory,Shirt,Pants,TShirt,Face,Gear,Head,EmoteAnimation,TShirtAccessory,ShirtAccessory,PantsAccessory,JacketAccessory,SweaterAccessory,ShortsAccessory,LeftShoeAccessory,RightShoeAccessory,DressSkirtAccessory,EyebrowAccessory,EyelashAccessory,DynamicHead";
        let mut out = Vec::new();
        let mut cursor = String::new();
        let mut combined_ok = true;
        for _ in 0..30 {
            let mut url = format!("https://inventory.roblox.com/v2/users/{id}/inventory?assetTypes={TYPES}&limit=100&sortOrder=Desc");
            if !cursor.is_empty() {
                url.push_str(&format!("&cursor={}", enc(&cursor)));
            }
            let v = match self.get(&url) {
                Ok(v) => v,
                Err(ApiErr::Status(400)) if out.is_empty() => {
                    combined_ok = false;
                    break;
                }
                Err(e) => return Err(e),
            };
            for a in v["data"].as_array().into_iter().flatten() {
                out.push(crate::model::InvItem {
                    asset_id: a["assetId"].as_u64().unwrap_or(0),
                    name: s(&a["name"]),
                    asset_type: asset_type_id(&a["assetType"]),
                    created: ts(&a["created"]),
                });
            }
            progress(out.len());
            let next = s(&v["nextPageCursor"]);
            if next.is_empty() || next == cursor {
                break;
            }
            cursor = next;
        }
        if combined_ok {
            return Ok(out);
        }
        // Fallback: one asset type at a time
        for t in [8u32, 41, 42, 43, 44, 45, 46, 47, 11, 12, 2, 18, 19, 17, 61, 64, 65, 66, 67, 68, 69, 70, 71, 72, 76, 77, 79] {
            let mut cursor = String::new();
            for _ in 0..10 {
                let mut url = format!("https://inventory.roblox.com/v2/users/{id}/inventory/{t}?limit=100&sortOrder=Desc");
                if !cursor.is_empty() {
                    url.push_str(&format!("&cursor={}", enc(&cursor)));
                }
                let v = self.get(&url)?;
                for a in v["data"].as_array().into_iter().flatten() {
                    out.push(crate::model::InvItem { asset_id: a["assetId"].as_u64().unwrap_or(0), name: s(&a["assetName"]), asset_type: t, created: ts(&a["created"]) });
                }
                progress(out.len());
                let next = s(&v["nextPageCursor"]);
                if next.is_empty() || next == cursor {
                    break;
                }
                cursor = next;
            }
        }
        Ok(out)
    }

    /// GET for loads you asked for (not the poll loop): on 429 it waits 3, 6, 12, then 24 s and tries again.
    /// `on_wait(secs)` is told before each wait so the UI can say so.
    pub fn get_patient(&self, url: &str, on_wait: &dyn Fn(u64)) -> R<Value> {
        let waits = [3u64, 6, 12, 24];
        let mut i = 0;
        loop {
            match self.get(url) {
                Err(ApiErr::Limited) if i < waits.len() => {
                    on_wait(waits[i]);
                    std::thread::sleep(Duration::from_secs(waits[i]));
                    i += 1;
                }
                r => return r,
            }
        }
    }

    /// Outfits someone saved (their own costumes). Uses the v2 endpoint: Roblox deprecated
    /// v1/users/{id}/outfits and it answers 429 nearly all the time. Falls back to v1 if v2 breaks.
    pub fn outfits(&self, id: u64, on_wait: &dyn Fn(u64)) -> R<Vec<crate::model::Outfit>> {
        match self.outfits_v2(id, on_wait) {
            Err(ApiErr::Status(_)) | Err(ApiErr::Parse) => self.outfits_v1(id, on_wait),
            r => r,
        }
    }

    fn outfits_v2(&self, id: u64, on_wait: &dyn Fn(u64)) -> R<Vec<crate::model::Outfit>> {
        let mut out = Vec::new();
        let mut token = String::new();
        for _ in 0..6 {
            let more = if token.is_empty() { String::new() } else { format!("&paginationToken={}", enc(&token)) };
            let v = self.get_patient(&format!("https://avatar.roblox.com/v2/avatar/users/{id}/outfits?itemsPerPage=50&isEditable=true{more}"), on_wait)?;
            let arr = v["data"].as_array().ok_or(ApiErr::Parse)?;
            out.extend(arr.iter().filter_map(|o| Some(crate::model::Outfit { id: o["id"].as_u64()?, name: s(&o["name"]) })));
            token = s(&v["paginationToken"]);
            if token.is_empty() || arr.is_empty() {
                break;
            }
        }
        Ok(out)
    }

    fn outfits_v1(&self, id: u64, on_wait: &dyn Fn(u64)) -> R<Vec<crate::model::Outfit>> {
        let mut out = Vec::new();
        for page in 1..=6 {
            let v = self.get_patient(&format!("https://avatar.roblox.com/v1/users/{id}/outfits?page={page}&itemsPerPage=50&isEditable=true"), on_wait)?;
            let arr = v["data"].as_array().ok_or(ApiErr::Parse)?;
            out.extend(arr.iter().filter_map(|o| Some(crate::model::Outfit { id: o["id"].as_u64()?, name: s(&o["name"]) })));
            if arr.len() < 50 {
                break;
            }
        }
        Ok(out)
    }

    /// Picture URLs for outfits
    pub fn outfit_pictures(&self, ids: &[u64], on_wait: &dyn Fn(u64)) -> R<HashMap<u64, String>> {
        let mut out = HashMap::new();
        for chunk in ids.chunks(50) {
            let list = chunk.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
            let v = self.get_patient(&format!("https://thumbnails.roblox.com/v1/users/outfits?userOutfitIds={list}&size=150x150&format=Png&isCircular=false"), on_wait)?;
            for t in v["data"].as_array().into_iter().flatten() {
                if let (Some(id), Some(url)) = (t["targetId"].as_u64(), t["imageUrl"].as_str()) {
                    out.insert(id, url.to_string());
                }
            }
        }
        Ok(out)
    }

    /// Items in an outfit
    pub fn outfit_details(&self, id: u64) -> R<Vec<(u64, String)>> {
        let v = self.get_patient(&format!("https://avatar.roblox.com/v1/outfits/{id}/details"), &|_| {})?;
        Ok(v["assets"].as_array().into_iter().flatten().filter_map(|a| Some((a["id"].as_u64()?, s(&a["name"])))).collect())
    }

    // ── Your own account (Me tab). All need the cookie except username history ──

    /// Friend requests waiting for you (incoming)
    pub fn friend_requests(&self) -> R<Vec<FriendReqRaw>> {
        let mut out = Vec::new();
        let mut cursor = String::new();
        for _ in 0..5 {
            let c = if cursor.is_empty() { String::new() } else { format!("&cursor={}", enc(&cursor)) };
            let v = self.get(&format!("https://friends.roblox.com/v1/my/friends/requests?limit=100&sortOrder=Desc{c}"))?;
            let arr = v["data"].as_array().ok_or(ApiErr::Parse)?;
            for r in arr {
                let Some(id) = r["id"].as_u64().or_else(|| r["friendRequest"]["senderId"].as_u64()) else { continue };
                out.push(FriendReqRaw { id, name: s(&r["name"]), display: s(&r["displayName"]), sent: tsv(&r["friendRequest"]["sentAt"]) });
            }
            cursor = s(&v["nextPageCursor"]);
            if cursor.is_empty() {
                break;
            }
        }
        Ok(out)
    }

    /// Devices logged in to your account (Roblox's Security page list). Parsed loosely:
    /// the endpoint isn't documented, so missing fields just stay empty.
    pub fn sessions(&self) -> R<Vec<SessionRaw>> {
        let v = self.get("https://apis.roblox.com/token-metadata-service/v1/sessions?desiredLimit=50")?;
        let arr = v["sessions"].as_array().or_else(|| v["data"].as_array()).ok_or(ApiErr::Parse)?;
        let mut out = Vec::new();
        for x in arr {
            let a = &x["agent"];
            let device = if let Some(t) = a.as_str() {
                t.to_string()
            } else {
                [s(&a["value"]), s(&a["os"]), s(&a["type"])].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ")
            };
            let l = &x["location"];
            let location = if let Some(t) = l.as_str() {
                t.to_string()
            } else {
                [s(&l["city"]), s(&l["subdivision"]), s(&l["country"])].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ")
            };
            let ip = s(&x["lastAccessedIp"]);
            let last = tsv(&x["lastAccessedTimestampEpochMilliseconds"]).or_else(|| tsv(&x["lastAccessed"]));
            let mut key = s(&x["token"]);
            if key.is_empty() {
                key = x["id"].as_str().map(String::from).or_else(|| x["id"].as_u64().map(|n| n.to_string())).unwrap_or_default();
            }
            if key.is_empty() {
                key = format!("{device}|{location}");
            }
            let current = x["isCurrentSession"].as_bool().or_else(|| x["isCurrent"].as_bool()).unwrap_or(false);
            out.push(SessionRaw { key, device, location, ip, last, current });
        }
        Ok(out)
    }

    /// Your Robux balance
    pub fn robux(&self, id: u64) -> R<u64> {
        let v = self.get(&format!("https://economy.roblox.com/v1/users/{id}/currency"))?;
        v["robux"].as_u64().ok_or(ApiErr::Parse)
    }

    /// Your transactions of one type ("Sale" or "Purchase"), newest first
    pub fn transactions(&self, id: u64, kind: &str, pages: usize) -> R<Vec<TxRaw>> {
        let mut out = Vec::new();
        let mut cursor = String::new();
        for _ in 0..pages.max(1) {
            let c = if cursor.is_empty() { String::new() } else { format!("&cursor={}", enc(&cursor)) };
            let v = self.get(&format!("https://economy.roblox.com/v2/users/{id}/transactions?transactionType={kind}&limit=100{c}"))?;
            let arr = v["data"].as_array().ok_or(ApiErr::Parse)?;
            for t in arr {
                let Some(tid) = t["id"].as_u64() else { continue };
                out.push(TxRaw {
                    id: tid,
                    kind: kind.to_string(),
                    created: tsv(&t["created"]),
                    pending: t["isPending"].as_bool().unwrap_or(false),
                    agent_id: t["agent"]["id"].as_u64().unwrap_or(0),
                    agent_type: s(&t["agent"]["type"]),
                    agent_name: s(&t["agent"]["name"]),
                    item_id: t["details"]["id"].as_u64().unwrap_or(0),
                    item_name: s(&t["details"]["name"]),
                    item_type: s(&t["details"]["type"]),
                    amount: t["currency"]["amount"].as_i64().unwrap_or(0).abs(),
                });
            }
            cursor = s(&v["nextPageCursor"]);
            if cursor.is_empty() {
                break;
            }
        }
        Ok(out)
    }

    /// Past usernames (Roblox gives no dates for these)
    pub fn username_history(&self, id: u64) -> R<Vec<String>> {
        let v = self.get(&format!("https://users.roblox.com/v1/users/{id}/username-history?limit=100&sortOrder=Desc"))?;
        Ok(v["data"].as_array().into_iter().flatten().map(|n| s(&n["name"])).filter(|n| !n.is_empty()).collect())
    }

    /// Your Roblox app/website chats (the list, newest first). Internal endpoint the Roblox
    /// site uses (platform-chat-api), so it may change without warning.
    pub fn chat_conversations(&self, pages: usize) -> R<Vec<ChatConvRaw>> {
        let mut out = Vec::new();
        let mut cursor = String::new();
        for _ in 0..pages.max(1) {
            let c = if cursor.is_empty() { String::new() } else { format!("&cursor={}", enc(&cursor)) };
            let v = self.get(&format!("https://apis.roblox.com/platform-chat-api/v1/get-user-conversations?pageSize=30&include_user_data=true{c}"))?;
            let arr = v["conversations"].as_array().ok_or(ApiErr::Parse)?;
            for x in arr {
                let id = x["id"].as_str().map(String::from).or_else(|| x["id"].as_u64().map(|n| n.to_string())).unwrap_or_default();
                if id.is_empty() {
                    continue;
                }
                let mut users = HashMap::new();
                if let Some(m) = x["user_data"].as_object() {
                    for (k, u) in m {
                        let uid = u["id"].as_u64().or_else(|| k.parse().ok()).unwrap_or(0);
                        users.insert(uid, (s(&u["name"]), s(&u["display_name"])));
                    }
                }
                let participants = x["participant_user_ids"].as_array().into_iter().flatten().filter_map(|p| p.as_u64()).collect();
                let name = if x["is_default_name"].as_bool().unwrap_or(false) { String::new() } else { s(&x["name"]) };
                out.push(ChatConvRaw {
                    id,
                    name,
                    kind: s(&x["type"]),
                    participants,
                    users,
                    updated: tsv(&x["updated_at"]),
                    preview: s(&x["preview_message"]["content"]),
                });
            }
            cursor = s(&v["next_cursor"]);
            if cursor.is_empty() {
                break;
            }
        }
        Ok(out)
    }

    /// One page of a chat's messages (newest first) and the cursor for older ones ("" = no more)
    pub fn chat_messages(&self, conv: &str, cursor: &str) -> R<(Vec<ChatMsgRaw>, String)> {
        let c = if cursor.is_empty() { String::new() } else { format!("&cursor={}", enc(cursor)) };
        let v = self.get(&format!("https://apis.roblox.com/platform-chat-api/v1/get-conversation-messages?conversation_id={}&pageSize=50{c}", enc(conv)))?;
        let arr = v["messages"].as_array().ok_or(ApiErr::Parse)?;
        let msgs = arr
            .iter()
            .filter_map(|m| {
                let id = m["id"].as_str().map(String::from).or_else(|| m["id"].as_u64().map(|n| n.to_string()))?;
                Some(ChatMsgRaw {
                    id,
                    sender: m["sender_user_id"].as_u64().unwrap_or(0),
                    text: s(&m["content"]),
                    at: tsv(&m["created_at"]),
                    deleted: m["is_deleted"].as_bool().unwrap_or(false),
                })
            })
            .collect();
        Ok((msgs, s(&v["next_cursor"])))
    }

    /// Full-body avatar picture URL (420x420)
    pub fn avatar_render(&self, id: u64) -> R<Option<String>> {
        let v = self.get(&format!("https://thumbnails.roblox.com/v1/users/avatar?userIds={id}&size=420x420&format=Png&isCircular=false"))?;
        Ok(v["data"].as_array().and_then(|a| a.first()).and_then(|t| t["imageUrl"].as_str()).map(String::from))
    }
}

/// assetType as a number (8), a name ("Hat") or an object ({id, name})
fn asset_type_id(v: &Value) -> u32 {
    if let Some(n) = v.as_u64().or_else(|| v["id"].as_u64()) {
        return n as u32;
    }
    let name = v.as_str().map(String::from).unwrap_or_else(|| s(&v["name"]));
    match name.as_str() {
        "Hat" => 8,
        "HairAccessory" => 41,
        "FaceAccessory" => 42,
        "NeckAccessory" => 43,
        "ShoulderAccessory" => 44,
        "FrontAccessory" => 45,
        "BackAccessory" => 46,
        "WaistAccessory" => 47,
        "TShirt" => 2,
        "Shirt" => 11,
        "Pants" => 12,
        "Head" => 17,
        "Face" => 18,
        "Gear" => 19,
        "EmoteAnimation" => 61,
        "TShirtAccessory" => 64,
        "ShirtAccessory" => 65,
        "PantsAccessory" => 66,
        "JacketAccessory" => 67,
        "SweaterAccessory" => 68,
        "ShortsAccessory" => 69,
        "LeftShoeAccessory" => 70,
        "RightShoeAccessory" => 71,
        "DressSkirtAccessory" => 72,
        "EyebrowAccessory" => 76,
        "EyelashAccessory" => 77,
        "DynamicHead" => 79,
        _ => 0,
    }
}

fn item(a: &Value) -> crate::model::TradeItem {
    crate::model::TradeItem {
        uaid: a["id"].as_u64().unwrap_or(0),
        asset_id: a["assetId"].as_u64().unwrap_or(0),
        name: s(&a["name"]),
        rap: a["recentAveragePrice"].as_u64().unwrap_or(0),
        serial: a["serialNumber"].as_u64(),
    }
}
