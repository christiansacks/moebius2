# Changelog

Versions are shared by every crate in the workspace.

## 2.0.2 (2026-12-26)

Security and robustness fixes, reported by a reviewer and by a contributor; thank you.

- **Fixed:** a server started with `--pass` let anyone who joined as a web viewer (a join without a
  nick) skip the password and draw, chat, edit the SAUCE record or font and resize the canvas. Web
  viewers are now read-only. The 1.x server has the same hole; 2.0.2 closes it.
- **Fixed:** opening a file from inside a `.zip` (including 16colo.rs packs) wrote it to a fixed,
  shared folder in the temp directory, where another user on the same machine could plant a symlink
  to overwrite a file. Files are now extracted into a private folder, entry names containing path
  separators are refused, and nothing is written through an existing link.
- **Fixed:** XBin files can be saved with an odd number of columns (only Binary Text needs an even
  width). Thanks to Maximiliano for the pull request.
- **Fixed:** a server could crash the editor by announcing a huge canvas on connect or in a resize;
  the editor now applies the same limits as the server (1-65535 per side, 16 million cells).
- **Changed:** the server drops a connection that has not joined within 30 seconds. For public servers
  a reverse proxy that limits connections is still recommended (see the README).
- **Fixed:** the Acknowledgements page links the Material Icons library at `fonts.google.com/icons`.

## 2.0.1 (2026-12-20)

- **Fixed:** the Help menu's Source Code, Raise an Issue and How to Start a Server pointed at the old
  1.x repository, which is archived; they now open the Moebius² 2.x repository.
- **Added:** Help > Chat on Matrix opens the Moebius² room, `#moebius:erb.pw`.

## 2.0.0 (2026-12-20)

Moebius² 2.0.0 is the native Moebius²: the editor, the collaboration client and server and the
command-line converter are written in Rust, replacing the Electron application (1.6.1). It reads and
writes the same file formats, has the same tools and key bindings, and speaks the same collaboration
protocol, so it works with 1.x clients and servers.

- **Changed:** no Electron or Node.js: one small program per platform, for Linux (x86-64 and arm64),
  Windows (64-bit and 32-bit) and macOS (universal). The executables are `moebius2` (the editor),
  `moebius2-server` and `moebius2-cli`.
- **Added:** a "New Version Available" button on the start screen, with Release and Beta update channels.
- **Added:** Interface Scale in Preferences; Save As, export and folder dialogs that look like native file
  dialogs, with a places sidebar, a breadcrumb path and New Folder; Discord Rich Presence.
- **Added:** Remember password for collaboration servers, a Retry/Cancel dialog when a server
  connection is lost, and a choice of whether the hourly backup also keeps your copy of a shared session.
- **Added:** the chat shows the time of day in front of every line (it used to show a counter on your
  own lines), the server's recent chat when you join, and the first line of the file's comments as
  a welcome message.
- **Fixed:** copy and paste use the system clipboard; a file that cannot be opened no longer crashes the
  editor; animation sessions are backed up as `.mob` with every frame; dialogs no longer open behind the
  main window on Windows and macOS; long menus scroll only when the window is too short; Font >
  Choose Font and Ctrl+Shift+T keep the font picker open; a wrong server password says so.
- **Changed:** while connected, the Layers panel says that layers are local to you and that
  everyone else sees the combined canvas.

The release candidates 2.0.0-rc.1 to rc.3 and betas 2.0.0-beta.1 to beta.6 below list the changes in detail.

## 2.0.0-rc.3 (2026-12-18)

- **Added:** when the connection to a collaboration server is lost, or a connection attempt fails,
  a dialog offers Retry or Cancel (as in 1.x). Retry reconnects with the same server and password
  and loads the server's current canvas.
- **Fixed:** a wrong server password now says "Incorrect password!"; it was silent before.
- **Fixed:** long menus scrolled in a window with plenty of room (for instance Edit stopped at
  about 40% of the window height); a menu now only scrolls when the window is too short for it.
- **Fixed:** Font → Choose Font… and Ctrl+Shift+T opened the TDF font picker for a moment and
  closed it again unless the Font tool was already active; they now switch to the Font tool first.

## 2.0.0-rc.2 (2026-12-17)

- **Changed:** while connected to a collaboration server, the Layers panel says that layers are
  local to you and that everyone else sees the combined canvas (the collaboration protocol shares
  one flat canvas; this is the same as in 1.x).

## 2.0.0-rc.1 (2026-12-17)

First release candidate: if no problems are reported, this becomes 2.0.0.

- **Added:** Remember password, on the start screen and in Network > Connect. A remembered password
  is kept per server in `server_passwords.json` next to the preferences, readable only by you
  (not encrypted), and only after the server has accepted it.
- **Added:** Preferences > Also Back Up Shared Sessions I Am Connected To: choose whether the hourly
  backup also keeps your own copy of a collaboration server's canvas (on by default, as before).
- **Fixed:** the hourly backup of a collaboration session that is an animation is saved as `.mob`
  with all its frames; it used to be a single-frame `.ans`.
- **Fixed:** the hourly backup of a session could not be written on Windows, because a `host:port`
  server name is not a valid file name; such characters are now replaced.
- **Fixed:** no hourly backup is written for a session whose connection has dropped.
- **Fixed:** opening a file that cannot be read (from the command line, a file association or by
  dragging it onto the program) crashed the editor; it now starts with a blank document and says
  why the file could not be opened.
