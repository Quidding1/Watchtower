// ═══════════════════════════════════════════════════════════════
//  model.rs: data types, time formatting, saving and loading
// ═══════════════════════════════════════════════════════════════

use chrono::TimeZone;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{BufRead, Write};
use std::path::PathBuf;

// ── Sources, kinds, categories ─────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    Roblox,
    Discord,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Tracking,
    FriendAdded,
    FriendRemoved,
    FriendBanned,
    Followers,
    Followings,
    FollowerAdded,
    FollowerRemoved,
    FollowingAdded,
    FollowingRemoved,
    Username,
    DisplayName,
    Bio,
    Banned,
    GroupJoined,
    GroupLeft,
    GroupRole,
    Avatar,
    Badge,
    Online,
    Offline,
    InGame,
    InStudio,
    // Discord, filled by the Vencord bridge later
    DcFriendRemoved,
    DcFriendAdded,
    DcFriendRequest,
    DcServerRemoved,
    DcGroupRemoved,
    DcNameChange,
    DcStatus,
    DcActivity,
    DcVoice,
    DcAvatar,
    // Roblox trading
    TradeNew,
    TradeUpdate,
    LimitedGot,
    LimitedLost,
    // Your own account (Me tab)
    MeRequest,
    MeLogin,
    MeSession,
    MeTx,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Cat {
    Friends,
    Counts,
    Profile,
    Groups,
    Avatar,
    Badges,
    Trading,
    Presence,
    Discord,
    DiscordLive,
    Me,
    System,
}

impl Cat {
    pub const ALL: [Cat; 12] = [
        Cat::Friends,
        Cat::Counts,
        Cat::Profile,
        Cat::Groups,
        Cat::Avatar,
        Cat::Badges,
        Cat::Trading,
        Cat::Presence,
        Cat::Discord,
        Cat::DiscordLive,
        Cat::Me,
        Cat::System,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Cat::Friends => "Friends",
            Cat::Counts => "Followers",
            Cat::Profile => "Profile",
            Cat::Groups => "Groups",
            Cat::Avatar => "Avatar",
            Cat::Badges => "Badges",
            Cat::Trading => "Trading",
            Cat::Presence => "Online / games",
            Cat::Discord => "Discord",
            Cat::DiscordLive => "Discord status",
            Cat::Me => "Your account",
            Cat::System => "Tracking",
        }
    }
}

impl Kind {
    pub fn cat(self) -> Cat {
        use Kind::*;
        match self {
            Tracking => Cat::System,
            FriendAdded | FriendRemoved | FriendBanned => Cat::Friends,
            Followers | Followings | FollowerAdded | FollowerRemoved | FollowingAdded | FollowingRemoved => Cat::Counts,
            Username | DisplayName | Bio | Banned => Cat::Profile,
            GroupJoined | GroupLeft | GroupRole => Cat::Groups,
            Avatar => Cat::Avatar,
            Badge => Cat::Badges,
            Online | Offline | InGame | InStudio => Cat::Presence,
            DcFriendRemoved | DcFriendAdded | DcFriendRequest | DcServerRemoved | DcGroupRemoved | DcNameChange => Cat::Discord,
            DcStatus | DcActivity | DcVoice | DcAvatar => Cat::DiscordLive,
            TradeNew | TradeUpdate | LimitedGot | LimitedLost => Cat::Trading,
            MeRequest | MeLogin | MeSession | MeTx => Cat::Me,
        }
    }
    pub fn is_bad(self) -> bool {
        matches!(self, Kind::FriendRemoved | Kind::FriendBanned | Kind::FollowerRemoved | Kind::GroupLeft | Kind::Banned | Kind::DcFriendRemoved | Kind::DcServerRemoved | Kind::DcGroupRemoved | Kind::MeLogin)
    }
}

// ── Events ─────────────────────────────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub id: u64,
    /// When Watchtower noticed it (unix seconds)
    pub at: i64,
    /// Previous check: the change happened between `after` and `at`
    #[serde(default)]
    pub after: Option<i64>,
    /// Real time given by the source (badge award dates)
    #[serde(default)]
    pub exact: Option<i64>,
    pub source: Source,
    pub person_id: u64,
    pub person: String,
    pub kind: Kind,
    pub text: String,
    #[serde(default)]
    pub link: Option<String>,
}

impl Event {
    pub fn shown_time(&self) -> i64 {
        self.exact.unwrap_or(self.at)
    }
    pub fn when_note(&self) -> String {
        if let Some(x) = self.exact {
            format!("Exact time from Roblox: {}  ·  noticed {}", fmt_full(x), fmt_full(self.at))
        } else if let Some(a) = self.after {
            format!("Happened between {} and {}", fmt_full(a), fmt_full(self.at))
        } else {
            format!("Noticed {}", fmt_full(self.at))
        }
    }
}

