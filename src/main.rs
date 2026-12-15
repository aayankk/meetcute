use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, Query, State,
    },
    http::HeaderMap,
    response::{Html, IntoResponse},
    routing::get,
    Router,
};
use futures_util::{SinkExt, StreamExt};
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

const MAX_USERS: usize = 10;
const MIN_MESSAGES_TO_SKIP: u32 = 10;
const IDLE_BEFORE_SKIP: Duration = Duration::from_secs(5);
// The only emojis allowed as reactions (a fixed list keeps the server check tiny).
const REACTIONS: [&str; 6] = ["\u{2764}\u{FE0F}", "\u{1F602}", "\u{1F62E}", "\u{1F525}", "\u{1F44D}", "\u{1F622}"];
const MIN_MESSAGES_FOR_SOCIALS: u32 = 50;
const MAX_SOCIAL_LEN: usize = 100;

struct User {
    tx: UnboundedSender<String>,
    partner: Option<u64>,
    count: u32,
    last_active: Instant,
    place: String,
    // true when the stranger asked for an emoji-only reply to their last message
    must_emoji: bool,
    device: String,
}

#[derive(Default)]
struct Lobby {
    users: HashMap<u64, User>,
    waiting: Option<u64>,
    next_id: u64,
}

type Shared = Arc<Mutex<Lobby>>;

#[tokio::main]
async fn main() {
    let state = Shared::default();
    let app = Router::new()
        .route("/", get(index))
        .route("/ws", get(ws_handler))
        .with_state(state);
    let port = std::env::var("PORT").unwrap_or("3000".to_string());
    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{port}")).await.unwrap();
    println!("MeetCute running on http://localhost:{port}");
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
        .await
        .unwrap();
}

// Puts the Cloudflare Turnstile site key into the page. With no key set, the check is off.
async fn index() -> Html<String> {
    let site_key = std::env::var("TURNSTILE_SITE_KEY").unwrap_or_default();
    Html(include_str!("../static/index.html").replace("__TURNSTILE_SITE_KEY__", &site_key))
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(params): Query<HashMap<String, String>>,
    State(state): State<Shared>,
) -> impl IntoResponse {
    let ip = headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|list| list.split(',').next())
        .map(|first| first.trim().to_string())
        .unwrap_or(addr.ip().to_string());
    let token = params.get("token").cloned().unwrap_or_default();
    // The browser's UTC offset in minutes (east is positive), used to spot a VPN
    let tz: Option<i64> = params.get("tz").and_then(|t| t.parse().ok());
    // A random id the browser keeps in localStorage: one connection per device
    let device: String = params
        .get("device")
        .map(|d| d.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(64).collect())
        .unwrap_or_default();
    ws.on_upgrade(move |socket| handle_socket(socket, ip, token, tz, device, state))
}

// Asks Cloudflare whether this browser passed the Turnstile check, from this IP.
// Returns true when TURNSTILE_SECRET is not set (local testing).
async fn turnstile_ok(token: &str, ip: &str) -> bool {
    let Ok(secret) = std::env::var("TURNSTILE_SECRET") else { return true };
    if token.is_empty() {
        return false;
    }
    let url = std::env::var("TURNSTILE_VERIFY_URL")
        .unwrap_or("https://challenges.cloudflare.com/turnstile/v0/siteverify".to_string());
    let form = [("secret", secret.as_str()), ("response", token), ("remoteip", ip)];
    let Ok(response) = reqwest::Client::new().post(url).form(&form).send().await else { return false };
    let Ok(answer) = response.json::<serde_json::Value>().await else { return false };
    answer["success"] == true
}

async fn lookup_place(ip: &str, tz: Option<i64>) -> String {
    let base = std::env::var("IP_LOOKUP_URL").unwrap_or("http://ip-api.com/json/".to_string());
    let url = format!("{base}{ip}?fields=status,country,countryCode,proxy,hosting,offset");
    let Ok(response) = reqwest::get(url).await else { return "??|Unknown|0".to_string() };
    let Ok(info) = response.json::<serde_json::Value>().await else { return "??|Unknown|0".to_string() };
    if info["status"] != "success" {
        return "??|Unknown|0".to_string();
    }
    // The IP's time zone is an hour or more away from the browser's clock: the IP is probably not where the person is
    let clock_mismatch = match (tz, info["offset"].as_i64()) {
        (Some(browser), Some(ip_secs)) => (browser - ip_secs / 60).abs() >= 60,
        _ => false,
    };
    let vpn = info["proxy"] == true || info["hosting"] == true || clock_mismatch;
    format!(
        "{}|{}|{}",
        info["countryCode"].as_str().unwrap_or("??"),
        info["country"].as_str().unwrap_or("Unknown"),
        if vpn { 1 } else { 0 }
    )
}