- **Fixed:** Network > Connect now starts with your server, nickname and group from the
  preferences; connecting from it no longer stored an empty nickname.

## 2.0.0-beta.6 (2026-12-14)

- **Changed:** Save As, the export dialogs and the folder choosers (backup folder, TDF fonts
  folder) now look like a native file dialog: a places sidebar (home folders, drives and mounted
  volumes), a clickable breadcrumb path (Ctrl+L or the pencil button to type a path), a full-height
  file list with sizes, and the buttons at the bottom. The dialog has a fixed size, so tiling window
  managers float it.
- **Added:** New Folder in those dialogs, with an error message when the folder cannot be created.
- **Changed:** Discord Rich Presence now shows as Moebius² with the new icon.
- **Changed:** the application icon has the ² of the splash screen.

## 2.0.0-beta.5 (2026-12-11)

- **Fixed:** copy and paste never used the system clipboard, so nothing could be pasted from another
  application or another Moebius² window. Copy and cut now also put the block on the clipboard as
  text; paste reads it. Text from elsewhere is pasted in the current colours, and a block copied in
  another Moebius² window on the same computer keeps its colours (and transparent cells).
- **Fixed:** Paste As Selection also uses the system clipboard.
- **Changed:** File > New opens a blank document in a new window, as in 1.x, without asking about
  unsaved changes; the new File > New in Current Window (Ctrl+Alt+N) replaces the current document.

## 2.0.0-beta.4 (2026-12-10)

- **Added:** Interface Scale slider in Preferences (0.75 to 2.0 in steps of 0.25, applied when you
  press Save).
- **Fixed:** Ctrl+Shift+= zoomed the whole interface with no way to zoom it back out; egui's own
  interface zoom is off, and Ctrl+=, Ctrl++, Ctrl+Shift+= and Ctrl+- zoom the canvas only.
- **Fixed:** renaming a layer: pressing Enter now stores the new name.
- **Changed:** Preferences is now Ctrl+Shift+, (it clashed with Ctrl+, for the previous character
  set) and works while typing in the canvas.
- **Changed:** on macOS, Help > About opens the same About panel as the application menu, instead
  of a second, different About window.

## 2.0.0-beta.3 (2026-12-09)

- **Fixed:** dialogs could open behind the main window on Windows and macOS (for instance Open from the
  start screen); a new dialog now asks for focus as it opens.
- **Fixed:** menus and the file dialog were nearly unreadable when Windows was set to Light mode;
  the editor now always uses its dark theme.
- **Added:** Esc opens the Select Attribute colour picker while typing with the select tool, and
  with the brush, fill, sample and shifter tools (as in 1.x).
- **Changed:** the About box follows the layout of the macOS one (icon, name, version, copyright);
  Esc closes it and the Changelog.
- **Fixed:** the macOS About panel showed `2.0.0` for a beta; it now shows the full version.
- **Changed:** `install.sh` (Linux) writes the application-menu entry with full paths, also for
  prefixes outside the standard directories, refreshes the desktop caches, and recreates the
  entry when upgrading.

## 2.0.0-beta.2 (2026-12-08)

- **Added:** "New Version Available" button on the start screen, with Preferences for turning the
  check off and choosing the Release or Beta update channel (a beta build defaults to Beta).

## 2.0.0-beta.1 (2026-12-08)

First public beta of the native Moebius²: an egui editor, a collaboration client and server, and a
command-line converter, all written in Rust. Same file formats, tools, key bindings and collaboration
protocol as the Electron 1.x app.

- **Added:** release packaging: `packaging/package.sh` and a tag-triggered release workflow that
  builds Linux (x86-64, arm64), Windows (64-bit and 32-bit) and macOS (universal) archives and opens a draft release.
  The editor has a window icon, and the Windows build embeds the icon and has no console window.
- **Changed:** the editor's executable is now `moebius2` (was `moebius2-gui`) and the command-line
  converter is `moebius2-cli` (was `moebius2`).
- **Added:** 32-bit Windows (`windows-x86`) and Linux arm64 builds.
- **Fixed:** `moebius2-server` served the joint at `/<file name>` unless `--path` was given, so a
  client connecting to plain `host:port` was refused. The default is now `/`, as in the legacy server.

## 0.2.0

Feature parity with the legacy JavaScript `libtextmode`, plus new front ends.

- **Added:** TheDraw fonts (`tdf`), layers and `.mob` files, editing operations, software rendering
  with PNG and APNG export, the `moebius2` command-line tool.
- **Added:** `.icy` (IcyDraw) reader for the v0 and v1 layouts, with a dependency-free Zstandard
  decoder (checksums verified).
- **Added:** ANSI animation (ansimation): frame detection and the stream writer with every reveal
  effect and differential frames.
- **Added:** `moebius2-wasm` (WebAssembly build with a C ABI) and a browser demo.
- **Added:** `moebius2-server`, a collaboration server compatible with the app's clients. Tested
  against scripted sessions recorded from the Node server, over real sockets, and with the real
  Moebius client (chat, drawing tools, 256 colours, canvas resize, two clients, animation mode).
- **Fixed (differs from the JS, documented in docs/DEVELOPMENT.md):** `.icy` cells above U+00FF map back to
  CP437; scroll-down stray row; single SAUCE record in XBin; the server ignores bad input instead of
  crashing.

## 0.1.0

First version: SAUCE, CP437, palettes, ANSI reader and writer, BIN, XBin, Ctrl-A.
