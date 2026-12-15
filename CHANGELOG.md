# MeetCute changelog

Every patch to the code is logged here, newest first. Each entry says what changed, why, and which lines.

## 2026-12-16: One connection per device, short animated meters

**Asked for:** "instead of per ip, maybe we should per device. Too much description looks bad, just write concise words: '10 msg to go before skip unlocks' (add animation), '50 msgs before u can share social' (add heart animation)."

### Per device instead of per IP
- Each browser makes a random id once and keeps it in `localStorage`. It is sent as `/ws?device=...`.
- The server keeps one connection per device id (newest wins, the old tab gets `replaced`). Two people on the same Wi-Fi can now both use MeetCute, and nobody can kick someone else off by faking their IP.
- The per-IP rule and its `127.0.0.1` exception are gone. To test locally, use two different browsers or a private window.

### Short meters with animations
- Skip: "**7 msgs to go before skip unlocks**" over a striped bar that slides. The text bumps each time it changes. At 10: "Skip unlocked ✨", the bar turns olive and glows, the Skip button bounces.
- Socials: a heart that fills up from the bottom and beats faster as you get closer, next to "**38 msgs before you can share socials**". At 50: "Share your socials 💕", 8 small hearts float up, and the button fills in.
- Done in plain CSS (no three.js), so the page stays light.
- Shorter texts: bottom hint, "Skip unlocks after 10 msgs, or 5s of quiet.", "Socials unlock after 50 msgs.", "Their location looks spoofed (VPN or proxy)."

### Changes

| File | Where | What |
|---|---|---|
| `src/main.rs` | `User` | `ip` field replaced by `device` |
| `src/main.rs` | `ws_handler` | Reads `device` from the URL (letters, digits and `-` only, up to 64) |
| `src/main.rs` | `handle_socket` | Closes older connections with the same device id instead of the same IP |
| `static/index.html` | styles | `<progress>` styles replaced by `.track`, `#meterFill`, `.bump`, `.heart`, `.floaty` and their animations |
| `static/index.html` | footer | New bar and heart, shorter texts, button now says "Share socials" |
| `static/index.html` | `setCount` | Countdown texts, bar width, heart fill and beat speed, burst at 50 |
| `static/index.html` | new `setText`, `burstHearts`, `deviceId` | Bump animation, floating hearts, device id |

`README.md` was not changed.

**Tested:** two devices on the same IP both stayed online and were paired; the same device id from a new IP closed the old tab. In Chromium the meters read "7 msgs to go...", "Skip unlocked ✨" at 10, and "Share your socials 💕" at 50 with 8 hearts floating up.

## 2026-12-15: Human check, one tab, socials after 50, spoofed location

**Asked for:** "add cloudflare authenticate each ip, if user is on both tabs let him only use one tab, change 5.7 sec skip to 5 sec, 10 msg skip when total number of msgs in the chat reach 10, after 50 msgs let people share their socials, add vpn check and show (spoofed) with their country's name."