// ── Tracked Roblox people ──────────────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Watch {
    pub friends: bool,
    pub counts: bool,
    pub profile: bool,
    pub groups: bool,
    pub avatar: bool,
    pub badges: bool,
    pub presence: bool,
    pub limiteds: bool,
}
impl Default for Watch {
    fn default() -> Self {
        Watch { friends: true, counts: true, profile: true, groups: true, avatar: true, badges: true, presence: true, limiteds: true }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FriendSeen {
    /// First time this friend showed up in a check
    pub since: i64,
    /// Check before that one
    #[serde(default)]
    pub after: Option<i64>,
    /// Was already a friend on the very first check
    #[serde(default)]
    pub before_tracking: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GroupSnap {
    pub name: String,
    pub role: String,
    pub rank: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Pres {
    pub kind: u8, // 0 offline, 1 online, 2 in game, 3 in Studio
    pub place: Option<u64>,
    pub location: String,
    /// Server id, for the Join button (only with the cookie)
    #[serde(default)]
    pub game_id: Option<String>,
    #[serde(default)]
    pub universe: Option<u64>,
}

/// Last known state. `None` = never loaded, so the first load makes no events.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Snap {
    pub name: Option<String>,
    pub display: Option<String>,
    pub bio: Option<String>,
    pub banned: Option<bool>,
    pub friends: Option<BTreeMap<u64, FriendSeen>>,
    pub followers: Option<u64>,
    pub followings: Option<u64>,
    /// Who follows them / who they follow (skipped for very big accounts)
    pub follower_list: Option<BTreeMap<u64, FriendSeen>>,
    pub following_list: Option<BTreeMap<u64, FriendSeen>>,
    pub groups: Option<BTreeMap<u64, GroupSnap>>,
    pub avatar: Option<BTreeSet<u64>>,
    pub badges: Option<BTreeSet<u64>>,
    pub presence: Option<Pres>,
    pub presence_checked: Option<i64>,
    /// Last time friends were checked for bans / Roblox staff
    pub ban_checked: Option<i64>,
    pub admin_checked: Option<i64>,
    /// When the Roblox account was made
    pub created: Option<i64>,
    /// Limited items they own, by user asset id
    pub limiteds: Option<BTreeMap<u64, TradeItem>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Person {
    pub id: u64,
    pub name: String,
    pub display: String,
    #[serde(default)]
    pub me: bool,
    #[serde(default)]
    pub watch: Watch,
    #[serde(default = "yes")]
    pub notify: bool,
    pub added: i64,
    #[serde(default)]
    pub last_check: Option<i64>,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub snap: Snap,
    /// Last headshot URL; the picture itself is in data_dir/heads/<id>.png
    #[serde(default)]
    pub headshot_url: Option<String>,
    /// Checked in the background but not listed in People (your account, found automatically)
    #[serde(default)]
    pub hidden: bool,
}

impl Person {
    pub fn new(id: u64, name: String, display: String) -> Self {
        Person { id, name, display, me: false, watch: Watch::default(), notify: true, added: now(), last_check: None, last_error: None, snap: Snap::default(), headshot_url: None, hidden: false }
    }
    pub fn label(&self) -> String {
        if self.display.is_empty() || self.display == self.name {
            self.name.clone()
        } else {
            self.display.clone()
        }
    }
}

// ── Trading ────────────────────────────────────────────────────

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TradeItem {
    pub uaid: u64,
    pub asset_id: u64,
    pub name: String,
    /// Recent average price
    pub rap: u64,
    pub serial: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TradeOffer {
    pub robux: u64,
    pub items: Vec<TradeItem>,
}

impl TradeOffer {
    pub fn rap(&self) -> u64 {
        self.items.iter().map(|i| i.rap).sum()
    }
    pub fn summary(&self) -> String {
        let mut parts: Vec<String> = self.items.iter().take(4).map(|i| i.name.clone()).collect();
        if self.items.len() > 4 {
            parts.push(format!("{} more", self.items.len() - 4));
        }
        if self.robux > 0 {
            parts.push(format!("R$ {}", num(self.robux)));
        }
        if parts.is_empty() {
            "nothing".into()
        } else {
            format!("{} (RAP {})", parts.join(", "), num(self.rap()))
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Trade {
    pub id: u64,
    /// Inbound, Outbound, Completed or Inactive
    pub boxed: String,
    pub partner_id: u64,
    pub partner: String,
    pub created: i64,
    pub expiration: Option<i64>,
    pub status: String,
    /// What you give / what you get
    pub give: Option<TradeOffer>,
    pub get: Option<TradeOffer>,
    pub first_seen: i64,
    pub updated: i64,
}

/// Rolimons item info (value, demand, trend, flags)
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RoliItem {
    pub name: String,
    pub acronym: String,
    pub rap: i64,
    /// -1 = not valued
    pub value: i64,
    /// value if valued, otherwise RAP
    pub default_value: i64,
    /// -1 none, 0 terrible, 1 low, 2 normal, 3 high, 4 amazing
    pub demand: i64,
    /// -1 none, 0 lowering, 1 unstable, 2 stable, 3 raising, 4 fluctuating
    pub trend: i64,
    pub projected: bool,
    pub hyped: bool,
    pub rare: bool,
}

impl RoliItem {
    pub fn demand_label(&self) -> &'static str {
        match self.demand {
            0 => "Terrible",
            1 => "Low",
            2 => "Normal",
            3 => "High",
            4 => "Amazing",
            _ => "Not set",
        }
    }
    pub fn trend_label(&self) -> &'static str {
        match self.trend {
            0 => "Lowering",
            1 => "Unstable",
            2 => "Stable",
            3 => "Raising",
            4 => "Fluctuating",
            _ => "Not set",
        }
    }
}

/// One point of someone's inventory worth over time
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ValPoint {
    pub t: i64,
    pub rap: u64,
    pub value: u64,
    pub count: u32,
}

/// Bio + join date for any Roblox user (loaded when you open their info)
#[derive(Clone, Debug, Default)]
pub struct UserCard {
    pub name: String,
    pub display: String,
    pub bio: String,
    pub created: Option<i64>,
    pub banned: bool,
    pub friends: Option<u64>,
    pub followers: Option<u64>,
    pub following: Option<u64>,
    /// Headshot saved to heads\\<id>.png
    pub has_head: bool,
    pub error: Option<String>,
}

pub fn icon_path(asset: u64) -> PathBuf {
    let dir = data_dir().join("items");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("{asset}.png"))
}

/// One item from someone's full inventory
#[derive(Clone, Debug, Default)]
pub struct InvItem {
    pub asset_id: u64,
    pub name: String,
    pub asset_type: u32,
    pub created: Option<i64>,
}

/// A full inventory being loaded for the Inventory tab (dropped when you leave it)
#[derive(Clone, Debug)]
pub enum InvLoad {
    Loading(usize),
    Ready(Vec<InvItem>),
    Private,
    Failed(String),
}

/// A saved outfit (costume) someone made on Roblox
#[derive(Clone, Debug, Default)]
pub struct Outfit {
    pub id: u64,
    pub name: String,
}

pub fn outfit_path(id: u64) -> PathBuf {
    let dir = data_dir().join("avatars").join("outfits");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("{id}.png"))
}

/// Avatar pictures Watchtower saved each time someone's look changed
pub fn avatar_hist_path(id: u64, t: i64) -> PathBuf {
    let dir = data_dir().join("avatars").join("history");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("{id}_{t}.png"))
}

pub fn avatar_path(id: u64) -> PathBuf {
    let dir = data_dir().join("avatars");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("{id}.png"))
}

/// Roblox's own sales history for one limited
#[derive(Clone, Debug, Default)]
pub struct ItemHist {
    pub prices: Vec<(i64, f64)>,
    pub volume: Vec<(i64, f64)>,
    pub sales: u64,
    pub stock: Option<u64>,
    pub remaining: Option<u64>,
    pub original: Option<u64>,
    pub rap: u64,
    pub error: Option<String>,
}

/// RAP / value / count of someone's limiteds (value falls back to RAP when Rolimons has none)
pub fn inv_totals(items: &BTreeMap<u64, TradeItem>, roli: &HashMap<u64, RoliItem>) -> (u64, u64, usize) {
    let mut rap = 0;
    let mut value = 0;
    for i in items.values() {
        rap += i.rap;
        value += roli.get(&i.asset_id).map(|r| r.default_value.max(0) as u64).unwrap_or(i.rap);
    }
    (rap, value, items.len())
}

/// Short version of a long event text (None when it's already short).
/// Avatar changes become a count ("put on 23 items, took off 4 items"); anything else is cut off.
pub fn short_text(text: &str) -> Option<String> {
    if text.chars().count() <= 170 {
        return None;
    }
    if let Some(rest) = text.strip_prefix("Avatar changed: ") {
        let parts: Vec<String> = rest
            .split("; ")
            .filter_map(|p| {
                let (verb, list) = if let Some(l) = p.strip_prefix("put on ") { ("put on", l) } else if let Some(l) = p.strip_prefix("took off ") { ("took off", l) } else { return None };
                let n = list.split(", ").filter(|x| !x.trim().is_empty()).count();
                Some(format!("{verb} {n} item{}", if n == 1 { "" } else { "s" }))
            })
            .collect();
        if !parts.is_empty() {
            return Some(format!("Avatar changed: {}", parts.join(", ")));
        }
    }
    let cut: String = text.chars().take(150).collect();
    Some(format!("{}…", cut.trim_end()))
}

/// 12345 → "12,345"
pub fn num(v: u64) -> String {
    let s = v.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UserFlags {
    pub banned: bool,
    pub deleted: bool,
    /// Listed by Roblox as an inactive friend
    pub inactive: bool,
    pub verified: bool,
    pub admin: bool,
}

// ── Discord (ready for the Vencord bridge, not connected) ──────

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiscordWatch {
    pub id: String,
    pub label: String,
    #[serde(default = "yes")]
    pub friend_removed: bool,
    #[serde(default = "yes")]
    pub name_change: bool,
    /// Notify on their status, activity and voice changes
    #[serde(default = "yes")]
    pub status_alerts: bool,
}

/// What Discord currently shows for someone (kept for "last seen")
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DcLive {
    pub username: String,
    pub display: String,
    pub status: String,
    pub devices: Vec<String>,
    pub activities: Vec<String>,
    pub voice: Option<String>,
    /// In voice: "mute", "deaf", "video", "stream"
    pub vflags: Vec<String>,
    pub updated: i64,
    /// When they last went offline
    pub last_online: Option<i64>,
}

// ── Your own account (Me tab) ──────────────────────────────────

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FriendReq {
    pub name: String,
    pub display: String,
    pub sent: Option<i64>,
    pub first_seen: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionInfo {
    pub device: String,
    pub location: String,
    pub ip: String,
    pub last: Option<i64>,
    pub current: bool,
    pub first_seen: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Tx {
    pub id: u64,
    /// "Sale" or "Purchase"
    pub kind: String,
    pub created: Option<i64>,
    pub pending: bool,
    pub agent_id: u64,
    pub agent_type: String,
    pub agent_name: String,
    pub item_id: u64,
    pub item_name: String,
    pub item_type: String,
    /// Always positive; the kind says which way it went
    pub amount: i64,
}

/// Everything about your own account that isn't part of a tracked person
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MeData {
    /// Incoming friend requests (None = never loaded, so the first load makes no events)
    pub requests: Option<BTreeMap<u64, FriendReq>>,
    /// Logged-in devices by session key
    pub sessions: Option<BTreeMap<String, SessionInfo>>,
    pub sessions_err: Option<String>,
    pub robux: Option<u64>,
    /// (time, balance): a point each time it changes
    pub robux_hist: Vec<(i64, u64)>,
    pub tx: BTreeMap<u64, Tx>,
    pub tx_seeded: bool,
    pub tx_checked: Option<i64>,
    pub tx_err: Option<String>,
    pub past_names: Vec<String>,
    pub names_checked: Option<i64>,
    /// (time, followers, following) for your graph
    pub follow_hist: Vec<(i64, u64, u64)>,
    pub chats_checked: Option<i64>,
    pub chats_err: Option<String>,
    pub requests_err: Option<String>,
    pub robux_err: Option<String>,
}

/// One saved Roblox chat (archived on this PC in chats.json)
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatConv {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub participants: Vec<u64>,
    pub users: BTreeMap<u64, (String, String)>,
    pub updated: Option<i64>,
    pub preview: String,
    /// Oldest first
    pub messages: Vec<ChatMsg>,
    /// Cursor for older messages still to fetch: None = not started, Some("") = got everything
    pub back_cursor: Option<String>,
}

impl ChatConv {
    /// Group name, or the other people's names
    pub fn title(&self, me: u64) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        let others: Vec<String> = self
            .participants
            .iter()
            .filter(|p| **p != me)
            .map(|p| match self.users.get(p) {
                Some((n, d)) if !d.is_empty() && d != n => format!("{d} (@{n})"),
                Some((n, _)) if !n.is_empty() => format!("@{n}"),
                _ => format!("user {p}"),
            })
            .collect();
        if others.is_empty() {
            "Chat".into()
        } else {
            others.join(", ")
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatMsg {
    pub id: String,
    pub sender: u64,
    pub text: String,
    pub at: Option<i64>,
    pub deleted: bool,
}

pub fn load_chats() -> BTreeMap<String, ChatConv> {
    std::fs::read_to_string(data_dir().join("chats.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save_chats(c: &BTreeMap<String, ChatConv>) {
    if let Ok(j) = serde_json::to_string(c) {
        let tmp = data_dir().join("chats.json.tmp");
        if std::fs::write(&tmp, j).is_ok() {
            let _ = std::fs::rename(&tmp, data_dir().join("chats.json"));
        }
    }
}

// ── Settings and saved state ───────────────────────────────────

fn yes() -> bool {
    true
}
fn default_cats() -> BTreeSet<Cat> {
    Cat::ALL.into_iter().filter(|c| *c != Cat::System).collect()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub interval_secs: u64,
    pub notify: bool,
    pub sound: bool,
    pub notify_cats: BTreeSet<Cat>,
    pub keep_running: bool,
    pub autostart: bool,
    /// Roblox cookie, encrypted with the Windows account (hex)
    pub cookie_enc: Option<String>,
    pub dc_bridge_port: u16,
    pub dc_bridge_enabled: bool,
    /// Track status of all friends (true) or only the watch list
    pub dc_all_friends: bool,
    pub dc_requests: bool,
    pub dc_server_removed: bool,
    pub dc_group_removed: bool,
    /// Theme key ("vines", "midnight", "ember", "amethyst", "void")
    pub theme: String,
    /// Date and clock-time colours (RGB)
    pub date_color: [u8; 3],
    pub time_color: [u8; 3],
    /// Left navigation folded down to icons
    pub nav_collapsed: bool,
    /// Light version of the theme
    pub light: bool,
    /// UI size in percent (80, 90, 100, 110, 125, 150)
    pub ui_scale: u16,
    /// People list shows pictures and status only
    pub people_compact: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Settings {
            interval_secs: 60,
            notify: true,
            sound: true,
            notify_cats: default_cats(),
            keep_running: true,
            autostart: false,
            cookie_enc: None,
            dc_bridge_port: 37421,
            dc_bridge_enabled: true,
            dc_all_friends: true,
            dc_requests: true,
            dc_server_removed: true,
            dc_group_removed: true,
            theme: "vines".into(),
            date_color: [0xC8, 0xAC, 0x92],
            time_color: [0x9C, 0xC2, 0xC9],
            nav_collapsed: false,
            light: false,
            ui_scale: 100,
            people_compact: false,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub settings: Settings,
    pub people: Vec<Person>,
    pub discord: Vec<DiscordWatch>,
    /// Roblox user id → (username, display name)
    pub names: HashMap<u64, (String, String)>,
    /// Roblox asset id → item name
    pub assets: HashMap<u64, String>,
    /// Universe id → game name
    pub games: HashMap<u64, String>,
    /// Discord user id → live status
    pub dc_live: HashMap<String, DcLive>,
    /// Your Roblox trades (needs the cookie)
    pub trades: BTreeMap<u64, Trade>,
    /// Discord id → Roblox id (who's who), and how sure we are
    pub links: HashMap<String, u64>,
    /// Discord ids that were linked automatically
    pub link_auto: BTreeSet<String>,
    /// "discordId|robloxId" → matching start/stop moments (game name match counts extra)
    pub link_scores: HashMap<String, u32>,
    /// Pairs you unlinked, never auto-linked again
    pub link_blocked: BTreeSet<String>,
    /// Unread counters: tab → last event id seen, person → last event id seen
    pub seen_tabs: HashMap<String, u64>,
    pub seen_people: HashMap<u64, u64>,
    /// Person id → times their avatar picture was saved (files in avatars\\history)
    pub avatar_hist: HashMap<u64, Vec<i64>>,
    /// Person id → inventory worth over time (for the graphs)
    pub value_hist: HashMap<u64, Vec<ValPoint>>,
    pub trades_seeded: bool,
    /// Pills for any Roblox user we've seen (banned, admin, ...)
    pub flags: HashMap<u64, UserFlags>,
    /// Your own account (Me tab)
    pub me: MeData,
    /// "Your account" notifications switched on once for people who had settings before it existed
    pub me_cat_seeded: bool,
    /// Old follow events got their wording fixed (done once)
    pub follow_text_fixed: bool,
    pub next_event_id: u64,
}

impl State {
    pub fn who(&self, id: u64) -> String {
        who(&self.names, id)
    }
}

pub fn who(names: &HashMap<u64, (String, String)>, id: u64) -> String {
    match names.get(&id) {
        Some((n, d)) if !d.is_empty() && d != n => format!("{d} (@{n})"),
        Some((n, _)) => format!("@{n}"),
        None => format!("user {id}"),
    }
}

/// Everything the window and the background checker share
pub struct Shared {
    pub state: State,
    pub events: Vec<Event>,
    pub checking: bool,
    pub status: String,
    pub last_cycle: Option<i64>,
    pub next_cycle: Option<i64>,
    pub add_msg: Option<String>,
    /// Vencord bridge: last time the plugin talked to us, and what it said
    pub bridge_last: Option<i64>,
    pub bridge_info: String,
    /// Rolimons values (refreshed every 15 min, cached in rolimons.json)
    pub roli: HashMap<u64, RoliItem>,
    pub roli_updated: Option<i64>,
    /// Item sales history, loaded when you open an item
    pub item_hist: HashMap<u64, ItemHist>,
    pub user_cards: HashMap<u64, UserCard>,
    /// Bumped when new item icons land on disk
    pub icons_version: u64,
    /// Item icons the window wants (fetched by the icon thread), and ones that failed
    pub icon_want: BTreeSet<u64>,
    pub icon_failed: BTreeSet<u64>,
    /// Full-body avatar renders: user id → version (bumped when the file changes)
    pub avatar_ver: HashMap<u64, u64>,
    /// Saved outfits per person (None while loading), and each outfit's items
    pub outfits: HashMap<u64, Option<Result<Vec<Outfit>, String>>>,
    pub outfit_items: HashMap<u64, Vec<(u64, String)>>,
    /// "Retrying in x s" message per person while the outfit list waits out a 429
    pub outfit_note: HashMap<u64, String>,
    /// Your Roblox chats, archived on this PC (chats.json)
    pub chats: BTreeMap<String, ChatConv>,
    /// Groups tab: group id → (member count, verified); people already loaded; bumped when icons land
    pub group_info: HashMap<u64, (Option<u64>, bool)>,
    pub group_req: BTreeSet<u64>,
    pub groups_ver: u64,
    /// Bio check result for "which account is yours" (ok?, message)
    pub verify_msg: Option<(bool, String)>,
    /// So background threads can wake the window up instead of it redrawing all the time
    pub ctx: Option<eframe::egui::Context>,
}

impl Shared {
    pub fn load() -> Self {
        let state: State = std::fs::read_to_string(data_dir().join("state.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let mut events = Vec::new();
        if let Ok(f) = std::fs::File::open(data_dir().join("events.jsonl")) {
            for line in std::io::BufReader::new(f).lines().map_while(Result::ok) {
                if let Ok(e) = serde_json::from_str::<Event>(&line) {
                    events.push(e);
                }
            }
        }
        let mut state = state;
        // Old follow events said "Unfollowed them: X" / "Stopped following X" (unclear who did it)
        if !state.follow_text_fixed {
            let me = state.people.iter().find(|p| p.me).map(|p| p.id);
            let mut fixed = false;
            for e in events.iter_mut() {
                let (obj, subj) = if Some(e.person_id) == me { ("you".to_string(), "You".to_string()) } else { (e.person.clone(), e.person.clone()) };
                let new = match e.kind {
                    Kind::FollowerAdded => e.text.strip_prefix("New follower: ").map(|x| format!("{x} started following {obj}")),
                    Kind::FollowerRemoved => e.text.strip_prefix("Unfollowed them: ").map(|x| format!("{x} unfollowed {obj}")),
                    Kind::FollowingAdded => e.text.strip_prefix("Started following ").map(|x| format!("{subj} started following {x}")),
                    Kind::FollowingRemoved => e.text.strip_prefix("Stopped following ").map(|x| format!("{subj} unfollowed {x}")),
                    _ => None,
                };
                if let Some(n) = new {
                    e.text = n;
                    fixed = true;
                }
            }
            if fixed {
                let body: String = events.iter().filter_map(|e| serde_json::to_string(e).ok()).map(|l| l + "\n").collect();
                let _ = std::fs::write(data_dir().join("events.jsonl"), body);
            }
            state.follow_text_fixed = true;
        }
        if !state.me_cat_seeded {
            state.settings.notify_cats.insert(Cat::Me);
            state.me_cat_seeded = true;
        }
        let roli: HashMap<u64, RoliItem> = std::fs::read_to_string(data_dir().join("rolimons.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Shared { state, events, checking: false, status: String::new(), last_cycle: None, next_cycle: None, add_msg: None, bridge_last: None, bridge_info: String::new(), roli, roli_updated: None, item_hist: HashMap::new(), user_cards: HashMap::new(), icons_version: 0, icon_want: BTreeSet::new(), icon_failed: BTreeSet::new(), avatar_ver: HashMap::new(), outfits: HashMap::new(), outfit_items: HashMap::new(), outfit_note: HashMap::new(), chats: load_chats(), group_info: HashMap::new(), group_req: BTreeSet::new(), groups_ver: 0, verify_msg: None, ctx: None }
    }

    /// Adds an event to memory and to events.jsonl
    pub fn push_event(&mut self, mut e: Event) -> Event {
        self.state.next_event_id += 1;
        e.id = self.state.next_event_id;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(data_dir().join("events.jsonl")) {
            if let Ok(line) = serde_json::to_string(&e) {
                let _ = writeln!(f, "{line}");
            }
        }
        self.events.push(e.clone());
        self.correlate(&e);
        self.repaint();
        e
    }

    /// Wakes the window (it only redraws by itself every few seconds)
    pub fn repaint(&self) {
        if let Some(c) = &self.ctx {
            c.request_repaint();
        }
    }

    // ── Discord ↔ Roblox auto-linking ──────────────────────────

    /// Links a Discord account to a Roblox person (one to one)
    pub fn link(&mut self, dc: &str, rb: u64, auto: bool) {
        self.state.links.retain(|d, r| d != dc && *r != rb);
        self.state.links.insert(dc.to_string(), rb);
        self.state.link_blocked.remove(&format!("{dc}|{rb}"));
        if auto {
            self.state.link_auto.insert(dc.to_string());
        } else {
            self.state.link_auto.remove(dc);
        }
    }

    pub fn unlink(&mut self, dc: &str) {
        if let Some(rb) = self.state.links.remove(dc) {
            self.state.link_blocked.insert(format!("{dc}|{rb}"));
        }
        self.state.link_auto.remove(dc);
    }

    /// When a Roblox game starts/stops on both sides within 2.5 min, that pair gets a point
    fn correlate(&mut self, e: &Event) {
        let Some((is_start, game)) = roblox_play(e) else { return };
        let mut hits = Vec::new();
        for o in self.events.iter().rev().take(500) {
            if e.at - o.at > 150 {
                break;
            }
            if o.source == e.source || (o.at - e.at).abs() > 150 {
                continue;
            }
            let Some((os, og)) = roblox_play(o) else { continue };
            if os != is_start {
                continue;
            }
            let (dc, rb) = if e.source == Source::Discord { (e.person_id.to_string(), o.person_id) } else { (o.person_id.to_string(), e.person_id) };
            let same_game = matches!((&game, &og), (Some(a), Some(b)) if a == b);
            hits.push((dc, rb, if same_game { 3 } else { 1 }));
        }
        for (dc, rb, pts) in hits {
            *self.state.link_scores.entry(format!("{dc}|{rb}")).or_default() += pts;
            self.try_autolink(&dc);
        }
    }

    fn try_autolink(&mut self, dc: &str) {
        if self.state.links.contains_key(dc) {
            return;
        }
        let mut cands: Vec<(u64, u32)> = self
            .state
            .link_scores
            .iter()
            .filter_map(|(k, v)| {
                let (d, r) = k.split_once('|')?;
                (d == dc).then(|| (r.parse().ok(), *v)).and_then(|(r, v)| Some((r?, v)))
            })
            .filter(|(r, _)| !self.state.link_blocked.contains(&format!("{dc}|{r}")) && !self.state.links.values().any(|x| x == r))
            .collect();
        cands.sort_by(|a, b| b.1.cmp(&a.1));
        let Some(&(rb, best)) = cands.first() else { return };
        let second = cands.get(1).map(|c| c.1).unwrap_or(0);
        if best >= 3 && best >= second * 2 {
            self.link(dc, rb, true);
            let dc_name = self.state.dc_live.get(dc).map(|l| format!("@{}", l.username)).unwrap_or_else(|| dc.to_string());
            let rb_name = self.state.people.iter().find(|p| p.id == rb).map(|p| p.label()).unwrap_or_else(|| rb.to_string());
            self.push_event(Event {
                id: 0,
                at: now(),
                after: None,
                exact: None,
                source: Source::Discord,
                person_id: dc.parse().unwrap_or(0),
                person: dc_name.clone(),
                kind: Kind::Tracking,
                text: format!("Linked automatically: Discord {dc_name} is Roblox {rb_name} (their Roblox games started and stopped at the same times {best} times)"),
                link: None,
            });
        }
    }
}

/// Is this a "started/stopped playing Roblox" moment? → (started, game name)
pub fn roblox_play(e: &Event) -> Option<(bool, Option<String>)> {
    let t = e.text.to_lowercase();
    match (e.source, e.kind) {
        (Source::Roblox, Kind::InGame) => Some((true, t.strip_prefix("playing ").map(|g| g.trim().to_string()))),
        (Source::Roblox, Kind::Offline | Kind::Online) if t.starts_with("left the game") => Some((false, None)),
        (Source::Discord, Kind::DcActivity) => {
            if t.starts_with("started playing roblox") || t.starts_with("now playing roblox") {
                Some((true, t.split_once("roblox: ").map(|(_, g)| g.trim().to_string())))
            } else if t.starts_with("stopped playing roblox") {
                Some((false, None))
            } else {
                None
            }
        }
        _ => None,
    }
}

impl Shared {
    /// Best unlinked Roblox guess for a Discord account: (roblox id, score, same name?)
    pub fn link_guess(&self, dc: &str) -> Option<(u64, u32, bool)> {
        let live = self.state.dc_live.get(dc);
        let mut best: Option<(u64, u32, bool)> = None;
        for p in &self.state.people {
            if self.state.links.values().any(|r| *r == p.id) || self.state.link_blocked.contains(&format!("{dc}|{}", p.id)) {
                continue;
            }
            let score = self.state.link_scores.get(&format!("{dc}|{}", p.id)).copied().unwrap_or(0);
            let same_name = live.is_some_and(|l| {
                let names = [l.username.to_lowercase(), l.display.to_lowercase()];
                names.iter().any(|n| !n.is_empty() && (*n == p.name.to_lowercase() || *n == p.display.to_lowercase()))
            });
            let rank = score + if same_name { 2 } else { 0 };
            if rank > 0 && best.is_none_or(|b| rank > b.1 + if b.2 { 2 } else { 0 }) {
                best = Some((p.id, score, same_name));
            }
        }
        best
    }
}

// ── Files ──────────────────────────────────────────────────────

pub fn data_dir() -> PathBuf {
    static MOVED: std::sync::Once = std::sync::Once::new();
    let base = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."));
    let dir = base.join("Watchtower");
    // The app used to be called Watchtower: move its folder over the first time
    MOVED.call_once(|| {
        let old = base.join(OLD_DIR_NAME);
        if !dir.exists() && old.exists() {
            let _ = std::fs::rename(&old, &dir);
        }
    });
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Data folder name before the rename to Watchtower
const OLD_DIR_NAME: &str = concat!("global", "_notifyer");

pub fn group_icon_path(id: u64) -> PathBuf {
    let dir = data_dir().join("groups");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("{id}.png"))
}

pub fn head_path(id: u64) -> PathBuf {
    let dir = data_dir().join("heads");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("{id}.png"))
}

pub fn save_state(state: &State) {
    let dir = data_dir();
    if let Ok(json) = serde_json::to_string_pretty(state) {
        let tmp = dir.join("state.json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, dir.join("state.json"));
        }
    }
}

pub fn export_csv(events: &[Event]) -> Option<PathBuf> {
    fn q(s: &str) -> String {
        format!("\"{}\"", s.replace('"', "\"\""))
    }
    let mut out = String::from("date,time,person,source,category,event,happened_after,exact_time\n");
    for e in events {
        let t = local(e.shown_time());
        out.push_str(&format!(
            "{},{},{},{:?},{},{},{},{}\n",
            t.format("%Y-%m-%d"),
            t.format("%H:%M:%S"),
            q(&e.person),
            e.source,
            q(e.kind.cat().label()),
            q(&e.text),
            e.after.map(fmt_full).map(|s| q(&s)).unwrap_or_default(),
            if e.exact.is_some() { "yes" } else { "no" }
        ));
    }
    let path = data_dir().join("history.csv");
    std::fs::write(&path, out).ok()?;
    Some(path)
}

// ── Time ───────────────────────────────────────────────────────

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
pub fn local(ts: i64) -> chrono::DateTime<chrono::Local> {
    chrono::Local.timestamp_opt(ts, 0).single().unwrap_or_else(chrono::Local::now)
}
pub fn fmt_time(ts: i64) -> String {
    local(ts).format("%H:%M:%S").to_string()
}
pub fn fmt_full(ts: i64) -> String {
    local(ts).format("%a %-d %b %Y, %H:%M:%S").to_string()
}
pub fn fmt_date(ts: i64) -> String {
    local(ts).format("%a %-d %b %Y").to_string()
}
pub fn fmt_day(ts: i64) -> String {
    local(ts).format("%A %-d %B %Y").to_string()
}