async fn handle_socket(mut socket: WebSocket, ip: String, token: String, tz: Option<i64>, device: String, state: Shared) {
    if !turnstile_ok(&token, &ip).await {
        let _ = socket.send(Message::Text("authfail".into())).await;
        println!("{ip} failed the Turnstile check");
        return;
    }
    let place = lookup_place(&ip, tz).await;
    let (mut sender, mut receiver) = socket.split();
    let (tx, mut rx) = unbounded_channel::<String>();

    let id = {
        let mut lobby = state.lock().unwrap();
        // One connection per device: a new tab on the same device takes over from the old one
        let old_tabs: Vec<u64> = if device.is_empty() {
            vec![]
        } else {
            lobby.users.iter().filter(|(_, u)| u.device == device).map(|(id, _)| *id).collect()
        };
        for old in old_tabs {
            send(&lobby, old, "replaced");
            leave(&mut lobby, old);
        }
        if lobby.users.len() >= MAX_USERS {
            None
        } else {
            lobby.next_id += 1;
            let id = lobby.next_id;
            lobby.users.insert(id, User { tx, partner: None, count: 0, last_active: Instant::now(), place: place.clone(), must_emoji: false, device: device.clone() });
            send(&lobby, id, &format!("you:{place}"));
            broadcast_online(&lobby);
            find_partner(&mut lobby, id);
            Some(id)
        }
    };
    let Some(id) = id else {
        let _ = sender.send(Message::Text("full".into())).await;
        return;
    };
    println!("user {id} joined from {ip} ({place})");

    let send_task = tokio::spawn(async move {
        while let Some(text) = rx.recv().await {
            if sender.send(Message::Text(text.into())).await.is_err() {
                break;
            }
        }
        // Reached when this tab was replaced by a newer one: hang up
        let _ = sender.close().await;
    });

    while let Some(Ok(Message::Text(text))) = receiver.next().await {
        let mut lobby = state.lock().unwrap();
        if !lobby.users.contains_key(&id) {
            break; // replaced by a newer tab
        }
        if text.as_str() == "skip" {
            skip(&mut lobby, id);
        } else if let Some(msg) = text.strip_prefix("msg:") {
            relay(&mut lobby, id, msg, false);
        } else if let Some(msg) = text.strip_prefix("emo:") {
            relay(&mut lobby, id, msg, true);
        } else if let Some(reaction) = text.strip_prefix("react:") {
            react(&mut lobby, id, reaction);
        } else if let Some(handle) = text.strip_prefix("social:") {
            share_social(&mut lobby, id, handle);
        }
    }

    send_task.abort();
    leave(&mut state.lock().unwrap(), id);
    println!("user {id} left");
}

fn send(lobby: &Lobby, id: u64, text: &str) {
    if let Some(user) = lobby.users.get(&id) {
        let _ = user.tx.send(text.to_string());
    }
}

fn broadcast_online(lobby: &Lobby) {
    let online = format!("online:{}", lobby.users.len());
    for id in lobby.users.keys() {
        send(lobby, *id, &online);
    }
}

fn find_partner(lobby: &mut Lobby, id: u64) {
    match lobby.waiting.take() {
        Some(other) if other != id => {
            for (me, them) in [(id, other), (other, id)] {
                let user = lobby.users.get_mut(&me).unwrap();
                user.partner = Some(them);
                user.count = 0;
                user.must_emoji = false;
                user.last_active = Instant::now();
                send(lobby, me, "paired");
                let their_place = lobby.users[&them].place.clone();
                send(lobby, me, &format!("stranger:{their_place}"));
            }
        }
        _ => {
            lobby.waiting = Some(id);
            send(lobby, id, "waiting");
        }
    }
}

