# MeetCute changelog

Every patch to the code is logged here, newest first. Each entry says what changed, why, and which lines.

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
