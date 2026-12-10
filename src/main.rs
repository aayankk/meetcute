use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, State,
    },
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
const IDLE_BEFORE_SKIP: Duration = Duration::from_millis(5700);

struct User {
    tx: UnboundedSender<String>,
    partner: Option<u64>,
    count: u32,
    last_active: Instant,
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

async fn index() -> Html<&'static str> {
    Html(include_str!("../static/index.html"))
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Shared>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, addr, state))
}

async fn handle_socket(socket: WebSocket, addr: SocketAddr, state: Shared) {
    let (mut sender, mut receiver) = socket.split();
    let (tx, mut rx) = unbounded_channel::<String>();

    let id = {
        let mut lobby = state.lock().unwrap();
        if lobby.users.len() >= MAX_USERS {
            None
        } else {
            lobby.next_id += 1;
            let id = lobby.next_id;
            lobby.users.insert(id, User { tx, partner: None, count: 0, last_active: Instant::now() });
            find_partner(&mut lobby, id);
            Some(id)
        }
    };
    let Some(id) = id else {
        let _ = sender.send(Message::Text("full".into())).await;
        return;
    };
    println!("user {id} joined from {}", addr.ip());

    let send_task = tokio::spawn(async move {
        while let Some(text) = rx.recv().await {
            if sender.send(Message::Text(text.into())).await.is_err() {
                break;
            }
        }
    });

    while let Some(Ok(Message::Text(text))) = receiver.next().await {
        let mut lobby = state.lock().unwrap();
        if text.as_str() == "skip" {
            skip(&mut lobby, id);
        } else if let Some(msg) = text.strip_prefix("msg:") {
            relay(&mut lobby, id, msg);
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

fn find_partner(lobby: &mut Lobby, id: u64) {
    match lobby.waiting.take() {
        Some(other) if other != id => {
            for (me, them) in [(id, other), (other, id)] {
                let user = lobby.users.get_mut(&me).unwrap();
                user.partner = Some(them);
                user.count = 0;
                user.last_active = Instant::now();
                send(lobby, me, "paired");
            }
        }
        _ => {
            lobby.waiting = Some(id);
            send(lobby, id, "waiting");
        }
    }
}

fn relay(lobby: &mut Lobby, id: u64, msg: &str) {
    let Some(partner) = lobby.users[&id].partner else { return };
    lobby.users.get_mut(&id).unwrap().last_active = Instant::now();
    for who in [id, partner] {
        lobby.users.get_mut(&who).unwrap().count += 1;
    }
    let count = lobby.users[&id].count;
    send(lobby, partner, &format!("msg:{msg}"));
    send(lobby, id, &format!("count:{count}"));
    send(lobby, partner, &format!("count:{count}"));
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
    let user = lobby.users.remove(&id).unwrap();
    if lobby.waiting == Some(id) {
        lobby.waiting = None;
    }
    if let Some(partner) = user.partner {
        lobby.users.get_mut(&partner).unwrap().partner = None;
        send(lobby, partner, "left");
        find_partner(lobby, partner);
    }
}