// ask_emoji: the sender wants the stranger's next message to be emojis only
fn relay(lobby: &mut Lobby, id: u64, msg: &str, ask_emoji: bool) {
    let Some(partner) = lobby.users[&id].partner else { return };
    if lobby.users[&id].must_emoji && !is_emoji_only(msg) {
        send(lobby, id, "noemoji");
        return;
    }
    let me = lobby.users.get_mut(&id).unwrap();
    me.must_emoji = false;
    me.last_active = Instant::now();
    lobby.users.get_mut(&partner).unwrap().must_emoji = ask_emoji;
    let kind = if ask_emoji { "emo" } else { "msg" };
    send(lobby, partner, &format!("{kind}:{msg}"));
    bump_count(lobby, id, partner);
}

// "react:3:🔥" = put 🔥 on the stranger's 3rd message. Counts toward Skip like a message.
fn react(lobby: &mut Lobby, id: u64, reaction: &str) {
    let Some(partner) = lobby.users[&id].partner else { return };
    let Some((index, emoji)) = reaction.split_once(':') else { return };
    if index.parse::<u32>().is_err() || !REACTIONS.contains(&emoji) {
        return;
    }
    lobby.users.get_mut(&id).unwrap().last_active = Instant::now();
    send(lobby, partner, &format!("react:{index}:{emoji}"));
    bump_count(lobby, id, partner);
}

fn bump_count(lobby: &mut Lobby, id: u64, partner: u64) {
    for who in [id, partner] {
        lobby.users.get_mut(&who).unwrap().count += 1;
    }
    let count = lobby.users[&id].count;
    send(lobby, id, &format!("count:{count}"));
    send(lobby, partner, &format!("count:{count}"));
}

// true when the text has at least one emoji and nothing but emojis and spaces
fn is_emoji_only(text: &str) -> bool {
    let mut has_emoji = false;
    for c in text.chars() {
        match c as u32 {
            0x1F000..=0x1FFFF | 0x2600..=0x27BF | 0x2300..=0x23FF | 0x2B00..=0x2BFF
            | 0x2190..=0x21FF | 0x25A0..=0x25FF | 0x2900..=0x297F | 0x24C2 | 0x3030 | 0x303D | 0x3297 | 0x3299 | 0xA9 | 0xAE
            | 0x203C | 0x2049 | 0x2122 | 0x2139 => has_emoji = true,
            // joiners, variation selector, keycap, flag tags: glue parts of one emoji
            0x200D | 0xFE0F | 0x20E3 | 0xE0020..=0xE007F => {}
            _ if c.is_whitespace() => {}
            _ => return false,
        }
    }
    has_emoji
}

// Sharing socials unlocks once the chat has 50 messages (both people's messages count)
fn share_social(lobby: &mut Lobby, id: u64, handle: &str) {
    let Some(partner) = lobby.users[&id].partner else { return };
    if lobby.users[&id].count < MIN_MESSAGES_FOR_SOCIALS {
        send(lobby, id, "nosocial");
        return;
    }
    let handle: String = handle.trim().chars().take(MAX_SOCIAL_LEN).collect();
    if handle.is_empty() {
        return;
    }
    send(lobby, partner, &format!("social:{handle}"));
}

fn skip(lobby: &mut Lobby, id: u64) {
    let Some(partner) = lobby.users[&id].partner else { return };
    let enough_messages = lobby.users[&id].count >= MIN_MESSAGES_TO_SKIP;
    let partner_idle = lobby.users[&partner].last_active.elapsed() >= IDLE_BEFORE_SKIP;
    if !enough_messages && !partner_idle {
        send(lobby, id, "noskip");
        return;
    }
    for who in [id, partner] {
        lobby.users.get_mut(&who).unwrap().partner = None;
    }
    send(lobby, partner, "left");
    find_partner(lobby, partner);
    find_partner(lobby, id);
}

fn leave(lobby: &mut Lobby, id: u64) {
    let Some(user) = lobby.users.remove(&id) else { return }; // already removed when a newer tab took over
    if lobby.waiting == Some(id) {
        lobby.waiting = None;
    }
    broadcast_online(lobby);
    if let Some(partner) = user.partner {
        lobby.users.get_mut(&partner).unwrap().partner = None;
        send(lobby, partner, "left");
        find_partner(lobby, partner);
    }
}
