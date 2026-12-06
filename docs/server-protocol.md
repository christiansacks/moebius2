# Collaboration server protocol (as implemented by the legacy `app/server.js`)

Reverse-engineered from `app/server.js`, `server.js` and the client in `app/document/doc.js`.
A Rust server has to match this byte for byte to stay compatible with the Electron app and the web client.

## Transport

* Plain WebSocket (RFC 6455) over HTTP, default port 8000. No TLS in the server itself.
* One "joint" per URL path, lower-cased (`/name`). The path defaults to the file name. Upgrades for
  unknown paths are dropped by destroying the socket.
* Every message is one text frame holding JSON: `{"type": <number>, "data": {...}}`.
* Optional second HTTP listener (`--web`) serves `server/index.html` for joint paths and static
  files plus `/fonts/`; the browser client then connects back over WebSocket.

## Action codes

| code | name | handled by server |
|---|---|---|
| 0 | CONNECTED | join handshake |
| 1 | REFUSED | server to client only |
| 2 | JOIN | broadcast by server |
| 3 | LEAVE | broadcast by server |
| 4 | CURSOR, 5 SELECTION, 6 RESIZE_SELECTION, 7 OPERATION, 8 HIDE_CURSOR | default: relayed to everyone else (named users only), no state kept |
| 9 | DRAW | stored, relayed to everyone else including web guests |
| 10 | CHAT | history (last 32), relayed to others |
| 11 | STATUS | relayed to all named users including the sender |
| 12 | SAUCE | stored, relayed incl. guests |
| 13 | ICE_COLORS, 14 USE_9PX_FONT, 15 CHANGE_FONT | stored, relayed incl. guests |
| 16 | SET_CANVAS_SIZE | resizes the stored document, relayed incl. guests |
| 17-20 | PASTE_AS_SELECTION, ROTATE, FLIP_X, FLIP_Y | not named in the server: default relay |
| 21 | SET_BG | ignored (commented out) |
| 22-27 | FRAME_DRAW / ADD / DELETE / MOVE / META / CLONE | animation mode only, stored and relayed incl. guests |

## Join handshake

Client sends `CONNECTED {nick, group, pass}`. A client with no `nick` is a *web guest*
(status 3 `WEB`) and needs no password. Otherwise the password must equal the joint's password
(compared as plain text) unless the joint has none, else the server answers `REFUSED`.

Reply `CONNECTED {id, doc, users, chat_history, status: 0}` (guests get only `{id, doc}`), then
`JOIN {id, nick, group, status}` goes to everyone else. `id` is the length of the per-joint
connection list, so ids are never reused during a server run. In animation mode the reply also
carries `animation: {fps, frames: [{delay_ms, reveal, scene_break, doc}]}` where each frame doc is
compressed and the main `doc` is frame 0.

On socket close the server marks the entry closed and sends `LEAVE {id}` to the others.

## Document wire format (`compress`)

`{columns, rows, title, author, group, date, palette, font_name, ice_colors, extended_colors,
use_9px_font, comments, c64_background, compressed_data: {code, fg, bg, ext}}`.
`code`, `fg` and `bg` are run-length lists of `[value, extra_repeats]` (a run of n equal cells is
`[v, n-1]`) over the cells in row-major order. `ext` lists `[index, fg_rgb, bg_rgb, fg_idx, bg_idx]`
for cells carrying 256/true colour.

## Persistence

* The document lives in memory, is written to the joint's file on shutdown (SIGINT), and every
  hour as a timestamped backup in the working directory (deleted again if identical to the last).
* A missing file is created: `.mob` gets a one-frame animation document, anything else a blank
  document of `--columns` by `--rows`.
* Flags: `--file --path --pass --quiet --web --web_port --server_port --discord --columns --rows`.
* Optional Discord webhook posts joins and chat (needs outbound HTTPS).

## Quirks worth knowing before porting

* `DRAW` and `FRAME_DRAW` check `x < columns` and `y < rows` but not negatives or non-numbers, and
  store the client's block object unvalidated.
* `CHAT` and `STATUS` index the connection list with the client-supplied `data.id`; a bad id
  throws and, with no handler, crashes the process (any client can take the server down).
* `JSON.parse` of a bad frame throws inside the message handler as well.
* `FRAME_CLONE` builds the new layer from the joint's *constructor* columns/rows, not the
  document's (wrong after a `SET_CANVAS_SIZE`).
* The password travels in clear text over `ws://`.
* `SET_CANVAS_SIZE` only resizes `doc.data`; layers and animation frames are untouched.

## What a Rust server needs

Already in `libtextmode`: JSON, zlib, ANSI/MOB read and write, resize, edit operations.
Still to write: SHA-1 and base64 for the handshake, WebSocket framing (masking, fragmentation,
ping/pong, close), an HTTP request reader, per-joint shared state with a thread (or poll loop) per
connection, `compress`/`uncompress`, signal-driven save, and the hourly backup timer. TLS and the
Discord webhook are the two pieces that do not fit a dependency-free build.