**Skip rule:** already done in the entry below (5 seconds, and the 10 counts both people's messages). That change was not on GitHub yet, so this patch carries it too, along with the emoji-only replies and vibe reactions entry below. Reactions count toward the 50 for socials the same way they count toward Skip.

### Cloudflare Turnstile (human check per IP)
- The page shows Cloudflare's Turnstile check before it connects (usually invisible, it only asks for a click when Cloudflare is unsure). The token goes to `/ws?token=...`.
- The server sends the token **and the user's IP** to Cloudflare's `siteverify`. If Cloudflare says no, the server sends `authfail` and hangs up.
- Turned on by two env vars on Render: `TURNSTILE_SITE_KEY` and `TURNSTILE_SECRET`. With no secret set (running locally) the check is skipped.

### One tab at a time
- **Same browser:** the page takes a browser lock (`navigator.locks`). A second tab shows "MeetCute is already open in another tab" with a "Use MeetCute in this tab" button. Pressing it pauses the first tab.
- **Same IP (other browser or device):** the server keeps one connection per IP. A new one takes over and the old one gets `replaced` and is closed. Connections from `127.0.0.1` are exempt so local testing with two tabs still works.

### Socials after 50 messages
- New "Share my socials" button. It unlocks when the chat has 50 messages (both people's count). The handle is remembered in the browser for next time.
- The server checks the count too: before 50 it answers `nosocial`. Handles are cut to 100 characters.

### Spoofed location
- Shows "Netherlands **(spoofed)**" in red instead of the old VPN badge.
- A person is flagged when ip-api.com says the IP is a VPN, proxy, Tor or data centre, **or** when the browser's clock is an hour or more away from the time zone of the IP's country. The browser sends its UTC offset as `/ws?tz=...`.

### New messages

| Text | From | Meaning |
|---|---|---|
| `authfail` | server | The Turnstile check failed |
| `replaced` | server | Another tab or device on your IP took over |
| `social:HANDLE` | both | Share socials (browser to server), or the stranger's socials (server to browser) |
| `nosocial` | server | Not 50 messages yet |

### Changes

| File | Where | What |
|---|---|---|
| `Cargo.toml` | `reqwest` | Added the `rustls-tls` feature, needed to call Cloudflare over HTTPS |
| `render.yaml` | `envVars` | Asks for `TURNSTILE_SITE_KEY` and `TURNSTILE_SECRET` |
| `src/main.rs` | consts | `MIN_MESSAGES_FOR_SOCIALS = 50`, `MAX_SOCIAL_LEN = 100` |
| `src/main.rs` | `User` | New `ip` field |
| `src/main.rs` | `index` | Fills the site key into the page |
| `src/main.rs` | `ws_handler` | Reads `token` and `tz` from the URL |
| `src/main.rs` | new `turnstile_ok` | Asks Cloudflare about the token and IP. `TURNSTILE_VERIFY_URL` can point it elsewhere for testing |
| `src/main.rs` | `lookup_place` | Also asks for `offset` and flags a clock mismatch |
| `src/main.rs` | `handle_socket` | Turnstile check first, then closes older connections from the same IP, handles `social:`, stops if this tab was replaced |
| `src/main.rs` | new `share_social` | Checks 50 messages and passes the handle on |
| `src/main.rs` | `leave` | No longer crashes if the user was already removed |
| `static/index.html` | page | Turnstile box, "Use MeetCute in this tab" button, socials row, `(spoofed)` style |
| `static/index.html` | script | Connecting moved into `connect(token)`. New `start` (Turnstile), `claimTab` (tab lock), `stopHere`, socials button and handlers for the new messages |

`README.md` was not changed.

**Tested** with a fake Cloudflare and a fake ip-api: a bad token got `authfail`, a good one got in; a US IP with a Pakistan clock and a Netherlands proxy IP were both flagged spoofed, a Pakistan IP with a Pakistan clock was not; a second connection from the same IP closed the first and freed its stranger; a social at 49 messages got `nosocial`, at 50 it reached the stranger, cut to 100 characters. In Chromium, a second tab was told to wait, "Use MeetCute in this tab" paused the first one, and the socials card showed after 50 messages.

**Limits:** the clock check can flag someone whose computer clock is set to another time zone, or a traveller. One connection per IP means two people on the same Wi-Fi can't both use MeetCute. The IP still comes from the first `X-Forwarded-For` entry, which a visitor could fake.

## 2026-12-15: Emoji-only replies and vibe reactions

**Asked for:** a quirky feature that is easy to add and scales: let people ask for an emoji-only reply to a message, or a normal text reply. Plus vibe reactions: tap an emoji on a message, the stranger sees it pop, and each reaction counts toward the 10-message Skip unlock.

**How it works:**
- **Emoji-only reply:** tap the 😶 button next to Send before sending. Your message is marked "asked for an emoji-only reply", and the stranger's next message must be emojis only. Their input turns green, shows "Reply with emojis only..." and a row of tap-to-add emojis. The page blocks text, and the server checks too: a text reply is refused with `noemoji` even if someone edits the page. After that one reply, both sides are back to normal text. Leave 😶 off and the reply can be anything, as before.
- **Vibe reactions:** tap one of the stranger's messages to open a bar of 6 emojis (❤️ 😂 😮 🔥 👍 😢). Pick one and it pops onto that message on both screens. One reaction per message. Each reaction adds 1 to the Skip count, the same as a message, and counts as activity for the 5-second quiet rule.
- **Why it scales:** nothing is stored. The server keeps one extra true/false per connected person (`must_emoji`), and reactions point at "the stranger's Nth message" so the server never has to remember messages. Each browser keeps its own list of bubbles. No database, no new dependencies.

**New protocol lines (plain text, same WebSocket):**

| Text | Direction | Meaning |
|---|---|---|
| `emo:hello` | both | A message that asks for an emoji-only reply. Sent like `msg:` |
| `react:3:🔥` | both | Put 🔥 on the stranger's 3rd message. Only the 6 emojis above are accepted |
| `noemoji` | server to you | Your reply was refused because the stranger asked for emojis only |

**Changes:**

| File | Line | What |
|---|---|---|
| `src/main.rs` | 23 to 24 | New `REACTIONS` list, the only emojis allowed as reactions |
| `src/main.rs` | 32 to 33 | New `must_emoji` field on `User` |
| `src/main.rs` | 109 | New users start with `must_emoji: false` |
| `src/main.rs` | 133 to 139 | Reads the new `emo:` and `react:` lines |
| `src/main.rs` | 167 | `find_partner` clears `must_emoji` for a new chat |
| `src/main.rs` | 181 to 195 | `relay` refuses a non-emoji reply with `noemoji`, clears the sender's flag, sets the stranger's flag when it's an `emo:` message |
| `src/main.rs` | 197 to 207 | New `react`: checks the number and emoji, passes it on, adds 1 to the count |
| `src/main.rs` | 209 to 216 | New `bump_count`: the count update shared by messages and reactions (moved out of `relay`) |
| `src/main.rs` | 218 to 235 | New `is_emoji_only`: true when the text is only emojis and spaces, with at least one emoji |
| `static/index.html` | 79 to 93 | Styles for the reply tag, reaction bar and the pop animation |
| `static/index.html` | 108 to 113 | Styles for the 😶 button, the green emoji-only input and the emoji picker |
| `static/index.html` | 149, 153 | New 😶 button and emoji picker |
| `static/index.html` | 158 | Hint explains reactions and 😶 |
| `static/index.html` | 174 to 244 | New state and helpers: `setAskEmoji`, `setMustEmoji`, `showBadge`, `makeReactable`, `addTag` |
| `static/index.html` | 257 | `add` returns the bubble so it can be tagged and reacted to |
| `static/index.html` | 274, 343 | Skip text says "messages or reactions" |
| `static/index.html` | 291 | 😶 button turns on and off with the chat, and both modes reset |
| `static/index.html` | 328 to 329 | Bubble lists reset on a new chat |
| `static/index.html` | 346 to 360 | Handles `emo:`, `react:` and `noemoji` |
| `static/index.html` | 373 to 387 | Send checks emoji-only, sends `emo:` or `msg:`, and the 😶 button toggles |

`README.md` was not changed.

**Tested** with two clients on a local server: a text reply to an `emo:` message was refused with `noemoji`; `😀 👍🏽 ❤️ 🇵🇰` was accepted; the next text reply went through; a 🔥 reaction reached the stranger and raised the count; a 🍕 reaction and a bad number were ignored; 10 messages and reactions together unlocked Skip. Checked the page in a browser on desktop and phone sizes.

**Limits:** someone could react to unlock Skip faster, the same as sending 10 one-letter messages. Number and symbol keycaps like 1️⃣ count as text.

## 2026-12-10: Skip on 10 messages OR 5 seconds of quiet

**Asked for:** "It should be either: the stranger went quiet (change 5.7 to 5 sec), or 10 messages are done."

**Change:** Skip unlocks as soon as **either** is true: the chat has 10 messages, **or** the stranger has sent nothing for 5 seconds. The quiet time went from 5.7s to 5s.

| File | Where | Before | After |
|---|---|---|---|
| `src/main.rs` | `IDLE_BEFORE_SKIP` | `Duration::from_millis(5700)` | `Duration::from_secs(5)` |
| `src/main.rs` | `skip` | `if !enough_messages \|\| !partner_idle {` (needed both) | `if !enough_messages && !partner_idle {` (refuses only when neither is true) |
| `static/index.html` | `setCount` | `skipBtn.disabled = !(n >= 10 && quiet);` | `skipBtn.disabled = !(n >= 10 \|\| quiet);` |
| `static/index.html` | `setCount` label | "10 messages done, skip unlocks when the stranger is quiet for 5.7s" | "Skip unlocked", "Stranger went quiet, skip unlocked", or "N of 10 messages, or 5s of quiet, to unlock skip" |
| `static/index.html` | `restartIdleTimer` | `5700` ms | `5000` ms |
| `static/index.html` | hint and `noskip` text | "once the stranger has been quiet for 5.7 seconds" | "or when the stranger has been quiet for 5 seconds" |

`README.md` was not changed.

**Tested:** a skip 3s after the stranger spoke (1 message) was refused, a skip 5s after they spoke was allowed, and a skip right after the 10th message was allowed.

## 2026-12-10: Online count, stranger's country, VPN badge

**Asked for:** show how many people are online, show the stranger's country, and flag people on a VPN.

**How it works:**
- When you connect, the server reads your real IP. On Render, the IP the server sees belongs to Render's proxy, so it takes the first address in the `X-Forwarded-For` header instead, and falls back to the direct address when running locally.
- It looks that IP up once at ip-api.com (free, no key, 45 lookups a minute, non-commercial use only). The answer gives the country and two flags: `proxy` (VPN, proxy or Tor) and `hosting` (data centre). Either one counts as "VPN".
- Your IP is never sent to the browser. Only the country code, the country name and the VPN yes or no are.
- If the lookup fails, the country shows as "Unknown". The chat still works.

**New messages from the server:**

| Text | Meaning |
|---|---|
| `online:N` | N people are connected. Sent to everyone when someone joins or leaves |
| `you:PK\|Pakistan\|0` | Your own country. The last part is 1 when you look like you're on a VPN |
| `stranger:NL\|Netherlands\|1` | Your new stranger's country and VPN flag. Sent right after `paired` |

**Changes:**

| File | Where | What |
|---|---|---|
| `Cargo.toml` | dependencies | Added `reqwest` (HTTP client, no TLS, so it stays small) and `serde_json` (reads the lookup answer) |
| `src/main.rs` | imports | Added `http::HeaderMap` to read request headers |
| `src/main.rs` | `User` | New `place` field holding `code\|country\|vpn` |
| `src/main.rs` | `ws_handler` | Reads the real IP from `X-Forwarded-For` |
| `src/main.rs` | new `lookup_place` | Calls ip-api.com and turns the answer into `code\|country\|vpn`. The URL can be changed with the `IP_LOOKUP_URL` env var (used for testing) |
| `src/main.rs` | `handle_socket` | Looks up the place before joining, sends `you:` and broadcasts the online count, logs IP and place |
| `src/main.rs` | new `broadcast_online` | Sends `online:N` to everyone |
| `src/main.rs` | `find_partner` | After `paired`, sends each person `stranger:` with the other's place |
| `src/main.rs` | `leave` | Broadcasts the new online count |
| `static/index.html` | header | New "N online" pill |
| `static/index.html` | under the status | New line showing "You: flag country" while waiting and "Stranger: flag country" while chatting, with a red VPN badge |
| `static/index.html` | script | New `placeHtml` helper (country code to flag emoji) and handlers for `online:`, `you:` and `stranger:`. When the stranger is on a VPN, a note in the chat says their country may not be real |

**Tested** with a fake lookup service: a Pakistan IP and a Netherlands VPN IP were each shown the other's country and flag. An IP the lookup didn't know showed "Unknown". The online count went 1, 2, 3, then back to 2 when someone left.

**Limits:** VPN detection is a best guess from a free list. It misses some VPNs and can flag office or university networks. Windows doesn't draw flag emoji, so it shows the two letters (like "PK") instead.

## 2026-12-10: Skip needs 10 messages AND a quiet stranger

**Reported:** "Skip after 10 messages is not working, I can skip after 1 message."

**Why it happened:** The skip rule was written as "10 messages **OR** the stranger has been quiet for 5.7 seconds". When you test with two tabs yourself, the other tab is always quiet, so Skip unlocked about 6 seconds after any message. It was the rule being read the wrong way, not a crash.

**Fix:** Skip now needs **both**: at least 10 messages in the chat, **and** the stranger has sent nothing for 5.7 seconds.

| File | Line | Before | After |
|---|---|---|---|
| `src/main.rs` | 150 (in `skip`) | `if !enough_messages && !partner_idle {` | `if !enough_messages \|\| !partner_idle {` |
| `static/index.html` | 157 (in `setCount`) | `skipBtn.disabled = n < 10 && !quiet;` | `skipBtn.disabled = !(n >= 10 && quiet);` |
| `static/index.html` | 160 to 162 (in `setCount`) | Label said "Stranger went quiet, skip unlocked" even under 10 messages | Label says "N of 10 messages", then "10 messages done, skip unlocks when the stranger is quiet for 5.7s", then "Skip unlocked" |
| `static/index.html` | 121 and 202 | Hint and refusal text said "or" | Now say "once the stranger has been quiet" |
| `README.md` | intro and protocol table | Described the "or" rule | Describes the "and" rule |

The server line is the one that matters: it refuses the skip (`noskip`) unless both are true, even if someone edits the page.

**Tested:** a skip with 1 message was refused; with 10 messages but the stranger just spoke, refused; with 10 messages and 6 seconds of quiet, allowed.

## 2026-12-09: First version

- Rust axum server, plain HTML page, 10 people online max, skip rule, Render config.
