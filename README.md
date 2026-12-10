# MeetCute

MeetCute is a tiny chat app for up to 10 friends. Open the page, and you get paired with a random person who is online. There are no sign ups. You can only skip a stranger after the two of you have sent 10 messages in total, or if they go quiet for 5.7 seconds.

This is the MVP. It has no edge case handling on purpose (see "What the MVP does not do" at the end).

## How to run it

1. Install Rust from https://rustup.rs
2. In this folder, run `cargo run --release`
3. Open http://localhost:3000 in two browser tabs (or on two devices on the same Wi-Fi, using `http://<your-computer-ip>:3000`)

## The files

| File | What it is |
|---|---|
| `Cargo.toml` | Tells Rust which libraries to download |
| `src/main.rs` | The Rust server (about 170 lines). It serves the page, pairs people and passes messages along |
| `static/index.html` | The whole front end: plain HTML, a little CSS and a little JavaScript. Styled with Pico CSS (a 12 KB CSS framework loaded from a CDN). No build step |

Rust only does the simple, boring part: keep a list of who is online, pair them, and forward text. Everything you see is plain HTML.

## Architecture

The reference diagram (https://gitdiagram.com/fluxerapp/fluxer) shows a big chat app: a web client talks to a realtime **gateway** through a **gateway transport**, a **session manager** keeps track of who is connected, and a separate API, message service and databases store everything. MeetCute keeps only the realtime part of that picture and squeezes it into one small program. There is no API layer, no database and no message storage.

```mermaid
flowchart LR
    subgraph Browser["Browser (static/index.html)"]
        UI["Chat UI<br/>(HTML + Pico CSS)"]
        JS["WebSocket client<br/>(gateway transport)"]
        UI <--> JS
    end

    subgraph Server["Rust server (src/main.rs, axum)"]
        IDX["GET /<br/>serves the page"]
        WS["GET /ws<br/>WebSocket gateway"]
        LOBBY["Lobby in memory<br/>(session manager)<br/>users, waiting slot, partners, message counts"]
        WS <--> LOBBY
    end

    UI -- "1. load page" --> IDX
    JS -- "2. open WebSocket" --> WS
```

How one chat works:

```mermaid
sequenceDiagram
    participant A as Friend A
    participant S as Rust server
    participant B as Friend B
    A->>S: connect /ws
    S-->>A: waiting
    B->>S: connect /ws
    S-->>A: paired
    S-->>B: paired
    A->>S: msg:hey
    S-->>B: msg:hey
    S-->>A: count:1
    S-->>B: count:1
    Note over A,B: ...after 10 messages in total...
    A->>S: skip
    S-->>B: left
    S->>S: put both back in the queue
```

## The wire protocol

The browser and server send each other short text strings over one WebSocket. No JSON.

| Direction | Text | Meaning |
|---|---|---|
| browser to server | `msg:hello` | Send "hello" to my partner |
| browser to server | `skip` | I want a new stranger |
| server to browser | `waiting` | Nobody free yet, you are in the queue |
| server to browser | `paired` | You now have a partner |
| server to browser | `msg:hello` | Your partner said "hello" |
| server to browser | `count:N` | N messages have been sent in this chat so far |
| server to browser | `noskip` | You tried to skip before 10 messages and while the stranger was still active |
| server to browser | `left` | Your partner skipped or closed the tab |
| server to browser | `full` | 10 people are already online |

---

## `Cargo.toml`, line by line

```toml
[package]
name = "meetcute"
version = "0.1.0"
edition = "2021"

[dependencies]
axum = { version = "0.8", features = ["ws"] }
tokio = { version = "1", features = ["rt-multi-thread", "macros", "net", "sync"] }
futures-util = "0.3"
```

- `[package]` starts the section that describes this project.
- `name = "meetcute"` is the project name, and also the name of the program that gets built.
- `version = "0.1.0"` is our version number.
- `edition = "2021"` says which version of the Rust language rules to use.
- `[dependencies]` starts the list of libraries we use.
- `axum = ...` is the web framework. `features = ["ws"]` switches on its WebSocket support.
- `tokio = ...` runs async code (many connections at once). `rt-multi-thread` uses all CPU cores, `macros` gives us `#[tokio::main]`, `net` gives TCP sockets, `sync` gives channels.
- `futures-util = "0.3"` gives `.split()`, `.next()` and `.send()` on the WebSocket.

---

## `src/main.rs`, line by line

### Imports

```rust
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, State,
    },
    response::{Html, IntoResponse},
    routing::get,
    Router,
};
```

- `use axum::{` brings names from axum into this file so we can write them short.
- `Message` is one WebSocket frame (text, binary, close and so on).
- `WebSocket` is an open WebSocket connection.
- `WebSocketUpgrade` turns a normal HTTP request into a WebSocket.
- `ConnectInfo` gives us the visitor's IP address and port.
- `State` gives each handler access to our shared lobby.
- `Html` marks a response as an HTML page.
- `IntoResponse` means "anything that can become an HTTP response".
- `get` registers a handler for HTTP GET requests.
- `Router` maps URLs to handlers.

```rust
use futures_util::{SinkExt, StreamExt};
```

- `SinkExt` adds `.send()` to the sending half of the socket. `StreamExt` adds `.next()` and `.split()` to the receiving half.

```rust
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
```

- `HashMap` is a key to value table. We store users by id in it.
- `SocketAddr` is an IP address plus a port.
- `Arc` lets many tasks share one value. `Mutex` makes sure only one task changes it at a time.
- `Duration` is a length of time (like 5.7 seconds). `Instant` is a moment in time, used to measure how long someone has been quiet.

```rust
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
```

- A channel is a pipe: one side puts text in, the other side takes it out. `UnboundedSender` is the "put in" end. We give each user one, so anybody can push a message to that user.

### Settings

```rust
const MAX_USERS: usize = 10;
const MIN_MESSAGES_TO_SKIP: u32 = 10;
const IDLE_BEFORE_SKIP: Duration = Duration::from_millis(5700);
```

- `MAX_USERS` is the most people online at once (your 10 friends).
- `MIN_MESSAGES_TO_SKIP` is how many messages a chat needs before skipping is allowed.
- `IDLE_BEFORE_SKIP` is the other way to unlock skip: if your stranger sends nothing for 5.7 seconds (5700 milliseconds), you can skip even before 10 messages.

### Data

```rust
struct User {
    tx: UnboundedSender<String>,
    partner: Option<u64>,
    count: u32,
    last_active: Instant,
}
```

- `struct User {` describes one connected person.
- `tx` is the pipe into this user's browser. Writing to it sends them text.
- `partner` is the id of who they are chatting with, or `None` if nobody.
- `count` is how many messages have been sent in their current chat (by both people).
- `last_active` is when this person last sent a message (or when their chat started). Their partner can skip once this is 5.7 seconds ago.
- `}` ends the struct.

```rust
#[derive(Default)]
struct Lobby {
    users: HashMap<u64, User>,
    waiting: Option<u64>,
    next_id: u64,
}
```

- `#[derive(Default)]` lets Rust create an empty lobby for us automatically.
- `struct Lobby {` is the whole state of the app. It lives only in memory.
- `users` holds every online person, by id.
- `waiting` is the one person waiting for a partner, if any. One slot is enough: the second person to arrive always pairs with the first.
- `next_id` is a counter used to give each new connection its own number. This is the "identity": no accounts, just a connection number.

```rust
type Shared = Arc<Mutex<Lobby>>;
```

- A short name for "the lobby, shareable between tasks, locked while being changed".

### `main`: start the server

```rust
#[tokio::main]
async fn main() {
```

- `#[tokio::main]` starts the tokio async runtime so `main` can be `async`.
- `async fn main() {` is where the program begins.

```rust
    let state = Shared::default();
```

- Creates one empty lobby.

```rust
    let app = Router::new()
        .route("/", get(index))
        .route("/ws", get(ws_handler))
        .with_state(state);
```

- `Router::new()` starts an empty URL map.
- `.route("/", get(index))` sends visitors of the home page to the `index` function.
- `.route("/ws", get(ws_handler))` sends WebSocket connections to `ws_handler`.
- `.with_state(state)` gives every handler access to the lobby.

```rust
    let port = std::env::var("PORT").unwrap_or("3000".to_string());
```

- Reads the port from the `PORT` environment variable. Cloud hosts set `PORT` for you. On your own computer it falls back to 3000.

```rust
    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{port}")).await.unwrap();
```

- Opens that port on every network interface, so other devices (or the cloud host's router) can connect. `.unwrap()` stops the program if the port is taken.

```rust
    println!("MeetCute running on http://localhost:{port}");
```

- Prints a line so you know it started.

```rust
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
        .await
        .unwrap();
}
```

- `axum::serve(...)` starts answering requests forever.
- `into_make_service_with_connect_info::<SocketAddr>()` tells axum to remember each visitor's IP so `ConnectInfo` works.
- `.await` waits (forever, until you stop it). `.unwrap()` crashes on a server error.
- `}` ends `main`.

### `index`: serve the page

```rust
async fn index() -> Html<&'static str> {
    Html(include_str!("../static/index.html"))
}
```

- `async fn index()` handles `GET /`.
- `include_str!(...)` copies `static/index.html` into the program when you build it. So the final binary is one file with the page inside it.
- `Html(...)` sends it with the right content type.

### `ws_handler`: accept a WebSocket

```rust
async fn ws_handler(
    ws: WebSocketUpgrade,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Shared>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, addr, state))
}
```

- `ws: WebSocketUpgrade` is the browser's request to open a WebSocket.
- `ConnectInfo(addr)` pulls out the visitor's IP address.
- `State(state)` pulls out the shared lobby.
- `-> impl IntoResponse` means it returns some HTTP response.
- `ws.on_upgrade(...)` says yes to the upgrade, and once the socket is open, runs `handle_socket` with it.

### `handle_socket`: one person's whole visit

```rust
async fn handle_socket(socket: WebSocket, addr: SocketAddr, state: Shared) {
```

- This runs once per browser tab, from connect to disconnect.

```rust
    let (mut sender, mut receiver) = socket.split();
```

- Splits the socket into a sending half and a receiving half, so we can read and write at the same time.

```rust
    let (tx, mut rx) = unbounded_channel::<String>();
```

- Creates this user's pipe. `tx` goes into the lobby so others can send to us. `rx` is read below and forwarded to the browser.

```rust
    let id = {
        let mut lobby = state.lock().unwrap();
```

- Opens a block whose result becomes `id`.
- `state.lock()` takes the lobby lock so nobody else changes it while we do.

```rust
        if lobby.users.len() >= MAX_USERS {
            None
```

- If 10 people are already online, there is no id for this person.

```rust
        } else {
            lobby.next_id += 1;
            let id = lobby.next_id;
```

- Otherwise, bump the counter and use it as this person's id.

```rust
            lobby.users.insert(id, User { tx, partner: None, count: 0, last_active: Instant::now() });
```

- Adds the person to the lobby with no partner, a message count of 0, and "last active" set to right now.

```rust
            find_partner(&mut lobby, id);
            Some(id)
        }
    };
```

- Tries to pair them right away (or puts them in the waiting slot).
- `Some(id)` is the block's result. The lock is released at `};`.

```rust
    let Some(id) = id else {
        let _ = sender.send(Message::Text("full".into())).await;
        return;
    };
```

- If there was no id (the app is full), send `full` to the browser and stop.

```rust
    println!("user {id} joined from {}", addr.ip());
```

- Logs who joined and from which IP, in the terminal.

```rust
    let send_task = tokio::spawn(async move {
        while let Some(text) = rx.recv().await {
            if sender.send(Message::Text(text.into())).await.is_err() {
                break;
            }
        }
    });
```

- `tokio::spawn` starts a small background task for this user.
- `rx.recv().await` waits for the next text someone put in this user's pipe.
- `sender.send(...)` writes it to the browser as a WebSocket text frame.
- If writing fails (the tab closed), `break` stops the loop.

```rust
    while let Some(Ok(Message::Text(text))) = receiver.next().await {
```

- Waits for the next text frame from the browser. The loop ends when the browser disconnects.

```rust
        let mut lobby = state.lock().unwrap();
```

- Locks the lobby for this one message.

```rust
        if text.as_str() == "skip" {
            skip(&mut lobby, id);
```

- If the browser sent `skip`, try to skip.

```rust
        } else if let Some(msg) = text.strip_prefix("msg:") {
            relay(&mut lobby, id, msg);
        }
    }
```

- If it starts with `msg:`, cut that off and pass the rest to the partner.
- The lock is released at the end of each loop turn.

```rust
    send_task.abort();
    leave(&mut state.lock().unwrap(), id);
    println!("user {id} left");
}
```

- The browser is gone: stop the background sender task.
- Remove the user from the lobby and tell their partner.
- Log it.

### `send`: push text to one user

```rust
fn send(lobby: &Lobby, id: u64, text: &str) {
    if let Some(user) = lobby.users.get(&id) {
        let _ = user.tx.send(text.to_string());
    }
}
```

- Looks the user up by id, and if they exist, puts the text in their pipe. Their background task delivers it to their browser. `let _ =` ignores a failure if they just left.

### `find_partner`: pairing

```rust
fn find_partner(lobby: &mut Lobby, id: u64) {
    match lobby.waiting.take() {
```

- `lobby.waiting.take()` grabs whoever is waiting and empties the slot.

```rust
        Some(other) if other != id => {
```

- Someone else was waiting, so pair the two.

```rust
            for (me, them) in [(id, other), (other, id)] {
                let user = lobby.users.get_mut(&me).unwrap();
                user.partner = Some(them);
                user.count = 0;
                user.last_active = Instant::now();
                send(lobby, me, "paired");
            }
        }
```

- Runs twice: once for each of the two people.
- Sets each person's partner to the other one.
- Resets the message count to 0 for the new chat.
- Starts the quiet clock from now, so a stranger who never says anything can be skipped 5.7 seconds after pairing.
- Tells each browser `paired`.

```rust
        _ => {
            lobby.waiting = Some(id);
            send(lobby, id, "waiting");
        }
    }
}
```

- Nobody was waiting, so this person takes the waiting slot and is told `waiting`.

### `relay`: pass a message on

```rust
fn relay(lobby: &mut Lobby, id: u64, msg: &str) {
    let Some(partner) = lobby.users[&id].partner else { return };
```

- Finds the sender's partner. If they have none, do nothing.

```rust
    lobby.users.get_mut(&id).unwrap().last_active = Instant::now();
```

- The sender just spoke, so reset their quiet clock. Their partner now has to wait another 5.7 seconds (or reach 10 messages) to skip.

```rust
    for who in [id, partner] {
        lobby.users.get_mut(&who).unwrap().count += 1;
    }
```

- Adds 1 to the chat's message count on both sides, so both people see the same number.

```rust
    let count = lobby.users[&id].count;
    send(lobby, partner, &format!("msg:{msg}"));
    send(lobby, id, &format!("count:{count}"));
    send(lobby, partner, &format!("count:{count}"));
}
```

- Reads the new count.
- Sends the message text to the partner.
- Sends the updated count to both, which updates the "Skip (N/10)" button.

### `skip`: the skip rule (10 messages, or a quiet stranger)

```rust
fn skip(lobby: &mut Lobby, id: u64) {
    let Some(partner) = lobby.users[&id].partner else { return };
```

- If the person has no partner, there is nothing to skip.

```rust
    let enough_messages = lobby.users[&id].count >= MIN_MESSAGES_TO_SKIP;
    let partner_idle = lobby.users[&partner].last_active.elapsed() >= IDLE_BEFORE_SKIP;
    if !enough_messages && !partner_idle {
        send(lobby, id, "noskip");
        return;
    }
```

- `enough_messages` is true once the chat has 10 messages.
- `partner_idle` is true when the stranger has sent nothing for at least 5.7 seconds. `.elapsed()` measures the time since `last_active`.
- This is the core rule. If neither is true, the skip is refused and the browser is told `noskip`. The button is also greyed out in the page, but the server checks too, so nobody can cheat by editing the page.

```rust
    for who in [id, partner] {
        lobby.users.get_mut(&who).unwrap().partner = None;
    }
```

- Breaks the pair: both people now have no partner.

```rust
    send(lobby, partner, "left");
    find_partner(lobby, partner);
    find_partner(lobby, id);
}
```

- Tells the other person they were skipped.
- Puts both back into matchmaking.

### `leave`: someone closed the tab

```rust
fn leave(lobby: &mut Lobby, id: u64) {
    let user = lobby.users.remove(&id).unwrap();
```

- Removes the person from the lobby, which frees one of the 10 slots.

```rust
    if lobby.waiting == Some(id) {
        lobby.waiting = None;
    }
```

- If they were the one waiting, empty the waiting slot.

```rust
    if let Some(partner) = user.partner {
        lobby.users.get_mut(&partner).unwrap().partner = None;
        send(lobby, partner, "left");
        find_partner(lobby, partner);
    }
}
```

- If they were in a chat, clear their partner's link, tell the partner `left`, and look for a new stranger for the partner.

---

## `static/index.html`, line by line

The page uses **Pico CSS** (https://picocss.com), a tiny CSS framework (about 12 KB gzipped). Pico styles plain HTML tags like `<button>`, `<input>` and `<progress>` on its own, so there are no class names to learn and no build step. We load it from a CDN with one `<link>` and recolour it with the MeetCute palette (https://colorhunt.co/palette/6e351191ac67597928fcecd8).

| Colour | Name in the CSS | Used for |
|---|---|---|
| `#6E3511` | `--brown` | Header, Send button, your bubbles |
| `#91AC67` | `--sage` | Stranger's bubbles, card borders, filling skip bar |
| `#597928` | `--olive` | Skip button, "connected" dot, full skip bar |
| `#FCECD8` | `--cream` | Page background, light text on the dark colours |
| `#3A1C08` | `--ink` | Extra: very dark brown for normal text |

Older colour versions are saved in the project folder as `index-palette-yellow-backup.html` and `index-palette-lime-backup.html`.

### Head

```html
<!DOCTYPE html>
<html lang="en" data-theme="light">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>MeetCute</title>
  <link rel="stylesheet" href="https://cdn.jsdelivr.net/npm/@picocss/pico@2/css/pico.min.css">
```

- `<!DOCTYPE html>` tells the browser this is modern HTML.
- `lang="en"` says the page is in English (helps screen readers).
- `data-theme="light"` tells Pico to always use its light theme, so the palette looks the same even if your computer is in dark mode.
- `charset="utf-8"` lets emoji and any language show correctly.
- `viewport` makes it look right on phones.
- `<title>` is the text on the browser tab.
- The `<link>` loads Pico CSS version 2 from the jsDelivr CDN. The browser needs internet the first time; after that it is cached.

### Styles: palette

```css
:root {
  --brown: #6E3511;
  --sage: #91AC67;
  --olive: #597928;
  --cream: #FCECD8;
  --ink: #3A1C08;
}
```

- `:root` is the whole page. Each `--name: value` is a CSS variable, so a colour is written once and reused with `var(--name)`.
- The four palette colours, plus `--ink`, a very dark brown used for text.

### Styles: recolour Pico

```css
[data-theme="light"], :root:not([data-theme="dark"]) {
  --pico-background-color: var(--cream);
  --pico-color: var(--ink);
  --pico-h1-color: var(--cream);
  --pico-primary: var(--brown);
  --pico-primary-background: var(--brown);
  --pico-primary-border: var(--brown);
  --pico-primary-hover: var(--ink);
  --pico-primary-hover-background: #8a4519;
  --pico-primary-hover-border: #8a4519;
  --pico-primary-focus: rgba(110, 53, 17, 0.3);
  --pico-primary-inverse: var(--cream);
  --pico-form-element-focus-color: var(--sage);
  --pico-border-radius: 14px;
}
```

- Pico reads its colours from `--pico-...` variables. Setting them here swaps Pico's blue for our browns and greens without touching Pico's file.
- Background is cream, text is ink. The heading is cream because it sits on the brown header.
- "Primary" is the main button colour: brown, turning a lighter brown on hover.
- `primary-focus` is the soft glow around a focused button.
- `primary-inverse` is the text colour on primary buttons (cream).
- `form-element-focus-color` is the input border colour while you type.
- `border-radius` makes corners rounder than Pico's default.

### Styles: layout

```css
body { min-height: 100vh; }
main.container { max-width: 680px; padding-top: 1.5rem; }
```

- The page always fills the screen height, so the cream background reaches the bottom.
- `.container` is Pico's centred column. We cap it at 680px so the chat is not too wide.

```css
.brand {
  display: flex; align-items: center; justify-content: space-between;
  background: linear-gradient(120deg, var(--brown), #8a4519);
  border-radius: var(--pico-border-radius);
  padding: 1rem 1.25rem; margin-bottom: 1rem;
  box-shadow: 0 6px 18px rgba(110, 53, 17, 0.2);
}
.brand h1 { margin: 0; font-size: 1.6rem; }
.brand small { color: var(--cream); opacity: 0.85; }
```

- The top bar: logo on the left, tagline on the right.
- A brown gradient, rounded corners, a soft brown shadow. The tagline is cream.
- The heading has no extra margin; the tagline is slightly faded.

```css
#status { display: flex; align-items: center; gap: 0.5rem; margin: 0 0 0.75rem; font-weight: 500; }
#status::before {
  content: ""; width: 10px; height: 10px; border-radius: 50%;
  background: #c9b39a; flex-shrink: 0;
}
#status.live::before { background: var(--olive); box-shadow: 0 0 0 4px rgba(89, 121, 40, 0.25); }
```

- The status line gets a small dot in front of it (`::before` draws it without extra HTML).
- The dot is a muted beige while waiting, and olive with a ring when the `live` class is on (you are chatting).

```css
article.chat { padding: 0; overflow: hidden; margin-bottom: 0; border: 2px solid var(--sage); }
#log {
  height: 55vh; min-height: 300px; overflow-y: auto;
  padding: 1rem; display: flex; flex-direction: column; gap: 0.5rem;
  background: #fff;
}
```

- `<article>` is a card in Pico. We remove its padding so the chat fills it, and give it a sage border.
- `#log` is the message area: about half the screen tall, scrolls when full, white background.
- `flex-direction: column` stacks messages; `gap` spaces them.

### Styles: message bubbles

```css
.me, .them { max-width: 78%; padding: 0.55rem 0.85rem; border-radius: 16px; line-height: 1.35; overflow-wrap: anywhere; }
.me { align-self: flex-end; background: var(--brown); color: var(--cream); border-bottom-right-radius: 4px; }
.them { align-self: flex-start; background: var(--sage); color: var(--ink); border-bottom-left-radius: 4px; }
.info { align-self: center; font-size: 0.85rem; color: var(--olive); font-style: italic; text-align: center; }
```

- Both bubble types: never wider than 78%, rounded, and long words wrap instead of overflowing.
- `.me` (you): pushed to the right, brown with cream text, sharp bottom right corner like a speech tail.
- `.them` (stranger): on the left, sage green with dark text, sharp bottom left corner.
- `.info`: small centred italic notes such as "Stranger left the chat."

### Styles: bottom bar

```css
.chat footer { margin: 0; padding: 0.75rem 1rem 1rem; background: var(--cream); border-top: 2px solid var(--sage); }
.meter { display: flex; align-items: center; gap: 0.75rem; font-size: 0.85rem; margin-bottom: 0.6rem; }
.meter progress { margin: 0; flex: 1; height: 0.5rem; }
progress { --pico-progress-background-color: rgba(58, 28, 8, 0.12); --pico-progress-color: var(--sage); }
progress.ready { --pico-progress-color: var(--olive); }
```

- The card footer holds the skip meter and the input row, on cream with a sage line on top.
- `.meter` puts the "x of 10" text and the progress bar side by side; the bar takes the leftover width.
- The bar is sage while filling and turns olive (`ready` class) when skip unlocks.

```css
#form { margin: 0; }
#form [role="group"] { margin: 0; }
#form input { margin: 0; }
#form button { white-space: nowrap; }
#skipBtn { background: var(--olive); border-color: var(--olive); color: #fff; font-weight: 600; }
#skipBtn:not([disabled]):hover { background: #465f1f; border-color: #465f1f; }
button[disabled] { opacity: 0.55; }
```

- Remove Pico's default spacing under the form, the group and the input so the row sits flush.
- Button labels never wrap onto two lines.
- The Skip button is dark olive with bold white text, so it stands out from Send; slightly darker on hover (only when it is enabled).
- Disabled buttons are faded so it is clear they do nothing yet.

```css
@media (max-width: 480px) {
  .brand small { display: none; }
  #form button { padding-inline: 0.8rem; }
}
.hint { text-align: center; font-size: 0.8rem; opacity: 0.7; margin-top: 0.75rem; }
```

- On phones (480px or narrower), hide the tagline and slim the buttons so everything fits on one row.
- `.hint` is the small faded tip under the card.

### Body

```html
<body>
  <main class="container">
    <header class="brand">
      <h1>MeetCute</h1>
      <small>talk to a stranger, no sign up</small>
    </header>

    <p id="status">Connecting...</p>

    <article class="chat">
      <div id="log"></div>
      <footer>
        <div class="meter">
          <span id="meterText">0 of 10 messages to unlock skip</span>
          <progress id="meter" value="0" max="10"></progress>
        </div>
        <form id="form">
          <fieldset role="group">
            <input id="input" autocomplete="off" placeholder="Say hi..." disabled>
            <button id="sendBtn" disabled>Send</button>
            <button id="skipBtn" type="button" disabled>Skip (0/10)</button>
          </fieldset>
        </form>
      </footer>
    </article>

    <p class="hint">Be kind. You can skip after 10 messages between you two, or if the stranger goes quiet for 5.7 seconds.</p>
  </main>
```

- `<main class="container">` is Pico's centred page column.
- `<header class="brand">` is the top bar with the name and tagline.
- `#status` shows what is happening.
- `<article class="chat">` is the chat card. `#log` inside it is where messages appear.
- `<footer>` is the bottom of the card.
- `.meter` shows the text "x of 10 messages to unlock skip" and a `<progress>` bar that goes from 0 to 10.
- `<form>` holds the input and buttons, so pressing Enter sends.
- `<fieldset role="group">` is Pico's way of joining an input and buttons into one pill-shaped row.
- The input starts `disabled` until you are paired. `autocomplete="off"` stops the browser suggesting old text.
- The Send button submits the form.
- The Skip button has `type="button"` so it does not submit the form. It shows the count and is disabled until 10 messages.
- `.hint` is a short reminder of the skip rule.

### Script: find the elements

```js
const statusEl = document.getElementById("status");
const log = document.getElementById("log");
const form = document.getElementById("form");
const input = document.getElementById("input");
const sendBtn = document.getElementById("sendBtn");
const skipBtn = document.getElementById("skipBtn");
const meter = document.getElementById("meter");
const meterText = document.getElementById("meterText");
let count = 0;
let idleTimer = null;
let quiet = false;
```

- The `getElementById` lines each grab one element from the page so the code can change it.
- `count` remembers the latest message count from the server.
- `idleTimer` holds the 5.7 second countdown, so we can restart it.
- `quiet` becomes true when the stranger has said nothing for 5.7 seconds.

### Script: connect

```js
const scheme = location.protocol === "https:" ? "wss://" : "ws://";
const ws = new WebSocket(scheme + location.host + "/ws");
```

- Uses a secure WebSocket (`wss://`) if the page was loaded over HTTPS, otherwise `ws://`.
- Opens the WebSocket to the same server that served the page. This is the "gateway transport" box in the diagram.

### Script: helpers

```js
function add(text, cls) {
  const div = document.createElement("div");
  div.textContent = text;
  div.className = cls;
  log.appendChild(div);
  log.scrollTop = log.scrollHeight;
}
```

- `add` puts one bubble or note in the chat.
- Creates a new `<div>`.
- `textContent` (not `innerHTML`) so a stranger cannot inject HTML or scripts.
- Sets its style class (`me`, `them` or `info`), which picks the bubble colour and side.
- Adds it to the chat box and scrolls to the bottom.

```js
function setStatus(text, live) {
  statusEl.textContent = text;
  statusEl.classList.toggle("live", live);
}
```

- Changes the status text, and turns the `live` class on or off, which makes the dot olive or beige.

```js
function setCount(n) {
  count = n;
  const shown = Math.min(n, 10);
  skipBtn.textContent = "Skip (" + shown + "/10)";
  skipBtn.disabled = n < 10 && !quiet;
  meter.value = shown;
  meter.classList.toggle("ready", n >= 10);
  meterText.textContent = n >= 10 ? "Skip unlocked"
    : quiet ? "Stranger went quiet, skip unlocked"
    : shown + " of 10 messages to unlock skip";
}
```

- Saves the count so other code can reuse it.
- `shown` is the count, stopping at 10.
- Updates the Skip button label. The button is enabled at 10 messages, or when the stranger is quiet.
- Fills the progress bar, and turns it green at 10.
- Updates the text next to the bar: unlocked by messages, unlocked because the stranger went quiet, or still counting.

```js
function restartIdleTimer() {
  clearTimeout(idleTimer);
  quiet = false;
  setCount(count);
  idleTimer = setTimeout(() => {
    if (input.disabled) return;
    quiet = true;
    setCount(count);
  }, 5700);
}
```

- Called when a chat starts and every time the stranger sends a message.
- `clearTimeout` cancels the old countdown.
- The stranger just spoke, so they are not quiet. `setCount(count)` locks Skip again if there are under 10 messages.
- `setTimeout(..., 5700)` starts a new 5.7 second countdown.
- When it runs out, if we are still in a chat, mark the stranger as quiet and refresh the button, which unlocks Skip.
- The server checks the same 5.7 second rule, so this timer only controls what the button looks like.

```js
function setChatting(on) {
  input.disabled = !on;
  sendBtn.disabled = !on;
  if (!on) skipBtn.disabled = true;
  if (on) input.focus();
}
```

- Turns the input and Send button on or off.
- When not chatting, Skip is also off.
- When a chat starts, the cursor jumps into the input so you can type right away.

### Script: handle messages from the server

```js
ws.onmessage = (event) => {
  const data = event.data;
```

- Runs every time the server sends something. `data` is the text.

```js
  if (data === "waiting") {
    setStatus("Looking for a stranger...", false);
    setChatting(false);
```

- In the queue: show that (beige dot) and lock the input.

```js
  } else if (data === "paired") {
    log.innerHTML = "";
    add("You're now chatting with a stranger. Say hi!", "info");
    setStatus("Connected to a stranger", true);
    setChatting(true);
    setCount(0);
    restartIdleTimer();
```

- New partner: clear the old chat, add a welcome note, show the olive dot, unlock the input, reset the counter, and start the 5.7 second quiet countdown.

```js
  } else if (data === "left") {
    add("Stranger left the chat.", "info");
    setStatus("Stranger left", false);
    setChatting(false);
```

- Partner is gone: show a note and lock the input. The server is already finding a new stranger and will send `waiting` or `paired` next.

```js
  } else if (data === "full") {
    setStatus("MeetCute is full (10 people online). Try again later.", false);
```

- 10 people are online already.

```js
  } else if (data === "noskip") {
    add("You can skip after 10 messages, or once the stranger is quiet for 5.7 seconds.", "info");
```

- The server refused a skip.

```js
  } else if (data.startsWith("count:")) {
    setCount(Number(data.slice(6)));
```

- Takes the number after `count:` and updates the Skip button and bar.

```js
  } else if (data.startsWith("msg:")) {
    add(data.slice(4), "them");
    restartIdleTimer();
  }
};
```

- Takes the text after `msg:` and shows it as a sage bubble on the left. No "Stranger:" label is needed because the side and colour say who wrote it.
- The stranger just spoke, so restart the quiet countdown.

```js
ws.onclose = () => {
  if (statusEl.textContent.startsWith("MeetCute is full")) return;
  setStatus("Disconnected. Refresh the page to start again.", false);
  setChatting(false);
};
```

- Runs if the connection closes (server stopped, Wi-Fi dropped).
- If we were turned away because the app is full, keep that message instead.
- Otherwise tell the person to refresh, and lock the input.

### Script: send and skip

```js
form.onsubmit = (event) => {
  event.preventDefault();
  const text = input.value.trim();
  if (!text) return;
  ws.send("msg:" + text);
  add(text, "me");
  input.value = "";
};
```

- Runs when you press Send or Enter.
- `preventDefault()` stops the browser reloading the page.
- Reads the text and trims spaces. Empty text is ignored.
- Sends it to the server with the `msg:` prefix.
- Shows it as a brown bubble on the right.
- Clears the input.

```js
skipBtn.onclick = () => ws.send("skip");
```

- Clicking Skip sends `skip` to the server. The server decides if it is allowed.

```html
  </script>
</body>
</html>
```

- Closes the script, the body and the page.

---

## What the MVP does not do

As asked, there is no edge case handling yet. Known gaps to fix later:

- **Same stranger again.** With only a few friends online, skipping can pair you right back with the person you skipped, because there is no "don't match me with them" memory.
- **No reconnect.** If the WebSocket drops, you have to refresh the page.
- **No message limits.** Long messages or spam are not blocked.
- **IP is only logged.** The server prints each visitor's IP, but does not rate limit or block anyone yet.
- **The 10 friend cap is not a guest list.** Anyone who has the link counts toward the 10. Share the link only with friends.
- **No HTTPS.** Run it behind a proxy like Caddy if you put it on the internet.

## Deploying to Render (free)

`render.yaml` tells Render how to run MeetCute:

```yaml
services:
  - type: web
    name: meetcute
    runtime: rust
    plan: free
    buildCommand: cargo build --release
    startCommand: ./target/release/meetcute
```

- `services:` is the list of things Render should run.
- `type: web` is a public website with its own URL.
- `name: meetcute` is the service name, which becomes part of the URL.
- `runtime: rust` means Render installs Rust for us.
- `plan: free` uses the free tier. It sleeps after 15 minutes without visitors and takes about a minute to wake up.
- `buildCommand` compiles the server.
- `startCommand` runs it. Render sets `PORT`, and our server reads it.

Steps:

1. Push this folder to a GitHub repo.
2. Sign in at https://dashboard.render.com with GitHub.
3. Click **New**, then **Blueprint**, pick the repo, and click **Apply**.
4. Wait for the first build (a few minutes), then open the `https://meetcute-xxxx.onrender.com` link and share it with your friends.

Render serves it over HTTPS, and the page switches to `wss://` on its own.
