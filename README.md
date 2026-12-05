<p align="center">
  <img src="assets/icon.png" width="128" alt="Watchtower icon">
</p>

<h1 align="center">Watchtower</h1>

Personal Windows app that watches Roblox and Discord accounts and sends a Windows notification when something changes. Built with Rust and egui. Everything it saves stays on your PC.

> Personal project, not affiliated with Roblox or Discord. Some features use Roblox endpoints that aren't public and can change or stop working at any time.

## What it does

**Timeline**
Every change from both platforms in one list, newest first, with exact dates and times. Search, plus a Filters dropdown (who, when, which kinds of events).

**Me** (your own account)
- Friend history, follower changes with a graph, friend requests, past usernames
- Your Roblox app and website chats, saved locally (deleted messages stay readable)
- Discord: who removed you, servers and group DMs you got kicked from
- Security: logged-in devices, with a notification for every new login
- Robux: balance graph, sales and purchases

**Roblox people**
Per person: friends, followers, following, groups, avatar (current look, saved outfits, history of past looks), badges, online status and game, inventory with Rolimons values and RAP graphs, bans.

**Trading**
Inbound, outbound, completed and inactive trades with item values and a win/lose verdict.

**Discord**
Live status, games, music and voice for your friends (through the Vencord plugin, see below), and links between Discord and Roblox accounts.

**Look**
9 themes (Vines, Midnight, Ember, Amethyst, Arctic, Void, SimpleUX, Windows XP, Terminal), each with a dark and a light version. Custom title bar, foldable sidebar, UI size setting.

## Building

You need Windows and [Rust](https://rustup.rs).

```
cargo run --release
```

The finished exe ends up in `target\release\watchtower.exe`.

## Setup

1. Start the app and add people in **People** (username, user ID or profile link).
2. Optional: add your Roblox cookie in **Settings → Roblox**. It unlocks game names, trades and the Me tab, and your own account is found by itself. Without a cookie you can still prove which account is yours with a bio check in the Me tab.
3. Optional: set up the Discord plugin (below).

### Discord plugin

Discord data comes from **GlobalNotifyerBridge**, a Vencord user plugin that runs inside your own Discord app and sends events to Watchtower on `127.0.0.1:37421`. Watchtower never logs in to Discord itself.

1. Build Vencord from source and put the plugin folder in `src\userplugins\globalNotifyerBridge`.
2. Run these one at a time in the Vencord folder:
   ```
   pnpm build
   ```
   ```
   pnpm inject
   ```
3. Restart Discord and turn the plugin on in Vencord's settings.

Client mods are against Discord's terms, so use this at your own risk.

## Your data

Everything lives in `%APPDATA%\Watchtower`:

| File | What's in it |
|---|---|
| `state.json` | Settings, tracked people, last known state |
| `events.jsonl` | Full event history, one event per line |
| `chats.json` | Your saved Roblox chats |
| `rolimons.json` | Cached item values |
| `heads`, `items`, `avatars`, `groups` | Downloaded pictures |
| `crash.log` | Errors, if the app ever crashes |

**About the cookie:** it's encrypted with your Windows login (DPAPI), stored only in `state.json`, and only ever sent to roblox.com. The app talks to roblox.com, rolimons.com and the Discord plugin on your own PC, nothing else. The cookie gives full access to your Roblox account, so never paste it anywhere you don't trust.

## Project layout

| File | What it does |
|---|---|
| `src/main.rs` | Window, tabs and most of the UI |
| `src/me_tab.rs` | The Me tab |
| `src/theme.rs` | Themes, gradients, glows, loading shimmer |
| `src/icons.rs` | Hand-drawn vector icons |
| `src/worker.rs` | Background checks, change detection, notifications |
| `src/roblox.rs` | Roblox and Rolimons API calls |
| `src/bridge.rs` | Local server the Discord plugin talks to |
| `src/model.rs` | Data types, saving and loading |
| `src/sys.rs` | Windows notifications, cookie encryption, autostart |
