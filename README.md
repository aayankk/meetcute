# MeetCute

MeetCute is a tiny chat app for up to 10 friends. Open the page, and you get paired with a random person who is online. There are no sign ups. You can only skip a stranger after the two of you have sent 10 messages in total AND they have been quiet for 5.7 seconds.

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
| server to browser | `noskip` | You tried to skip before 10 messages, or while the stranger was still typing (less than 5.7 seconds since their last message) |
| server to browser | `left` | Your partner skipped or closed the tab |
| server to browser | `full` | 10 people are already online |
| server to browser | `online:3` | 3 people are connected right now |
| server to browser | `you:PK\|Pakistan\|0` | Your country, and 1 at the end if you look like you're on a VPN |
| server to browser | `stranger:NL\|Netherlands\|1` | Your stranger's country and VPN flag |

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


